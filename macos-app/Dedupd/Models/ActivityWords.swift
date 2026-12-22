import DedupdClient
import Foundation

extension ActivityEntry {
    /// The symbol for what was done.
    var symbol: String {
        switch action {
        case .activate: "plus.circle"
        case .deactivate: "minus.circle"
        case .archive: "archivebox"
        case .restore: "arrow.uturn.backward.circle"
        case .delete: "trash"
        case .scan: "exclamationmark.shield.fill"
        case .override: "key.fill"
        }
    }

    /// What the row is about: the model, or for an entry that has none (the
    /// key for agreeing to flagged models was enrolled or replaced), a name.
    var subject: String {
        repo.isEmpty ? "Key for agreeing to flagged models" : repo
    }

    /// What did not happen, in front of the reason: "Not activated in Ollama".
    func failureTitle(_ sources: ModelSources) -> String {
        let app = app.map { " in \(sources.inSentence($0))" } ?? ""
        return switch action {
        case .activate: "Not activated\(app)"
        case .deactivate: "Not deactivated\(app)"
        case .archive: "Not archived"
        case .restore: "Not restored"
        case .delete: "Not deleted"
        case .scan: "Found by the virus scanner"
        case .override: "Not agreed to"
        }
    }
}
