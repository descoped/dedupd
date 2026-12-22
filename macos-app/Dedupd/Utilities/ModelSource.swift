import DedupdClient
import Foundation

/// Where models come from. Which sources there are, and everything the app
/// says of one, comes from the list the daemon and the command use too
/// (`modelSources`), so a source left out of a build is nowhere in the app.
///
/// A model's name says its source: `org/name` is on Hugging Face, and one
/// from another source has that source's host in front.
extension ModelSource {
    /// Every source of this build, Hugging Face first.
    static let all = modelSources()
    static var huggingFace: ModelSource { all[0] }

    /// The source of a model, by its name in the library.
    init(repo: String) {
        self = Self.all.first { !$0.host.isEmpty && repo.hasPrefix($0.host + "/") } ?? .huggingFace
    }

    /// The name in the library of this source's model `org/name`.
    func named(_ name: String) -> String {
        host.isEmpty ? name : "\(host)/\(name)"
    }

    /// `org/name`, without the source.
    static func name(_ repo: String) -> String {
        let host = ModelSource(repo: repo).host
        return host.isEmpty ? repo : String(repo.dropFirst(host.count + 1))
    }

    /// A model's page at its source; nil for anything that is not a model's
    /// name, so a name the daemon passed on cannot lead to another page of
    /// the site.
    static func page(_ repo: String) -> URL? {
        guard ModelSpec.isRepository(repo) else {
            return nil
        }
        let source = ModelSource(repo: repo)
        let path = [source.webHosts[0], source.modelsUnder, name(repo)].filter { !$0.isEmpty }
        return URL(string: "https://" + path.joined(separator: "/"))
    }

    /// Something of every source in a sentence: `A`, `A or B`, `A, B or C`.
    static func each(_ word: String, _ text: (ModelSource) -> String) -> String {
        let texts = all.map(text)
        guard let last = texts.last, texts.count > 1 else {
            return texts.first ?? ""
        }
        return texts.dropLast().joined(separator: ", ") + " \(word) \(last)"
    }
}
