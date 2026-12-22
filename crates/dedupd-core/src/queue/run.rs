//! Running one job, and turning what stopped it into words for the owner.

use super::progress::JobWatch;
use super::record::file_state;
use super::{Job, Queue};
use crate::db::provider_of;
use crate::fetch::{NoSpace, Unavailable, WrongContent};
use crate::now;
use crate::pull::preflight::Forbidden;
use crate::pull::{self, Plan, PullRequest};
use dedupd_api::app::App;
use dedupd_api::audit::ScannerState;
use dedupd_api::jobs::{JobKind, JobState, PullResult};
use dedupd_provider::ProviderError;
use dedupd_provider::Sources;
use std::sync::Arc;
use std::time::Duration;

/// Put what an earlier run of the job did into the outcome of a run that
/// tried again: the apps in `took` it placed the model into, what it
/// downloaded, and its notes, each note once. Returns how many of the notes
/// are the earlier run's, which the job's history already holds.
fn carry_over(outcome: &mut PullResult, earlier: PullResult, took: &[App]) -> usize {
    let mut placed: Vec<_> = earlier
        .placed
        .into_iter()
        .filter(|p| took.contains(&p.app))
        .collect();
    placed.append(&mut outcome.placed);
    outcome.placed = placed;
    outcome.downloaded += earlier.downloaded;
    let mut notes = earlier.notes;
    let known = notes.len();
    for note in std::mem::take(&mut outcome.notes) {
        if !notes.contains(&note) {
            notes.push(note);
        }
    }
    outcome.notes = notes;
    known
}

/// Which apps a run asks, when the job ran before: a job tried again after
/// some apps took the model and others could not be asked asks only those
/// others. Returns the apps that keep their place in the outcome from the
/// earlier run, and are not told about twice; none when every app is asked
/// again (a job cut off while placing), where the new outcome is the whole
/// answer.
fn apps_to_keep(req: &mut PullRequest, earlier: Option<&PullResult>) -> Vec<App> {
    let took = earlier.map(PullResult::activated).unwrap_or_default();
    if req.apps.iter().any(|a| !took.contains(a)) {
        req.apps.retain(|a| !took.contains(a));
        took
    } else {
        Vec::new()
    }
}

/// What stopped an attempt, by what to do about it.
pub(super) enum Problem {
    Network(String),
    Busy(u64),
    /// Only the owner can do something about it. `gone` when the provider
    /// said it does not have the repository, or will not show it.
    Owner {
        why: String,
        gone: bool,
    },
}

/// Which look at the files a check is: before the weights are fetched, or
/// after they are stored (when the virus scanner can see them).
#[derive(Clone, Copy)]
enum Look {
    Before,
    After,
}

impl Queue {
    /// Run one job to its end, or to where it waits for the owner: work
    /// out which apps to ask, settle the plan, fetch, place, and write the
    /// outcome into the job.
    pub(super) async fn run(self: &Arc<Self>, job: &Arc<Job>) {
        let engine = &self.engine;
        // What an earlier run found is not true of this one until it is
        // looked at again (a retry can stop for another reason).
        if !job.record().findings.is_empty() {
            self.keep_findings(job, Vec::new());
        }
        let jobs = engine.governor.max_connections();
        let (mut req, pinned, earlier) = {
            let r = job.record();
            match r.request(&engine.sources(), jobs) {
                Ok(req) => (req, r.commit.clone(), r.outcome.clone()),
                Err(e) => {
                    drop(r);
                    self.set(job, JobState::NeedsAttention, Some(format!("{e:#}")));
                    return;
                }
            }
        };
        let took = apps_to_keep(&mut req, earlier.as_ref());
        let Some(plan) = self.settle(job, &req, pinned.as_deref()).await else {
            return;
        };
        if plan.repo != req.repo {
            // Asked for with other capitals than Hugging Face has.
            let mut r = job.record();
            r.model = r.model.replacen(&req.repo, &plan.repo, 1);
            r.repo.clone_from(&plan.repo);
            drop(r);
            req = req.spelled_as(&plan.repo);
        }
        if !self.audited(job, &req, &plan, Look::Before).await {
            return;
        }
        self.set(job, JobState::Downloading, None);

        let watch = Arc::new(JobWatch {
            queue: self.clone(),
            job: job.clone(),
            _alive: job.alive.clone(),
        });
        let fetched = pull::fetch(engine, &req, &plan, watch).await;
        let (items, downloaded) = match fetched {
            Ok(done) => done,
            Err(e) => {
                let why = attention_text(
                    &pull::gone_upstream(e, &req, &plan),
                    &req,
                    &engine.sources(),
                );
                return self.needs_owner(job, &req, why);
            }
        };

        // What is stored can now be scanned too, before any app gets it.
        if !self.audited(job, &req, &plan, Look::After).await {
            return;
        }

        // Placing is not cut off (the owner's Pause and Cancel are not
        // offered while it runs): a file half put into an app, with no
        // word of it in the history, is worse than a short wait. An owner
        // who stopped the job before this point has the last word.
        if !self.set(job, JobState::Placing, None) {
            return;
        }
        let files = items.len();
        match pull::place(engine, &req, &plan, items).await {
            Ok(placement) => {
                let outcome = pull::outcome(&req, plan, files, downloaded, placement);
                self.finish(job, outcome, earlier, &took);
            }
            Err(e) => self.needs_owner(job, &req, format!("{e:#}")),
        }
    }

    /// Look at the plan's files (see `pull::preflight`): the job's findings
    /// are the result, and a forbidden one stops it. `false` when the job
    /// now waits for the owner.
    async fn audited(&self, job: &Arc<Job>, req: &PullRequest, plan: &Plan, look: Look) -> bool {
        let consent = job.record().consent.clone();
        // The job says what it is doing: a scan of a large file, or the wait
        // for newer signatures, takes a while, and the job is neither
        // downloading nor done meanwhile.
        let scanner = self.engine.scanner.clone();
        let scanning = tokio::task::spawn_blocking(move || {
            matches!(
                scanner.info().state,
                ScannerState::Ready | ScannerState::Stale | ScannerState::Idle
            )
        })
        .await
        .unwrap_or(false);
        // Only when a file that can hold code is among those downloaded does the scanner have anything to do.
        let scanning = scanning && plan.entries.iter().any(|e| crate::scan::wants(&e.path));
        let words = crate::audit::words::checking(matches!(look, Look::After), scanning);
        if !self.set(job, JobState::Checking, Some(words)) {
            return false;
        }
        match pull::preflight::check_with(&self.engine, req, plan, consent.as_deref()).await {
            Ok(checked) => {
                self.keep_check(job, look, checked.check);
                self.keep_findings(job, checked.findings);
                true
            }
            Err(e) => {
                let why = match e.downcast_ref::<Forbidden>() {
                    Some(stop) => {
                        // Stopped by findings the owner did not agree to
                        // (new ones, or other amounts): the agreement given
                        // for the earlier ones is spent, so the owner is
                        // asked again about these, and Try Again, which
                        // would stop the same way, is not offered.
                        job.record().consent = None;
                        self.keep_check(job, look, stop.check.clone());
                        self.keep_findings(job, stop.findings.clone());
                        crate::audit::words::stopped(&stop.findings)
                    }
                    None => attention_text(
                        &pull::gone_upstream(e, req, plan),
                        req,
                        &self.engine.sources(),
                    ),
                };
                self.needs_owner(job, req, why);
                false
            }
        }
    }

    /// Record what a look covered, for the job to tell.
    fn keep_check(&self, job: &Job, look: Look, check: dedupd_api::audit::SafetyCheck) {
        let mut r = job.record();
        match look {
            Look::Before => {
                // A new run: the look after the last one is out of date.
                r.checked_before = Some(check);
                r.checked_after = None;
            }
            Look::After => r.checked_after = Some(check),
        }
    }

    /// Settle the revision and the files, waiting out a provider that is
    /// busy or cannot be reached, and write the plan into the job. `None`
    /// when the job now waits for the owner.
    async fn settle(
        self: &Arc<Self>,
        job: &Arc<Job>,
        req: &PullRequest,
        pinned: Option<&str>,
    ) -> Option<Plan> {
        let engine = &self.engine;
        let mut failures = 0u32;
        let plan = loop {
            self.set(job, JobState::Resolving, None);
            let problem = match pull::plan(engine, req, pinned).await {
                Ok(plan) => break plan,
                Err(e) => problem_of(&e, req, &self.engine.sources()),
            };
            failures += 1;
            match problem {
                Problem::Owner { why, gone } => {
                    if gone {
                        self.note_upstream(req, true);
                    }
                    self.needs_owner(job, req, why);
                    return None;
                }
                Problem::Busy(seconds) => {
                    job.record().wait_until =
                        Some(now().saturating_add(i64::try_from(seconds).unwrap_or(i64::MAX)));
                    let text = wait_text(self.engine.sources().title(&req.repo), seconds);
                    self.set(job, JobState::WaitingServer, Some(text));
                    tokio::time::sleep(Duration::from_secs(seconds)).await;
                }
                Problem::Network(why) => {
                    self.set(job, JobState::WaitingNetwork, Some(why));
                    let pause = Duration::from_secs(2u64.pow(failures.min(5)).min(30));
                    tokio::time::sleep(pause).await;
                }
            }
        };
        if !plan.from_archive {
            self.note_upstream(req, false);
        }
        let mut r = job.record();
        r.commit = Some(plan.snap.commit.clone());
        r.bytes_total = plan.bytes;
        r.bytes_done = 0;
        r.files = plan.entries.iter().map(file_state).collect();
        let from = if plan.from_archive {
            ", from the kept copy"
        } else {
            ""
        };
        r.note(format!(
            "settled on {}@{}, {} files{from}",
            req.revision,
            &plan.snap.commit[..12.min(plan.snap.commit.len())],
            plan.entries.len()
        ));
        drop(r);
        Some(plan)
    }

    /// Note in the library whether the provider still has the model. A
    /// failure costs only that note, which the next check writes again;
    /// the log says so.
    fn note_upstream(&self, req: &PullRequest, gone: bool) {
        let noted = self
            .engine
            .db()
            .set_upstream(provider_of(&req.repo), &req.repo, gone);
        if let Err(e) = noted {
            eprintln!(
                "dedupd: could not note what {} said about {}: {e:#}",
                self.engine.sources().title(&req.repo),
                req.repo
            );
        }
    }

    /// Write the outcome of a run that placed into the job, and end the
    /// job or have it wait for the owner.
    ///
    /// Every file is stored. An app that did not take the model for good
    /// (it cannot run it, files of its own in the way) would answer the
    /// same again, so the job is done; one that could not be asked just
    /// now (the provider out of reach, a full disk) waits for the owner to
    /// try again. The outcome says which apps took it and why the others
    /// did not.
    fn finish(
        &self,
        job: &Job,
        mut outcome: PullResult,
        earlier: Option<PullResult>,
        took: &[App],
    ) {
        // What this run placed, before the earlier runs' are added.
        let placed_any = !outcome.placed.is_empty();
        // Trying again asked only the apps that had not taken the model;
        // what the earlier run did stays part of the job.
        let known = match earlier.filter(|_| !took.is_empty()) {
            Some(earlier) => carry_over(&mut outcome, earlier, took),
            None => 0,
        };
        let retry: Vec<String> = outcome
            .skipped
            .iter()
            .filter(|s| s.temporary)
            .map(|s| {
                let app = self.engine.dirs.title(s.app);
                format!("not activated in {app}: {}", s.reason)
            })
            .collect();
        {
            let mut r = job.record();
            r.bytes_done = r.bytes_total;
            for skipped in &outcome.skipped {
                r.note(format!(
                    "not activated in {}: {}",
                    self.engine.dirs.title(skipped.app),
                    skipped.reason
                ));
            }
            for note in &outcome.notes[known..] {
                r.note(note.clone());
            }
            r.outcome = Some(outcome);
        }
        if !retry.is_empty() {
            // `place` has told the history already.
            self.set(job, JobState::NeedsAttention, Some(retry.join("; ")));
            // The apps that did take the model have new files, also when
            // another one makes the job wait for the owner.
            if placed_any {
                self.tell_placed();
            }
            return;
        }
        self.set(job, JobState::Done, None);
        self.forget_old();
        self.tell_placed();
    }

    /// Tell whoever asked to hear that a job is done or a run put files
    /// into apps.
    fn tell_placed(&self) {
        let call = self
            .on_placed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let Some(call) = call {
            call();
        }
    }

    /// Write what the audit found into the job.
    fn keep_findings(&self, job: &Job, findings: Vec<dedupd_api::audit::Finding>) {
        job.record().findings = findings;
        self.save(job);
    }

    /// Stop a job until the owner acts. An activation that stops before
    /// anything was placed is told in the history too, app by app.
    fn needs_owner(&self, job: &Job, req: &PullRequest, why: String) {
        if job.record().kind == JobKind::Activation {
            // A file write, kept off the async runtime.
            let (home, repo, apps, text) = (
                self.engine.store.home().clone(),
                req.repo.clone(),
                req.apps.clone(),
                why.clone(),
            );
            tokio::task::spawn_blocking(move || {
                crate::activity::record_stopped_activation(&home, &repo, &apps, &text);
            });
        }
        self.set(job, JobState::NeedsAttention, Some(why));
    }
}

pub(super) fn wait_text(source: &str, seconds: u64) -> String {
    format!("{source} asked for a pause of {seconds} s")
}

/// Why the revision could not be settled.
fn problem_of(e: &anyhow::Error, req: &PullRequest, sources: &Sources) -> Problem {
    match e.downcast_ref::<ProviderError>() {
        Some(ProviderError::Busy { seconds }) => Problem::Busy(*seconds),
        Some(ProviderError::Transport(_)) => {
            Problem::Network(format!("{} cannot be reached", sources.title(&req.repo)))
        }
        Some(ProviderError::Status { status, .. }) if *status >= 500 => Problem::Network(format!(
            "{} answered HTTP {status}",
            sources.title(&req.repo)
        )),
        Some(ProviderError::NotAvailable { status, .. }) => Problem::Owner {
            why: not_available(*status, req, sources),
            gone: true,
        },
        _ => Problem::Owner {
            why: format!("{e:#}"),
            gone: false,
        },
    }
}

/// What to tell the owner when the provider will not hand something over.
fn not_available(status: u16, req: &PullRequest, sources: &Sources) -> String {
    match status {
        401 | 403 if crate::names::host(&req.repo).is_some() => format!(
            "{} will not show {} without an account (HTTP {status}), and dedupd \
             downloads only its open models.",
            sources.title(&req.repo),
            req.repo
        ),
        401 | 403 => format!(
            "Hugging Face will not show {} to this Mac (HTTP {status}). If the model is \
             gated, accept its terms on huggingface.co and make sure a token is set, then retry.",
            req.repo
        ),
        _ => format!(
            "{} is not on {} (HTTP {status}), and it is not kept here.",
            req.repo,
            sources.title(&req.repo)
        ),
    }
}

/// Why the files could not be fetched, for the owner.
fn attention_text(e: &anyhow::Error, req: &PullRequest, sources: &Sources) -> String {
    if let Some(unavailable) = e.downcast_ref::<Unavailable>() {
        return not_available(unavailable.status, req, sources);
    }
    if let Some(space) = e.downcast_ref::<NoSpace>() {
        return format!("{space}. Free some space, then retry.");
    }
    if e.downcast_ref::<WrongContent>().is_some() {
        return format!(
            "A file arrived damaged twice. Retry later; if it keeps happening the file \
             on {} does not match its listing.",
            sources.title(&req.repo)
        );
    }
    format!("{e:#}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use dedupd_api::jobs::PlacedApp;

    fn result(placed: &[App], downloaded: u64, notes: &[&str]) -> PullResult {
        PullResult {
            repo: "org/Repo".into(),
            commit: "c".repeat(40),
            from_archive: false,
            files: 2,
            bytes: 10,
            downloaded,
            placed: placed
                .iter()
                .map(|&app| PlacedApp {
                    app,
                    cloned: 2,
                    present: 0,
                    conflicts: vec![],
                })
                .collect(),
            skipped: vec![],
            notes: notes.iter().map(|n| n.to_string()).collect(),
        }
    }

    #[test]
    fn trying_again_keeps_the_earlier_run_and_tells_only_what_is_new() {
        let earlier = result(
            &[App::Bionic, App::Hf],
            2,
            &["kept from the first run", "both"],
        );
        let mut outcome = result(&[App::Ollama], 0, &["both", "new in this run"]);
        let known = carry_over(&mut outcome, earlier, &[App::Bionic]);
        let apps: Vec<App> = outcome.placed.iter().map(|p| p.app).collect();
        assert_eq!(apps, [App::Bionic, App::Ollama]);
        assert_eq!(outcome.downloaded, 2);
        assert_eq!(
            outcome.notes,
            ["kept from the first run", "both", "new in this run"]
        );
        // Only the note this run added goes into the job's history.
        assert_eq!(outcome.notes[known..], ["new in this run"]);
    }
}
