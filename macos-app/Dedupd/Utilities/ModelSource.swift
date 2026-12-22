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
        if let named = all.first(where: { !$0.host.isEmpty && repo.hasPrefix($0.host + "/") }) {
            return named
        }
        // A host in front that is none of these: Ollama's own library, or a
        // source this daemon does not have.
        return Self.host(repo) == nil ? all.first { $0.host.isEmpty } : nil
    }

    /// The host in front of `org/name`, if there is one.
    private static func host(_ repo: String) -> String? {
        let parts = repo.split(separator: "/")
        return parts.count > 2 ? String(parts[0]) : nil
    }

    /// What the source of a model is called.
    func title(of repo: String) -> String {
        if let source = source(of: repo) {
            return source.title
        }
        let host = Self.host(repo)
        return host == "registry.ollama.ai" ? "Ollama library" : host ?? "the source"
    }

    /// The sources of these repositories, each once.
    func titles(of repos: [String]) -> [String] {
        var found: [String] = []
        for title in repos.map(title(of:)) where !found.contains(title) {
            found.append(title)
        }
        return found
    }

    /// Where the repositories of one model are from, in a table's cell.
    func label(of repos: [String]) -> String {
        let titles = titles(of: repos)
        return titles.count == 1 ? titles[0] : "\(titles.count) sources"
    }

    /// The same as a mark beside the name, where there is no column for it;
    /// nil when all are from Hugging Face, whose models have plain names.
    func mark(of repos: [String]) -> String? {
        guard !all.isEmpty, repos.contains(where: { source(of: $0)?.host.isEmpty != true }) else {
            return nil
        }
        return label(of: repos)
    }

    /// Whether a list needs a column for it: not with one source only.
    var needColumn: Bool { all.count > 1 }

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
