import DedupdClient
import Foundation

/// An app the daemon can place a model into. The daemon defines the apps;
/// this is how the app shows them.
extension ModelApp: @retroactive Identifiable {
    public var id: String { name }

    /// The name the daemon's control API uses, also for remembering the
    /// owner's choices and naming controls. What the app is called on screen
    /// is `ModelSources`' to say, because the cache of a source's tools goes
    /// by the source's name for it.
    var name: String {
        switch self {
        case .bionic: "bionic"
        case .ollama: "ollama"
        case .huggingFace: "hf"
        case .sourceCache: "source-cache"
        }
    }

    init?(name: String) {
        guard let app = Self.allCases.first(where: { $0.name == name }) else {
            return nil
        }
        self = app
    }

    /// It only keeps files for developer tools; the others run models.
    var isCache: Bool {
        switch self {
        case .bionic, .ollama: false
        case .huggingFace, .sourceCache: true
        }
    }

    var symbol: String {
        switch self {
        case .bionic: "cpu"
        case .ollama: "shippingbox"
        case .huggingFace, .sourceCache: "tray.full"
        }
    }
}

/// The formats the owner chooses apps for. The choice is remembered for
/// each format, because each app takes different formats; which ones is
/// the daemon's answer (`AppInfo`), from the app profiles.
extension ModelFormat: @retroactive Identifiable {
    public var id: String { name }

    /// The name the choice is remembered by.
    var name: String {
        switch self {
        case .gguf: "gguf"
        case .mlx: "mlx"
        case .other: "other"
        }
    }

    init?(name: String) {
        guard let format = Self.allCases.first(where: { $0.name == name }) else {
            return nil
        }
        self = format
    }

    var title: String {
        switch self {
        case .gguf: "GGUF"
        case .mlx: "MLX"
        case .other: "Other formats"
        }
    }
}

extension [AppInfo] {
    /// The apps dedupd can give a model of this format, in the daemon's
    /// order.
    func apps(taking format: ModelFormat) -> [ModelApp] {
        filter { $0.takes.contains { $0.format == format } }.map(\.app)
    }

    /// Where a new model of this format goes until the owner chooses: the
    /// apps that share the stored files at no cost. A cache, which serves
    /// developer tools, only when no other app takes the format.
    func defaultApps(for format: ModelFormat) -> Set<ModelApp> {
        let free = filter { $0.takes.contains(Taken(format: format, cost: .nothing)) }.map(\.app)
        let apps = free.filter { !$0.isCache }
        return Set(apps.isEmpty ? free : apps)
    }
}
