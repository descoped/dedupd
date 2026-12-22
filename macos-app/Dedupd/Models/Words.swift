import DedupdClient
import Foundation

// What the screens say about the daemon's answers, and the small decisions
// they make from them. Plain functions of the answers, so the views only
// lay them out and a test can call each one.

/// The parts of a model's name.
enum RepoName {
    /// The part after the organisation: what people call the model.
    static func name(_ repo: String) -> String {
        repo.split(separator: "/").last.map(String.init) ?? repo
    }

    /// The part before it: who published it, whichever source it is from.
    static func organisation(_ repo: String) -> String {
        repo.split(separator: "/").dropLast().last.map(String.init) ?? ""
    }
}

extension Revision {
    /// "main · 105.45 MB · added 12 November 2026".
    var caption: String {
        var parts = [ByteFormat.string(bytes), "added \(TimeFormat.full(TimeFormat.date(epoch: fetchedAt)))"]
        if !refs.isEmpty {
            parts.insert(refs.joined(separator: ", "), at: 0)
        }
        return parts.joined(separator: " · ")
    }
}

extension RevisionFile {
    /// Where the file is, and which apps have it.
    func note(_ sources: ModelSources) -> String {
        let place: String
        if stored {
            place = "stored"
        } else {
            place = archived ? "in an archive only" : "not downloaded"
        }
        return apps.isEmpty ? place : "\(place) · in \(sources.list(apps))"
    }
}

extension Placement {
    /// How an app's file compares with what the model's source lists.
    var stateWords: String {
        switch verifyState {
        case .verified: "verified"
        case .mismatch: "differs"
        case .notUpstream: "not listed there"
        case .unchecked: "not checked"
        }
    }
}

extension UpstreamCheck {
    /// The answer to "Check Hugging Face", or the model's other source, in a
    /// sentence. `source` is what the source is called.
    func words(from source: String) -> String {
        if upstream == .gone {
            return "\(source) no longer has this model. Your stored copy still works."
        }
        if changed, let latest {
            return "\(source) has a newer revision, \(latest.prefix(12)). Download it from Discover."
        }
        return "This is the latest revision."
    }
}

extension AgentState {
    /// Whether the agent is installed and the daemon runs, in words.
    var words: String {
        switch (installed, running) {
        case (true, true): "Installed, and the daemon is running"
        case (true, false): "Installed; the daemon is stopped"
        case (false, true): "The daemon is running, but its agent file is gone"
        case (false, false): "Not installed"
        }
    }
}

extension JobFile {
    /// How far one file of a download is.
    var stageWords: String {
        switch stage {
        case .stored: "in the store"
        case .verifying: "being verified"
        case .downloading: "\(ByteFormat.string(done)) of \(ByteFormat.string(size))"
        case .waiting: done > 0 ? "\(ByteFormat.string(done)) downloaded, waiting" : "waiting"
        }
    }
}

extension AppPresence {
    /// "4 files, 105.45 MB, shared with the store".
    var summary: String {
        let shared = sharedBytes >= bytes
            ? "shared with the store"
            : "\(ByteFormat.string(bytes - sharedBytes)) not shared yet"
        return "\(ByteFormat.files(files)), \(ByteFormat.string(bytes)), \(shared)"
    }
}

extension Variant {
    /// Where the variant's files are, for the Library: "stored", "on the
    /// archive disk", "not on this Mac".
    func storedWords(archived: Bool) -> String {
        if isStored {
            return "stored"
        }
        if weightsStored {
            return "stored; \(ByteFormat.string(missingBytes)) of small files are fetched when it is activated"
        }
        if archived {
            return "in an archive"
        }
        return storedBytes == 0 ? "not on this Mac" : "\(ByteFormat.string(storedBytes)) stored"
    }

    /// Size and where they are, for the Library: "105.45 MB · stored".
    func libraryDetail(archived: Bool) -> String {
        "\(ByteFormat.string(bytes)) · \(storedWords(archived: archived))"
    }

    /// "Memory: about 131.81 MB", when the size is known.
    var memoryLine: String? {
        fit.memoryAbout.map { "Memory: \($0)" }
    }

    /// Size and where it already is, for Discover: "105.45 MB · in Bionic".
    func hubDetail(_ sources: ModelSources) -> String {
        var parts = [ByteFormat.string(bytes)]
        if !placedIn.isEmpty {
            parts.append("in \(sources.list(placedIn))")
        } else if canActivate {
            parts.append("in the store")
        }
        return parts.joined(separator: " · ")
    }

    /// The apps the button in Discover sends the variant to, of the ones
    /// chosen for its format: a variant whose weights are stored goes only
    /// to those that do not have it; one to download goes to all of them.
    func targets(of chosen: [ModelApp]) -> [ModelApp] {
        canActivate ? chosen.filter { !isPlaced(in: $0) } : chosen
    }

    /// What to say when the disk has no room for the rest of it.
    var diskWarning: String? {
        shortOfDisk > 0 ? "Not enough free disk space: \(ByteFormat.string(shortOfDisk)) more is needed" : nil
    }

    /// What the button in Discover does with the variant, for the apps it
    /// goes to.
    func fetchHelp(into apps: [ModelApp], _ sources: ModelSources) -> String {
        let place = apps.isEmpty
            ? "keeps it in the store"
            : "activates it in \(sources.list(apps))"
        if isStored {
            return "Already stored: \(place) as a clone, without downloading"
        }
        if weightsStored {
            let lacking = ByteFormat.string(missingBytes)
            return "Already stored: \(place) as a clone, after fetching the \(lacking) of small files it lacks"
        }
        return "Downloads \(ByteFormat.string(missingBytes)) and \(place)"
    }
}

extension [Variant] {
    /// The variants an app can be given now: it can use them, does not
    /// have them, their weights are stored, and the disk of the app's folder
    /// has a store.
    func activatable(in app: ModelApp) -> [Variant] {
        filter { $0.usableApps.contains(app) && !$0.isPlaced(in: app) && $0.canActivate && $0.hasStore(for: app) }
    }
}

extension [Job] {
    /// The job for a variant that is in the queue and not finished.
    func queued(for variant: Variant) -> Job? {
        first { $0.model == variant.spec && ($0.state.isActive || $0.state == .paused) }
    }

    /// A download or activation of the model for the app is under way.
    func isActivating(_ repo: String, in app: ModelApp) -> Bool {
        contains { $0.state.isActive && $0.repo == repo && $0.apps.contains(app) }
    }
}

extension Job {
    /// One line on a download: "41.94 MB of 106.07 MB · 11.80 MB/s · 5 s left".
    func line(_ sources: ModelSources) -> String {
        switch state {
        case .downloading, .done:
            "\(progressText) · \(statusText(sources))"
        case .paused where bytesTotal > 0:
            "Paused · \(progressText)"
        default:
            statusText(sources)
        }
    }
}

extension UnplacePlan {
    /// What a deactivation removes, in a sentence.
    var summary: String {
        let count = UInt64(remove.count)
        if count == 0, links.isEmpty {
            return "Nothing can be removed: every file is still needed or has no stored copy."
        }
        return "\(ByteFormat.files(count)), \(ByteFormat.string(bytes)), are deleted from the app's folder. "
            + "The stored copy stays, so the model can be activated again without downloading."
    }
}

extension Location {
    /// One line on a folder: what it is, or what it lacks.
    var note: String {
        if !present {
            return kind == .archive ? "The disk is not attached" : "The folder is not there"
        }
        switch kind {
        case .store:
            return "What the apps share"
        case .archive:
            return "The second copy, on another disk"
        case .app:
            if bytes == 0 {
                return "Empty"
            }
            return sharedBytes >= bytes
                ? "All of it shared with the store"
                : "\(ByteFormat.string(bytes - sharedBytes)) not shared yet"
        }
    }
}

extension Locations {
    /// What the apps' folders hold, as each app sees it.
    var appBytes: UInt64 { apps.map(\.bytes).reduce(0, +) }
    /// What of that is clones of the store.
    var sharedBytes: UInt64 { apps.map(\.sharedBytes).reduce(0, +) }
    /// What is really on the disk for models: the store, plus what the apps
    /// hold that is not a clone of it.
    var modelBytes: UInt64 { store.bytes + (appBytes - min(appBytes, sharedBytes)) }
}

extension DaemonInfo {
    /// Whether the daemon has a Hugging Face token, and from where.
    var tokenWords: String {
        guard token else {
            return "None. Gated models cannot be downloaded; run `hf auth login` to add one."
        }
        return tokenSource.map { "Found in \($0)" } ?? "Found"
    }
}

extension ScannerInfo {
    /// What the Daemon screen says about the virus scanner. With none, it
    /// says that nothing is checked; it never says "clean" without one.
    var words: String {
        switch state {
        case .off:
            return "Switched off in config.toml."
        case .absent:
            return "None set up. ClamAV, once you have installed it, can have downloaded code checked (see below)."
        case .idle:
            let name = name.isEmpty ? "A scanner" : name
            guard let at = signaturesAt else { return "\(name) is installed and starts when a file needs it." }
            return "\(name) starts when a file needs it; its signatures are from \(TimeFormat.full(TimeFormat.date(epoch: at)))."
        case .ready, .stale:
            let name = name.isEmpty ? "A scanner" : name
            guard let at = signaturesAt else { return "\(name) answers." }
            let date = TimeFormat.full(TimeFormat.date(epoch: at))
            return state == .stale
                ? "\(name) answers, but its signatures are from \(date), more than a week old. Update them below."
                : "\(name) answers; its signatures are from \(date)."
        }
    }
}

extension FitState {
    /// It does not run here, for want of memory or of an app that runs this
    /// kind of model; its name is dimmed. It can still be downloaded.
    var isDimmed: Bool { self == .tooLarge || self == .unsupported }
}

extension Fit {
    /// The memory the model needs, as an estimate: "about 13.38 GB".
    var memoryAbout: String? {
        memory > 0 ? "about \(ByteFormat.string(memory))" : nil
    }

    /// The mark on a version that is not simply fine: tight, too large or of
    /// a kind no app runs.
    var mark: String? {
        switch state {
        case .tight: "Tight"
        case .tooLarge: "Too large"
        case .unsupported: "Unsupported"
        case .fits, .unknown: nil
        }
    }

    /// It can be loaded here, and an app can be given it.
    var runs: Bool { (state == .fits || state == .tight) && !runsIn.isEmpty }

    /// The answer a row of a list gives, for a model that comes in these
    /// formats. Every model has one.
    func verdict(formats: [String]) -> Verdict {
        switch state {
        case .tooLarge:
            Verdict(symbol: "xmark.circle", text: "Too large", tone: .no)
        case .unsupported:
            Verdict(symbol: "xmark.circle", text: "Unsupported", tone: .no)
        case .fits, .tight, .unknown:
            runsIn.isEmpty ? notRun(formats: formats) : run
        }
    }

    /// The answer for a model that no app can be given.
    private func notRun(formats: [String]) -> Verdict {
        let taken = formats.contains("gguf") || formats.contains("mlx")
        return Verdict(symbol: "minus.circle", text: taken ? "Add-on only" : "Needs GGUF/MLX", tone: .unsure)
    }

    /// The answer for a model that an app takes, by its size.
    private var run: Verdict {
        switch state {
        case .fits:
            Verdict(symbol: "checkmark.circle.fill", text: runners.joined(separator: " · "), tone: .runs)
        case .tight:
            Verdict(symbol: "exclamationmark.circle.fill", text: "Tight", tone: .tight)
        case .tooLarge, .unsupported, .unknown:
            Verdict(symbol: "questionmark.circle", text: "Open to check", tone: .unsure)
        }
    }

    /// The apps that can take it, by name. They all run models, so none is
    /// a cache, which only a source could name.
    private var runners: [String] { runsIn.map(ModelSources().title) }

    /// Why, and the apps that can take it.
    var explanation: String {
        guard !runsIn.isEmpty, !reason.isEmpty, !state.isDimmed else { return reason }
        return "\(reason). \(runners.joined(separator: " and ")) can take it."
    }
}

/// What a list says about running one model on this Mac.
struct Verdict: Equatable {
    enum Tone {
        case runs, tight, no, unsure
    }

    let symbol: String
    let text: String
    let tone: Tone
}

extension Machine {
    /// "Apple M5 Ultra · 256 GB memory", in the units Apple sells it in.
    var profile: String {
        "\(chip) · \(memory / 1_073_741_824) GB memory"
    }

    /// The largest weights that count as fitting, as the daemon judges.
    var limit: String {
        "Models up to \(ByteFormat.string(fitsUpTo)) fit"
    }

    /// "Apple M4 Max · 137.44 GB memory, 103.08 GB of it for the GPU".
    var summary: String {
        "\(chip) · \(ByteFormat.string(memory)) memory, \(ByteFormat.string(gpuMemory)) of it for the GPU"
    }
}

/// A model's versions, split into the ones to show and the ones folded away.
struct VersionChoice {
    /// The recommended one, and what this Mac has or is fetching. With none
    /// of those, the smallest an app can run.
    var shown: [Variant]
    var others: [Variant]

    init(_ variants: [Variant], isQueued: (Variant) -> Bool) {
        var picked = variants.filter { variant in
            variant.recommended || variant.isStored || variant.weightsStored || !variant.placedIn.isEmpty
                || isQueued(variant)
        }
        if picked.isEmpty {
            let runnable = variants.filter { !$0.fit.runsIn.isEmpty }
            let smallest = (runnable.isEmpty ? variants : runnable).min { $0.bytes < $1.bytes }
            picked = smallest.map { [$0] } ?? []
        }
        // The recommended one first.
        shown = picked.filter(\.recommended) + picked.filter { !$0.recommended }
        others = variants.filter { variant in !picked.contains { $0.name == variant.name } }
    }

    /// Why the first one shown is there.
    var why: String? {
        guard let first = shown.first, !others.isEmpty else { return nil }
        if first.recommended {
            return "\(first.name) is the best balance of quality and size that fits this Mac."
        }
        if first.isStored || first.weightsStored || !first.placedIn.isEmpty {
            return nil
        }
        return "None is recommended for this Mac. \(first.name) is the smallest."
    }
}

/// Short words for where a file is, shared by the file lists.
enum FileWords {
    /// A file of a repository on the provider, in the Discover screen.
    static func repositoryNote(stored: Bool, lfs: Bool) -> String {
        if stored {
            return "stored on this Mac"
        }
        return lfs ? "large file" : "small file"
    }

    /// The symbol of where a file is: this Mac, an archive disk or the provider.
    static func symbol(stored: Bool, archived: Bool) -> String {
        if stored {
            return "internaldrive"
        }
        return archived ? "externaldrive" : "icloud"
    }

    /// What the check mark of a stored variant says on hover.
    static func storedHelp(noneChosen: Bool, variantStored: Bool) -> String {
        if !noneChosen {
            return "On this Mac, in every app chosen above"
        }
        return variantStored ? "Stored on this Mac" : "Its weights are stored on this Mac"
    }
}
