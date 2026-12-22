import DedupdClient
import Foundation

/// What the canned daemon says each app can do with a model, from the
/// answers recorded of the real app profiles.
extension FixtureData {
    /// What the app profiles answer for a variant: its format, every
    /// app's decision, and the apps that can take it (those answered
    /// `ready`), as the daemon puts them on a variant.
    struct Judged {
        var format: ModelFormat
        var decisions: [Decision]
        var usableBy: [ModelApp] { decisions.filter { $0.state == .ready }.map(\.app) }
    }

    /// What the app profiles answer for a repository the canned daemon
    /// knows, recorded from the real profiles (`RecordedProfiles`). The bit
    /// width of an MLX model is known once its `config.json` is stored; the
    /// canned daemon reads it from the name (`-4bit`).
    static func judged(_ repo: String, formats: [String], stored: Bool) -> Judged {
        var judged = judgedByFormat(repo, formats: formats, stored: stored)
        judged.decisions = judged.decisions.map { inCache($0, repo) }
        return judged
    }

    /// The apps as the real profiles give them, with the cache of the
    /// made-up source, which takes what the Hugging Face cache takes.
    static let apps: [AppInfo] = RecordedProfiles.apps
        + RecordedProfiles.apps.filter { $0.app == .huggingFace }.map { info in
            AppInfo(app: .sourceCache, name: "The Example cache", version: nil, takes: info.takes)
        }

    /// A cache takes only its own source's models, whatever their format
    /// (`profile::not_in_cache`).
    private static func inCache(_ decision: Decision, _ repo: String) -> Decision {
        guard !sources.apps(for: repo).contains(decision.app) else {
            return decision
        }
        var refused = decision
        refused.state = .no
        refused.method = nil
        refused.cost = nil
        refused.reason = decision.app == .huggingFace
            ? "the Hugging Face cache holds only models from Hugging Face; one from Example Hub goes into the Example cache"
            : "the Example cache holds only models from Example Hub, and this one is from Hugging Face"
        return refused
    }

    private static func judgedByFormat(_ repo: String, formats: [String], stored: Bool) -> Judged {
        if formats.contains("gguf") {
            return Judged(format: .gguf, decisions: RecordedProfiles.gguf)
        }
        guard formats.contains("mlx") else {
            return Judged(format: .other, decisions: RecordedProfiles.other)
        }
        let bits = stored ? repo.lowercased().firstMatch(of: /(\d+)-?bit/).flatMap { Int($0.1) } : nil
        let decisions = switch bits {
        case 4: RecordedProfiles.mlx4
        case 6: RecordedProfiles.mlx6
        case 8: RecordedProfiles.mlx8
        default: RecordedProfiles.mlxUnknownBits
        }
        return Judged(format: .mlx, decisions: decisions)
    }
}
