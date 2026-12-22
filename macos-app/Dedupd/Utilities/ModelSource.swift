import DedupdClient
import Foundation

/// Where a model comes from, which its name says: `org/name` is on Hugging
/// Face, `modelscope.cn/org/name` on ModelScope.
extension ModelSource: @retroactive Identifiable {
    public var id: Self { self }

    static let modelScopeHost = "modelscope.cn"

    init(repo: String) {
        self = repo.hasPrefix(Self.modelScopeHost + "/") ? .modelScope : .huggingFace
    }

    var title: String {
        switch self {
        case .huggingFace: "Hugging Face"
        case .modelScope: "ModelScope"
        }
    }

    /// `org/name`, without the source.
    static func name(_ repo: String) -> String {
        ModelSource(repo: repo) == .modelScope ? String(repo.dropFirst(modelScopeHost.count + 1)) : repo
    }

    /// A model's page at its source; nil for anything that is not a model's
    /// name, so a name the daemon passed on cannot lead to another page of
    /// the site.
    static func page(_ repo: String) -> URL? {
        guard ModelSpec.isRepository(repo) else {
            return nil
        }
        return switch ModelSource(repo: repo) {
        case .huggingFace: URL(string: "https://huggingface.co/\(repo)")
        case .modelScope: URL(string: "https://modelscope.cn/models/\(name(repo))")
        }
    }
}
