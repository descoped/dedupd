import DedupdClient
import Foundation
import Testing

@testable import Dedupd

@Suite("Following the daemon")
@MainActor
struct DaemonStoreTests {
    @Test("Before anything is heard the app is looking for the daemon")
    func initial() {
        let daemon = makeDaemon()
        #expect(daemon.connection == .connecting)
        #expect(daemon.menuBarSymbol == "square.stack.3d.up")
        #expect(daemon.summary == "Looking for the daemon…")
        #expect(daemon.jobs.isEmpty)
        #expect(daemon.downloadFraction == nil)
    }

    @Test("A daemon that answers is running, and its status is read once")
    func connected() async {
        let daemon = makeDaemon()
        await daemon.receive(.connected)
        #expect(daemon.connection == .running)
        // The canned daemon is the one this app carries: one version.
        #expect(daemon.status?.version == AppVersion.number)
        #expect(daemon.summary == "Running, version \(AppVersion.number)")
        #expect(daemon.revision == 1)
        #expect(daemon.menuBarSymbol == "square.stack.3d.up.fill")
    }

    @Test("A daemon that is away is reported, and the last status is kept for when it returns")
    func disconnected() async {
        let daemon = makeDaemon()
        await daemon.receive(.connected)
        await daemon.receive(.event(event([job(1, .downloading, done: 40_000_000)])))
        await daemon.receive(.disconnected)
        #expect(daemon.connection == .notRunning)
        #expect(daemon.jobs.isEmpty)
        #expect(daemon.status != nil)
        #expect(daemon.menuBarSymbol == "square.stack.3d.up.slash")
        #expect(daemon.summary == "The daemon is not running")
    }

    @Test("A daemon that does not take this app is told apart from one that is away")
    func refused() async {
        let daemon = makeDaemon()
        await daemon.receive(.event(event([job(1, .downloading, done: 40_000_000)])))
        await daemon.receive(.refused)
        #expect(daemon.connection == .refused)
        #expect(daemon.isRefused)
        #expect(!daemon.isOtherBuild)
        #expect(!daemon.isRunning)
        #expect(daemon.jobs.isEmpty)
        #expect(daemon.summary == "The daemon refused this app")
        #expect(daemon.menuBarSymbol == "exclamationmark.triangle")
        // Once it takes the app, its lines are read again.
        await daemon.receive(.event(event([])))
        #expect(daemon.isRunning)
    }

    @Test("A daemon of another build is told apart from one that is away, until a line can be read")
    func otherBuild() async {
        let daemon = makeDaemon()
        await daemon.receive(.event(event([job(1, .downloading, done: 40_000_000)])))
        await daemon.receive(.unreadable("unknown variant `teleporting`"))
        #expect(daemon.connection == .otherBuild(reason: "unknown variant `teleporting`"))
        #expect(daemon.isOtherBuild)
        #expect(!daemon.isRunning)
        #expect(daemon.jobs.isEmpty)
        #expect(daemon.summary == "The daemon is another build of dedupd")
        #expect(daemon.menuBarSymbol == "exclamationmark.triangle")
        // Updated to this build: its lines are read again.
        await daemon.receive(.event(event([])))
        #expect(daemon.connection == .running)
    }

    @Test("An event carries the downloads, and implies the daemon answers")
    func eventCarriesDownloads() async {
        let daemon = makeDaemon()
        await daemon.receive(.event(event([job(1, .downloading, done: 25_000_000), job(2, .queued)])))
        #expect(daemon.connection == .running)
        #expect(daemon.jobs.count == 2)
        #expect(daemon.activeJobs.count == 2)
        #expect(daemon.downloadFraction == 0.125)
        #expect(daemon.menuBarSymbol == "arrow.down.circle")
        #expect(daemon.downloadSummary == "2 downloads · 10.00 MB/s")
    }

    @Test("A download that needs the owner shows in the menu bar")
    func attention() async {
        let daemon = makeDaemon()
        await daemon.receive(.event(event([job(1, .needsAttention)])))
        #expect(daemon.menuBarSymbol == "exclamationmark.triangle")
        #expect(daemon.downloadSummary == "1 download needs attention")
        #expect(daemon.downloadFraction == nil)
    }

    @Test("The screens load again when the daemon says the library changed, and only then")
    func libraryChange() async {
        let daemon = makeDaemon()
        await daemon.receive(.connected)
        await daemon.receive(.event(event([], library: 4)))
        #expect(daemon.revision == 1, "the first event only says where the library stands")
        await daemon.receive(.event(event([job(1, .downloading)], library: 4, seq: 2)))
        #expect(daemon.revision == 1, "a download's progress is not a change to the library")
        await daemon.receive(.event(event([], library: 5, seq: 3)))
        #expect(daemon.revision == 2)
        // A job that is done put files into an app: the screens look again
        // even when the daemon does not say the library changed.
        await daemon.receive(.event(event([job(2, .placing)], library: 5, seq: 4)))
        #expect(daemon.revision == 2)
        await daemon.receive(.event(event([job(2, .done)], library: 5, seq: 5)))
        #expect(daemon.revision == 3)
        await daemon.receive(.event(event([job(2, .done)], library: 5, seq: 6)))
        #expect(daemon.revision == 3, "a job that was already done is not news")
    }

    @Test("A daemon that comes back makes the screens load again")
    func reconnect() async {
        let daemon = makeDaemon()
        await daemon.receive(.connected)
        await daemon.receive(.event(event([], library: 4)))
        await daemon.receive(.disconnected)
        await daemon.receive(.connected)
        await daemon.receive(.event(event([], library: 0)))
        #expect(daemon.revision == 2)
    }

    @Test("The queue before and after each change is handed on, for notifications")
    func jobsChanged() async {
        let daemon = makeDaemon()
        var seen: [([Job]?, [Job])] = []
        daemon.onJobsChanged = { before, after in seen.append((before, after)) }
        await daemon.receive(.event(event([job(1, .downloading)])))
        await daemon.receive(.event(event([job(1, .downloading)], seq: 2)))
        await daemon.receive(.event(event([job(1, .done)], seq: 3)))
        #expect(seen.count == 2)
        #expect(seen.first?.0 == nil, "there was no list before the first event")
        #expect(seen.last?.0?.first?.state == .downloading)
        #expect(seen.last?.1.first?.state == .done)
    }

    @Test("Following a daemon delivers its queue without asking for it")
    func follows() async {
        let daemon = await startedDaemon(.downloading)
        #expect(await eventually { await daemon.jobs.count == 4 })
        #expect(daemon.connection == .running)
        #expect(daemon.status?.downloadingTotal ?? 0 > 0)
        daemon.stop()
    }

    @Test("With no daemon the app says so instead of waiting")
    func nothingAnswers() async {
        let daemon = await startedDaemon(.notRunning)
        #expect(daemon.connection == .notRunning)
        daemon.stop()
    }

    @Test("A download the app asks for shows up through the event stream")
    func enqueue() async {
        let daemon = await startedDaemon()
        let taken = await daemon.enqueue(PullRequest(model: "unsloth/New-GGUF:Q4_K_M", apps: [.ollama]))
        #expect(taken)
        #expect(await eventually { await daemon.jobs.first?.model == "unsloth/New-GGUF:Q4_K_M" })
        #expect(daemon.jobs.first?.state == .queued)
        #expect(daemon.jobs.first?.apps == [.ollama])
        daemon.stop()
    }

    @Test("Pause, resume, cancel and remove reach the daemon")
    func actions() async throws {
        let daemon = await startedDaemon(.downloading)
        _ = await eventually { await !daemon.jobs.isEmpty }
        let running = try #require(daemon.jobs.first { $0.state == .downloading })

        await daemon.act(.pause, on: running)
        #expect(await eventually { await daemon.jobs.first { $0.id == running.id }?.state == .paused })
        await daemon.act(.resume, on: running)
        #expect(await eventually { await daemon.jobs.first { $0.id == running.id }?.state == .downloading })
        await daemon.act(.cancel, on: running)
        #expect(await eventually { await daemon.jobs.first { $0.id == running.id }?.state == .cancelled })
        await daemon.clearFinished()
        #expect(await eventually { await !daemon.jobs.contains { $0.state.isFinished } })
        #expect(daemon.problem == nil)
        daemon.stop()
    }

    @Test("What the daemon refuses is shown to the owner in the daemon's words")
    func refusal() async {
        let daemon = await startedDaemon()
        let taken = await daemon.enqueue(PullRequest(model: "not a model", apps: []))
        #expect(!taken)
        #expect(daemon.problem == "not a model is not a model name; use org/repo, org/repo:Q4_K_M or org/repo@revision")
        daemon.stop()
    }

    @Test("A scan reports what it changed")
    func scan() async {
        let daemon = await startedDaemon()
        let before = daemon.revision
        await daemon.scan()
        guard case let .finished(result) = daemon.scanActivity else {
            Issue.record("the scan did not finish: \(daemon.scanActivity)")
            return
        }
        #expect(result.summary == "Adopted 2 files (4.92 GB), freed 4.92 GB by sharing 2 files, backed up 2 files to the backup archive.")
        #expect(daemon.revision == before + 1)
        daemon.dismissScan()
        #expect(daemon.scanActivity == .idle)
        daemon.stop()
    }

    @Test("A scan with no daemon fails with the reason")
    func scanWithoutDaemon() async {
        let daemon = makeDaemon(.notRunning)
        await daemon.scan()
        #expect(daemon.scanActivity == .failed(message: "The dedupd daemon is not running at 127.0.0.1:8642."))
    }

    @Test("Another address in the settings is followed instead")
    func addressChange() async {
        let daemon = await startedDaemon()
        #expect(daemon.connection == .running)
        daemon.settings.customAddress = "127.0.0.1:9000"
        daemon.start()
        #expect(daemon.connection == .connecting)
        #expect(daemon.status == nil)
        #expect(await eventually { await daemon.connection == .running })
        daemon.stop()
    }

    @Test("Activations are kept apart from downloads, and only failures the owner has not seen count")
    func activations() async {
        let daemon = makeDaemon()
        let activity = ActivityStore(daemon: daemon)
        await daemon.receive(.connected)
        var activating = FixtureData.job(
            id: 9,
            request: PullRequest(model: FixtureData.qwen, apps: [.ollama], kind: .activation),
            state: .placing
        )
        await daemon.receive(.event(event([job(1, .downloading, done: 10_000_000), activating])))

        // The download is on the Downloads screen; the activation is not.
        #expect(daemon.downloadJobs.map(\.id) == [1])
        #expect(daemon.activeJobs.map(\.id) == [1])
        #expect(activity.running.map(\.id) == [9])

        // An activation that waits for the owner shows in the menu bar.
        activating.state = .needsAttention
        await daemon.receive(.event(event([activating])))
        #expect(daemon.attentionJobs.isEmpty)
        #expect(daemon.menuBarSymbol == "exclamationmark.triangle")
        // The panel lists it, so the warning is explained there.
        #expect(daemon.waitingJobs.map(\.id) == [9])
        #expect(activity.repo(of: .job(9)) == FixtureData.qwen)

        // The canned list holds one failure; once seen, it no longer counts.
        await activity.reload()
        #expect(activity.entries.count == FixtureData.activity.count)
        #expect(activity.unseenFailures == 1)
        #expect(activity.repo(of: .entry(FixtureData.activity[0].id)) == FixtureData.activity[0].repo)
        activity.markSeen()
        #expect(activity.unseenFailures == 0)
        #expect(daemon.settings.activitySeen == FixtureData.activity[0].id)

        // A mark left by a longer history (another home, a removed file):
        // the list has started over, and its failure has not been seen.
        daemon.settings.activitySeen = FixtureData.activity[0].id + 1000
        await activity.reload()
        #expect(activity.unseenFailures == 1)
    }

    @Test("An activation is told about only when an app did not take the model")
    func activationNotices() {
        let request = PullRequest(model: FixtureData.qwen, apps: [.ollama], kind: .activation)
        let running = FixtureData.job(id: 1, request: request, state: .placing)
        let took = FixtureData.job(id: 1, request: request, state: .done)
        let refused = FixtureData.job(
            id: 1, request: request, state: .done,
            notTakenBy: [.ollama: "Ollama 0.40.16 can't run this model: no."]
        )
        #expect(Notice.notices(from: [running], to: [took], FixtureData.sources).isEmpty)
        #expect(Notice.notices(from: [running], to: [refused], FixtureData.sources) == [
            Notice(
                id: "download-1",
                title: FixtureData.qwen,
                body: "Not activated in Ollama: Ollama 0.40.16 can't run this model: no."
            ),
        ])
    }
}

@Suite("A job that stopped")
@MainActor
struct StoppedJobTests {
    @Test("Only a stopped job that was asked to use what is kept can be asked again without that limit")
    func canFetchOnline() {
        let stopped = FixtureData.stoppedActivation
        #expect(stopped.canFetchOnline)
        #expect(stopped.fetchOnlineTitle == "Fetch and Activate")

        var download = stopped
        download.kind = .download
        #expect(download.fetchOnlineTitle == "Try Again Online")

        var online = stopped
        online.offline = false
        #expect(!online.canFetchOnline)

        var running = stopped
        running.state = .downloading
        #expect(!running.canFetchOnline)
    }

    @Test("A plain Try Again is left out where it would stop the same way, and kept elsewhere")
    func panelActions() {
        let stopped = FixtureData.stoppedActivation
        #expect(stopped.panelActions == [.cancel])
        var online = stopped
        online.offline = false
        #expect(online.panelActions == [.retry, .cancel])
    }

    @Test("A download the audit refused has the forbidden sign and no Try Again, which would be refused the same way")
    func refusedDownload() throws {
        let refused = FixtureData.refusedDownload
        #expect(refused.isForbidden)
        #expect(refused.symbol == "nosign")
        #expect(refused.actions == [.cancel])
        #expect(refused.panelActions == [.cancel])
        #expect(try #require(refused.findings.worst).words.contains("4.10 KB after its last tensor"))

        var caution = refused
        caution.findings = [Finding(level: .caution, kind: .codeFile, file: "run.py", amount: 0, name: "")]
        caution.actions = [.retry, .cancel]  // what the daemon offers when nothing is forbidden
        #expect(!caution.isForbidden)
        #expect(caution.symbol == "exclamationmark.triangle.fill")
        #expect(caution.panelActions == [.retry, .cancel])
    }

    @Test("Asking again online queues the same model without the limit and takes the stopped job away")
    func fetchOnline() async throws {
        let daemon = await startedDaemon(.stoppedActivation)
        let stopped = try #require(daemon.waitingJobs.first)
        #expect(daemon.needsOwner)

        await daemon.fetchOnline(stopped)
        // The daemon tells of the cancelled job before it tells that the job
        // is gone, so the wait is for the last of the two.
        let settled = await eventually {
            let gone = await !daemon.jobs.contains { $0.id == stopped.id }
            let asked = await daemon.jobs.contains { !$0.offline }
            return gone && asked
        }
        #expect(settled)
        #expect(!daemon.needsOwner)
        let fresh = try #require(daemon.jobs.first)
        #expect(fresh.model == stopped.model)
        #expect(fresh.apps == stopped.apps)
        #expect(fresh.kind == .activation)
        #expect(!fresh.offline)
    }
}
