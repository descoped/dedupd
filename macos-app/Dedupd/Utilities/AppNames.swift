import DedupdClient
import Foundation

/// The apps there are with these sources, and what they are called. The
/// cache that a source's own tools read is an app like the others, and only
/// the source can name it.
extension ModelSources {
    /// The apps a model of any of the sources can be put into.
    var apps: [ModelApp] {
        ModelApp.allCases.filter { $0 != .sourceCache || cache != nil }
    }

    /// The apps to show for one model: of the caches only that of its own
    /// source, because the tools ask a source's cache for that source's
    /// models only.
    func apps(for repo: String) -> [ModelApp] {
        let source = source(of: repo)
        return apps.filter { app in
            switch app {
            case .bionic, .ollama: true
            case .huggingFace: source?.host.isEmpty == true
            case .sourceCache: source?.cache != nil
            }
        }
    }

    /// The name shown in the app.
    func title(_ app: ModelApp) -> String {
        switch app {
        case .bionic: "Bionic"
        case .ollama: "Ollama"
        case .huggingFace: "Hugging Face cache"
        case .sourceCache: cache?.title ?? "Source cache"
        }
    }

    /// The name inside a sentence: "the Hugging Face cache".
    func inSentence(_ app: ModelApp) -> String {
        app.isCache ? "the \(title(app))" : title(app)
    }

    /// A name short enough for a table cell.
    func shortTitle(_ app: ModelApp) -> String {
        switch app {
        case .bionic, .ollama: title(app)
        case .huggingFace: "HF cache"
        case .sourceCache: cache?.shortTitle ?? "Source cache"
        }
    }

    /// A name short enough for a tag in a table row.
    func badge(_ app: ModelApp) -> String {
        let short = shortTitle(app)
        return app.isCache && short.hasSuffix(" cache") ? String(short.dropLast(6)) : short
    }

    /// Which tools read from this place. What each takes is the daemon's
    /// to say (the app profiles), not this text's.
    func detail(_ app: ModelApp) -> String {
        switch app {
        case .bionic: "Bionic and LM Studio"
        case .ollama: "Ollama"
        case .huggingFace: "MLX tools, llama.cpp, hf"
        case .sourceCache: cache?.tools ?? ""
        }
    }

    /// Several apps by their short names: "Bionic and HF cache".
    func list(_ apps: [ModelApp]) -> String {
        ListFormatter.localizedString(byJoining: apps.map(shortTitle))
    }

    /// The cache of the one source whose tools have one of their own.
    private var cache: ToolCache? { all.lazy.compactMap(\.cache).first }
}
