import DedupdClient
import Foundation

/// Where models come from: the sources the daemon downloads from, as it gave
/// them with its apps. The app has no list of its own, so what it says of a
/// source is what the daemon in use can do.
///
/// A model's name says its source: `org/name` is on Hugging Face, and one
/// from another source has that source's host in front.
struct ModelSources: Equatable, Sendable {
    /// Hugging Face first; empty until a daemon has answered.
    var all: [ModelSource] = []

    /// The source of a model, by its name in the library.
    func source(of repo: String) -> ModelSource? {
        all.first { !$0.host.isEmpty && repo.hasPrefix($0.host + "/") } ?? all.first { $0.host.isEmpty }
    }

    /// What the source of a model is called.
    func title(of repo: String) -> String {
        source(of: repo)?.title ?? "the source"
    }

    /// What to mark these repositories of one model with in a list: the name
    /// of their source when it is another than Hugging Face, whose models
    /// have plain names; nil when they are not all from one.
    func mark(of repos: [String]) -> String? {
        let found = Set(repos.compactMap { source(of: $0)?.id })
        guard found.count == 1, let first = repos.first, let source = source(of: first), !source.host.isEmpty else {
            return nil
        }
        return source.title
    }

    /// `org/name`, without the source.
    func name(_ repo: String) -> String {
        guard let host = source(of: repo)?.host, !host.isEmpty else {
            return repo
        }
        return String(repo.dropFirst(host.count + 1))
    }

    /// A model's page at its source; nil for anything that is not a model's
    /// name, so a name the daemon passed on cannot lead to another page of
    /// the site.
    func page(_ repo: String) -> URL? {
        guard ModelSpec(sources: self).isRepository(repo), let source = source(of: repo), let host = source.webHosts.first
        else {
            return nil
        }
        let path = [host, source.modelsUnder, name(repo)].filter { !$0.isEmpty }
        return URL(string: "https://" + path.joined(separator: "/"))
    }

    /// Something of every source in a sentence: `A`, `A or B`, `A, B or C`.
    func each(_ word: String, _ text: (ModelSource) -> String) -> String {
        let texts = all.map(text)
        guard let last = texts.last, texts.count > 1 else {
            return texts.first ?? ""
        }
        return texts.dropLast().joined(separator: ", ") + " \(word) \(last)"
    }
}

extension ModelSource {
    /// The name in the library of this source's model `org/name`.
    func named(_ name: String) -> String {
        host.isEmpty ? name : "\(host)/\(name)"
    }
}
