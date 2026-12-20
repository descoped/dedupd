import DedupdClient
import Foundation

/// What can be done to a scanning engine.
enum ScannerAction: Sendable {
    case install
    case update
    case remove
}

/// How the Daemon screen words the scanning engines. The daemon decides what
/// is installed and what is being done; this only says it.
enum ScannerWords {
    /// The question before an install: what it downloads, from whom, where it
    /// goes, and what it costs while it runs.
    static func installMessage(_ engine: ScannerEngine) -> String {
        "dedupd downloads \(ByteFormat.string(engine.downloadBytes)) from the maker's release page, checks the package against "
            + "the hash it expects and against the maker's signature, and keeps \(engine.name) in its own folder. Nothing is "
            + "installed anywhere else on this Mac, and a scanner installed some other way is not used. Then it fetches the "
            + "signatures from the maker's mirror. While \(engine.name) scans it uses about \(ByteFormat.string(engine.memoryBytes)) "
            + "of memory; it starts when a file needs it and stops when it has been idle."
    }

    static func removeMessage(_ engine: ScannerEngine) -> String {
        "dedupd stops \(engine.name) and deletes its folder, with its signatures. Files already checked stay as they are; "
            + "nothing is checked by a scanner again until one is installed."
    }

    /// One line on what the engine is now.
    static func status(_ engine: ScannerEngine, off: Bool) -> String {
        if !engine.available {
            return "There is no build of \(engine.name) for this Mac."
        }
        guard engine.installed else {
            return off ? "Not installed. The scanner is switched off in config.toml." : "Not installed."
        }
        let version = engine.installedVersion.map { " \($0)" } ?? ""
        let signatures = engine.signaturesAt.map { "signatures from \(TimeFormat.full(TimeFormat.date(epoch: $0)))" }
            ?? "no signatures yet"
        let running = engine.running ? "running" : "starts when a file needs it"
        return "Installed\(version); \(signatures); \(running)."
    }

    /// One line on what is being done, with the figures it has.
    static func work(_ work: EngineWork, engineName: String) -> String {
        let what: String
        switch work.stage {
        case .downloading:
            what = work.total > 0
                ? "Downloading \(engineName): \(ByteFormat.string(work.done)) of \(ByteFormat.string(work.total))"
                : "Downloading \(engineName)"
        case .checking: what = "Checking the package"
        case .unpacking: what = "Unpacking"
        case .preparing: what = work.kind == .remove ? "Removing \(engineName)" : "Preparing \(engineName)"
        case .signatures: what = "Fetching signatures"
        }
        return what
    }

    /// How far a download is, 0 to 1; nil when it is not one or not known.
    static func fraction(_ work: EngineWork) -> Double? {
        guard work.running, work.stage == .downloading, work.total > 0 else {
            return nil
        }
        return min(1, Double(work.done) / Double(work.total))
    }

    /// Why the last piece of work stopped, in a sentence, or nil.
    static func failure(_ work: EngineWork?) -> String? {
        guard let work, !work.running else {
            return nil
        }
        return work.failed
    }
}
