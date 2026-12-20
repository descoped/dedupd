import DedupdClient
import Foundation

/// How the Daemon screen words the virus scanner. The daemon decides what
/// is found, what is set up and what is being done; this only says it.
enum ScannerWords {
    /// The question before the set-up: what dedupd does with the ClamAV that
    /// is on this Mac, what it downloads and from whom, where it goes, and
    /// what it costs while it runs.
    static func setUpMessage(_ engine: ScannerEngine) -> String {
        let place = engine.location.map { " in \($0)" } ?? ""
        return "dedupd uses the \(engine.name) you installed\(place). It does not change \(engine.name)'s own settings "
            + "or signatures. It fetches about \(ByteFormat.string(engine.signaturesBytes)) of signatures from the maker's "
            + "mirror into dedupd's own folder and runs \(engine.name) from there with settings of its own. While "
            + "\(engine.name) scans it uses about \(ByteFormat.string(engine.memoryBytes)) of memory; it starts when a file "
            + "needs it and stops when it has been idle."
    }

    /// One line on what the scanner is now.
    static func status(_ engine: ScannerEngine, off: Bool, ownSocket: Bool) -> String {
        if ownSocket {
            return "dedupd asks the clamd named in config.toml and sets nothing up."
        }
        if off {
            return "Switched off in config.toml."
        }
        guard engine.found else {
            return engine.problem ?? "\(engine.name) is not installed."
        }
        let version = engine.version.map { " \($0)" } ?? ""
        guard engine.setUp else {
            return "\(engine.name)\(version) is installed. It is not set up for dedupd yet."
        }
        let signatures = engine.signaturesAt.map { "signatures from \(TimeFormat.full(TimeFormat.date(epoch: $0)))" }
            ?? "no signatures yet"
        let running = engine.running ? "running" : "starts when a file needs it"
        return "\(engine.name)\(version) is set up; \(signatures); \(running)."
    }

    /// One line on what is being done.
    static func work(engineName: String) -> String {
        "Fetching signatures for \(engineName)"
    }

    /// Why the last piece of work stopped, in a sentence, or nil.
    static func failure(_ work: EngineWork?) -> String? {
        guard let work, !work.running else {
            return nil
        }
        return work.failed
    }
}
