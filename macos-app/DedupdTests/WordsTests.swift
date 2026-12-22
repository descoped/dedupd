import DedupdClient
import Foundation
import Testing

@testable import Dedupd

@Suite("What the screens say and decide from the daemon's answers")
struct WordsTests {
    private func variant(
        stored: UInt64 = 0, weights: Bool = false, usable: [ModelApp] = [.bionic, .ollama], placed: [ModelApp] = []
    ) -> Variant {
        Variant(
            kind: .gguf, format: .gguf, name: "Q4_K_M", spec: "org/Repo-GGUF:Q4_K_M", files: 4, bytes: 1000,
            storedBytes: stored, weightsStored: weights, usableBy: usable, placedIn: placed, decisions: [],
            copies: [], fit: Fit(state: .unknown, runsIn: [], need: 0, memory: 0, reason: ""), recommended: false,
            shortOfDisk: 0
        )
    }

    @Test("A stored variant goes only to the chosen apps that lack it; one to download goes to all of them")
    func targets() {
        let chosen: [ModelApp] = [.bionic, .ollama]
        #expect(variant().targets(of: chosen) == chosen)
        #expect(variant(stored: 1000, placed: [.bionic]).targets(of: chosen) == [.ollama])
        #expect(variant(stored: 1000, placed: chosen).targets(of: chosen).isEmpty)
        #expect(variant(stored: 990, weights: true, placed: [.ollama]).targets(of: chosen) == [.bionic])
    }

    @Test("An app can be given the variants it can use, lacks, and whose weights are stored")
    func activatable() {
        let here = variant(stored: 1000)
        let placed = variant(stored: 1000, placed: [.ollama])
        let away = variant()
        let notForIt = variant(stored: 1000, usable: [.bionic])
        #expect([here, placed, away, notForIt].activatable(in: .ollama) == [here])
    }

    @Test("Where a variant's files are is said in words")
    func storedWords() {
        #expect(variant(stored: 1000).storedWords(archived: false) == "stored")
        #expect(variant().storedWords(archived: false) == "not on this Mac")
        #expect(variant().storedWords(archived: true) == "in an archive")
        #expect(variant(stored: 400).storedWords(archived: false) == "400 B stored")
        #expect(variant(stored: 990, weights: true).storedWords(archived: false).hasPrefix("stored; 10 B of small files"))
        #expect(variant(stored: 1000, placed: [.bionic]).hubDetail(FixtureData.sources) == "1.00 KB · in Bionic")
        #expect(variant(stored: 1000).hubDetail(FixtureData.sources) == "1.00 KB · in the store")
        #expect(variant().fetchHelp(into: [], FixtureData.sources) == "Downloads 1.00 KB and keeps it in the store")
        #expect(variant(stored: 1000).fetchHelp(into: [.ollama], FixtureData.sources)
            == "Already stored: activates it in Ollama as a clone, without downloading")
    }

    @Test("The job of a variant, and whether an app is being activated")
    func jobs() {
        let jobs = [job(1, .done), job(2, .paused), job(3, .downloading, model: "org/Other-GGUF:Q8_0")]
        #expect(jobs.queued(for: variant())?.id == 2, "a finished job is not in the queue")
        #expect(jobs.isActivating("org/Other-GGUF", in: .ollama))
        #expect(!jobs.isActivating("org/Other-GGUF", in: .huggingFace))
        #expect(!jobs.isActivating("org/Repo-GGUF", in: .ollama), "paused is not under way")
        #expect(job(4, .paused, done: 40_000_000).line(FixtureData.sources).hasPrefix("Paused · "))
    }

    @Test("Start Now on an activation speaks of the activation")
    func startHelp() {
        #expect(JobAction.start.help(activation: true) == "Start this activation ahead of the queue")
        #expect(JobAction.start.help(activation: false) == "Start this download ahead of the queue")
    }

    @Test("A count that rounds to a thousand of its unit is one of the next")
    func roundedCounts() {
        #expect(ByteFormat.count(999_950) == "1M")
        #expect(ByteFormat.count(999_499) == "999k")
        #expect(ByteFormat.count(999_950_000) == "1B")
        #expect(ByteFormat.parameters(999_999_999_999) == "1T")
        #expect(ByteFormat.count(999) == "999")
    }

    @Test("The name and the organisation of a repository")
    func repoName() {
        #expect(RepoName.name("org/Repo-GGUF") == "Repo-GGUF")
        #expect(RepoName.organisation("org/Repo-GGUF") == "org")
        #expect(RepoName.name("alone") == "alone")
        #expect(realSources.page("org/Repo-GGUF")?.absoluteString == "https://huggingface.co/org/Repo-GGUF")
        #expect(realSources.page("a/../../settings") == nil)
        #expect(realSources.page("settings") == nil)
        let there = "modelscope.cn/org/Repo-GGUF"
        #expect(realSources.page(there)?.absoluteString == "https://modelscope.cn/models/org/Repo-GGUF")
        #expect(RepoName.name(there) == "Repo-GGUF" && RepoName.organisation(there) == "org")
        #expect(realSources.title(of: there) == "ModelScope" && realSources.title(of: "org/r") == "Hugging Face")
        #expect(realSources.mark(of: [there]) == "ModelScope", "a list says which model is not from Hugging Face")
        #expect(realSources.mark(of: ["org/r"]) == nil && realSources.mark(of: [there, "org/r"]) == "2 sources")
        #expect(ModelSources().mark(of: [there]) == nil)
        #expect(realSources.label(of: ["org/r", "org/s"]) == "Hugging Face")
        #expect(realSources.label(of: ["org/r", there]) == "2 sources")
        #expect(realSources.titles(of: ["org/r", there]) == ["Hugging Face", "ModelScope"])
        #expect(realSources.needColumn && !ModelSources(all: [realSources.all[0]]).needColumn)
        let pulled = "registry.ollama.ai/library/tiny"
        #expect(realSources.title(of: pulled) == "Ollama library" && realSources.source(of: pulled) == nil)
        #expect(realSources.title(of: "other.example/org/r") == "other.example")
        #expect(realSources.each("or", \.title) == "Hugging Face or ModelScope")
        #expect(realSources.all.first?.host.isEmpty == true)
        #expect(ModelSources().page("org/r") == nil && ModelSources().title(of: "org/r") == "the source")
    }

    @Test("A model's state names the source it is compared with")
    func stateAtSource() {
        #expect(ModelHealth.different.label(source: "ModelScope") == "Differs from ModelScope")
        #expect(ModelHealth.goneUpstream.label(source: "Hugging Face") == "Gone from Hugging Face")
        #expect(LibraryRow(FixtureData.models[0]).healthRepo == FixtureData.models[0].repo)
    }

    @Test("What a deactivation removes, a folder's note and the token line")
    func sentences() {
        let nothing = UnplacePlan(repo: "org/r", app: .bionic, remove: [], links: [], keep: [], bytes: 0, removed: nil)
        #expect(nothing.summary.hasPrefix("Nothing can be removed"))
        let some = UnplacePlan(
            repo: "org/r", app: .bionic, remove: [PlannedFile(path: "/a", size: 1000)], links: [], keep: [],
            bytes: 1000, removed: nil
        )
        #expect(some.summary.hasPrefix("1 file, 1.00 KB, are deleted from the app's folder."))
        #expect(FixtureData.locations.modelBytes
            == FixtureData.locations.store.bytes + FixtureData.locations.appBytes - FixtureData.locations.sharedBytes)
        #expect(AgentState(
            label: "l", plist: "p", installed: false, running: true, home: "h", program: "x", installedVersion: nil,
            version: "0.2.0", log: "g"
        ).words == "The daemon is running, but its agent file is gone")
        let gone = UpstreamCheck(upstream: .gone, commit: nil, latest: nil, changed: false)
        #expect(gone.words(from: "Hugging Face").hasPrefix("Hugging Face no longer"))
        #expect(gone.words(from: "ModelScope").hasPrefix("ModelScope no longer"))
        #expect(UpstreamCheck(upstream: .ok, commit: "a", latest: "0123456789abcdef", changed: true).words(from: "Hugging Face")
            == "Hugging Face has a newer revision, 0123456789ab. Download it from Discover.")
    }

    @Test("Markdown's inline marks are read, and JSON is indented with its keys in order")
    func markdown() {
        #expect(String(Markdown.inline("a **b** c").characters) == "a b c")
        #expect(Markdown.indented(json: #"{"b":1,"a":2}"#) == "{\n  \"a\" : 2,\n  \"b\" : 1\n}")
        #expect(Markdown.indented(json: "not json") == "not json")
    }
}

/// Which versions of a model are shown, and which are folded away.
struct VersionChoiceTests {
    private func version(
        _ name: String, bytes: UInt64, recommended: Bool = false, weights: Bool = false, runsIn: [ModelApp] = [.ollama]
    ) -> Variant {
        Variant(
            kind: .gguf, format: .gguf, name: name, spec: "org/Repo-GGUF:\(name)", files: 1, bytes: bytes,
            storedBytes: weights ? bytes : 0, weightsStored: weights, usableBy: runsIn, placedIn: [], decisions: [],
            copies: [], fit: Fit(state: .fits, runsIn: runsIn, need: bytes, memory: bytes + bytes / 4, reason: ""),
            recommended: recommended, shortOfDisk: 0
        )
    }

    @Test("The recommended version is shown, with what this Mac has or is fetching")
    func recommended() {
        let all = [
            version("Q2_K", bytes: 2), version("Q4_K_M", bytes: 4, recommended: true),
            version("Q6_K", bytes: 6, weights: true), version("Q8_0", bytes: 8),
        ]
        let choice = VersionChoice(all) { $0.name == "Q8_0" }
        #expect(choice.shown.map(\.name) == ["Q4_K_M", "Q6_K", "Q8_0"])
        #expect(choice.others.map(\.name) == ["Q2_K"])
        #expect(choice.why == "Q4_K_M is the best balance of quality and size that fits this Mac.")
    }

    @Test("With none recommended the smallest an app can run is shown")
    func smallest() {
        let all = [version("draft", bytes: 1, runsIn: []), version("Q8_0", bytes: 8), version("Q2_K", bytes: 2)]
        let choice = VersionChoice(all) { _ in false }
        #expect(choice.shown.map(\.name) == ["Q2_K"])
        #expect(choice.others.map(\.name) == ["draft", "Q8_0"])
        #expect(choice.why == "None is recommended for this Mac. Q2_K is the smallest.")
    }

    @Test("One version alone is shown, with nothing to explain")
    func one() {
        let choice = VersionChoice([version("all files", bytes: 8)]) { _ in false }
        #expect(choice.shown.count == 1)
        #expect(choice.others.isEmpty)
        #expect(choice.why == nil)
    }
}

/// What the marks on a model say.
struct FitWordsTests {
    private func fit(_ state: FitState, runsIn: [ModelApp]) -> Fit {
        Fit(state: state, runsIn: runsIn, need: 0, memory: 0, reason: "Why")
    }

    @Test("Only a version that is not simply fine is marked")
    func marks() {
        let states: [FitState] = [.fits, .tight, .tooLarge, .unsupported, .unknown]
        #expect(states.map { fit($0, runsIn: [.ollama]).mark } == [nil, "Tight", "Too large", "Unsupported", nil])
        #expect(states.map(\.isDimmed) == [false, false, true, true, false])
    }

    @Test("Every model in a list gets an answer")
    func verdicts() {
        let apps: [ModelApp] = [.bionic, .ollama]
        let runs = fit(.fits, runsIn: apps).verdict(formats: ["gguf"])
        #expect(runs.text == "Bionic · Ollama")
        #expect(runs.tone == .runs)
        #expect(fit(.tight, runsIn: apps).verdict(formats: ["gguf"]).text == "Tight")
        #expect(fit(.tooLarge, runsIn: apps).verdict(formats: ["gguf"]).text == "Too large")
        #expect(fit(.unsupported, runsIn: []).verdict(formats: ["safetensors"]).text == "Unsupported")
        #expect(fit(.fits, runsIn: []).verdict(formats: ["safetensors"]).text == "Needs GGUF/MLX")
        #expect(fit(.fits, runsIn: []).verdict(formats: ["gguf"]).text == "Add-on only")
        #expect(fit(.unknown, runsIn: apps).verdict(formats: ["gguf"]).text == "Open to check")
        #expect(fit(.tight, runsIn: apps).runs)
        #expect(!fit(.unknown, runsIn: apps).runs)
        #expect(!fit(.fits, runsIn: []).runs)
    }

    @Test("The explanation names the apps that can take the model")
    func explanation() {
        #expect(fit(.fits, runsIn: [.bionic, .ollama]).explanation == "Why. Bionic and Ollama can take it.")
        #expect(fit(.fits, runsIn: []).explanation == "Why")
        #expect(fit(.tooLarge, runsIn: [.ollama]).explanation == "Why")
        let unknown = Fit(state: .unknown, runsIn: [.ollama], need: 0, memory: 0, reason: "")
        #expect(unknown.explanation.isEmpty)
    }
}
