import DedupdClient
import Foundation

/// What the daemon is asked to download and where to place it.
struct PullRequest: Equatable, Sendable {
    /// `org/repo`, `org/repo:Q4_K_M` or `org/repo@revision`.
    var model: String
    /// The apps to activate it in.
    var apps: [ModelApp]
    var include: [String] = []
    /// Use only what is archived; the provider is not asked.
    var offline = false
    /// An activation of a stored model is shown with the activations, not
    /// the downloads.
    var kind = JobKind.download
}

/// What a piece of typed or pasted text says a model is.
enum ModelAddress: Equatable, Sendable {
    /// A repository, as the library names it: `org/name` on Hugging Face,
    /// with the source's host in front on another source.
    case repository(String)
    /// An address at a source dedupd cannot download from yet; the text is
    /// the source's name.
    case unsupported(String)
}

/// What the text of a search field asks for.
enum TypedText: Equatable, Sendable {
    /// Show this repository, `org/name`.
    case model(String)
    /// Search for these words; none lists what the source offers.
    case words(String)
    /// Nothing is done with the text; the sentence says why.
    case refused(String)
}

/// Reading a model's name or address out of text a person typed or pasted.
///
/// The text is not trusted. The only thing that ever leaves this type is an
/// `org/name`, with the source's own host in front for one that is not on
/// Hugging Face, made of letters, digits, `-`, `_` and `.`, checked the way
/// Hugging Face checks a repository's name. Nothing else of the text is
/// used: not its host (it is compared with a fixed list and then dropped),
/// not the rest of its path, not its query. A text that is anything but a
/// plain name or a plain address on a known host is not an address at all.
struct ModelSpec {
    /// The sources whose names and addresses are read.
    let sources: ModelSources

    /// The repository in a model as the command line writes it:
    /// `org/repo`, `org/repo:Q4_K_M` or `org/repo@revision`. Only the name
    /// is read and checked; what follows it is the daemon's to judge, by
    /// its own rule (`names::parse_model`), which is not written again
    /// here.
    func repository(ofSpec text: String) -> String? {
        let name = text.prefix { $0 != ":" && $0 != "@" }
        // What follows the name is not used, but text with anything in it
        // that a quantization or a revision is never written with is not a
        // model's name at all.
        let rest = text.dropFirst(name.count)
        let plain = rest.utf8.allSatisfy { byte in
            (byte >= 0x30 && byte <= 0x39) || (byte >= 0x41 && byte <= 0x5A) || (byte >= 0x61 && byte <= 0x7A)
                || [0x2D, 0x2E, 0x2F, 0x3A, 0x40, 0x5F].contains(byte)
        }
        return plain && isRepository(String(name)) ? String(name) : nil
    }

    /// The source whose pages are on a host.
    private func source(at host: String) -> ModelSource? {
        sources.all.first { $0.webHosts.contains(host) }
    }

    /// The name of a site near a source that dedupd does not download from.
    private func unsupported(at host: String) -> String? {
        sources.all.lazy.flatMap(\.unsupported).first { $0.host == host }?.title
    }

    /// What an address on huggingface.co can start with that is not an
    /// organisation: its other kinds of repository and its own pages.
    private static let notOrganisations: Set<String> = [
        "datasets", "spaces", "models", "docs", "api", "blog", "collections", "organizations", "settings",
        "join", "login", "pricing", "tasks", "papers", "posts", "chat", "learn", "enterprise", "new",
    ]
    /// The longest text that is read at all.
    private static let longest = 512

    /// One half of `org/name`, by Hugging Face's own rule: up to 96
    /// letters, digits, `-`, `_` and `.`; it starts and ends with a letter,
    /// a digit or `_`; no `--`, no `..`, and it does not end in `.git`.
    static func isNamePart(_ part: some StringProtocol) -> Bool {
        let bytes = Array(part.utf8)
        func isWord(_ byte: UInt8) -> Bool {
            (byte >= 0x30 && byte <= 0x39) || (byte >= 0x41 && byte <= 0x5A) || (byte >= 0x61 && byte <= 0x7A) || byte == 0x5F
        }
        guard let first = bytes.first, let last = bytes.last, bytes.count <= 96, isWord(first), isWord(last) else {
            return false
        }
        guard bytes.allSatisfy({ isWord($0) || $0 == 0x2D || $0 == 0x2E }) else {
            return false
        }
        return !part.contains("--") && !part.contains("..") && !part.hasSuffix(".git")
    }

    /// Whether the text names a model as the library does: `org/name`, with
    /// the source's host in front for one from another source. A host's name
    /// is not an organisation: `hf.co/org` is half an address, not a model.
    func isRepository(_ text: String) -> Bool {
        let parts = sources.name(text).split(separator: "/", omittingEmptySubsequences: false)
        guard parts.count == 2, parts.allSatisfy({ Self.isNamePart($0) }) else {
            return false
        }
        let first = parts[0].lowercased()
        // Without a daemon's list no host is known, so none is told apart
        // from an organisation with a dot in its name.
        if sources.all.isEmpty, first.contains(".") {
            return false
        }
        return !Self.notOrganisations.contains(first) && source(at: first) == nil && unsupported(at: first) == nil
    }

    /// What the text names: a repository, by `org/name` or by its address on
    /// a source; an address on a host that is not supported; or
    /// nothing (words to search for, or something that is not to be used).
    func address(in text: String) -> ModelAddress? {
        let text = text.trimmingCharacters(in: .whitespacesAndNewlines)
        // Only what a name or a plain address is written with: no spaces,
        // no control characters, no backslash or quotes, nothing outside
        // ASCII (so no letter that only looks like another).
        let allowed = Set("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~:/?#[]@!$&'()*+,;=%".utf8)
        guard !text.isEmpty, text.utf8.count <= Self.longest, text.utf8.allSatisfy(allowed.contains) else {
            return nil
        }
        if isRepository(text) {
            return .repository(text)
        }
        let lower = text.lowercased()
        let spelled: String
        if lower.hasPrefix("https://") || lower.hasPrefix("http://") {
            spelled = text
        } else if text.contains("://") {
            // Any other scheme: a file, a script, something else.
            return nil
        } else {
            spelled = "https://" + text
        }
        // The host must be one of the known ones exactly as written, with
        // no name or password before it and no port after it.
        guard let parts = URLComponents(string: spelled), parts.user == nil, parts.password == nil, parts.port == nil,
              let host = parts.encodedHost?.lowercased()
        else {
            return nil
        }
        if let site = unsupported(at: host) {
            return .unsupported(site)
        }
        guard let source = source(at: host) else {
            return nil
        }
        // The first two parts of the path, as they are written: nothing
        // escaped, nothing empty, and each a name Hugging Face would allow.
        // A `.` or `..` anywhere in the path makes it another page than its
        // first two parts say, so such an address is not read.
        let path = parts.percentEncodedPath
        let all = path.split(separator: "/", omittingEmptySubsequences: false).dropFirst()
        // A source may have its models' pages under a part of their own.
        let under = source.modelsUnder
        guard under.isEmpty || all.first.map(String.init) == under else {
            return nil
        }
        let names = all.dropFirst(under.isEmpty ? 0 : 1).prefix(2)
        guard path.hasPrefix("/"), !path.contains("%"), names.count == 2,
              !all.contains(where: { $0 == "." || $0 == ".." })
        else {
            return nil
        }
        let repo = names.joined(separator: "/")
        guard isRepository(repo) else {
            return nil
        }
        return .repository(source.named(repo))
    }

    /// The longest text that is searched for, in characters as a person
    /// sees them and in bytes: one such character can hold any number of
    /// combining marks.
    private static let longestWords = 200
    private static let longestWordsBytes = 800

    /// What a search field's text asks for. A model's name, the name as
    /// the command line writes it (`org/name:Q4_K_M`) or its address shows
    /// that model. Any other text with a `/` in it is taken for an address
    /// that is not one, and is not searched for. The rest is words.
    func typed(_ text: String) -> TypedText {
        let text = text.trimmingCharacters(in: .whitespacesAndNewlines)
        switch address(in: text) {
        case let .repository(repo):
            return .model(repo)
        case let .unsupported(source):
            return .refused(
                "\(source) is not supported. dedupd downloads from "
                    + sources.each("and") { $0.host.isEmpty ? $0.title : $0.host } + ": "
                    + "paste a model's address there, or its name on Hugging Face as org/name."
            )
        case nil:
            break
        }
        if let repo = repository(ofSpec: text) {
            return .model(repo)
        }
        if text.contains("/") || text.contains("\\") {
            // Without a daemon's list there is nothing to compare it with.
            guard !sources.all.isEmpty else {
                return .refused("The daemon has not said where models come from. Start or update it on the Daemon screen.")
            }
            return .refused(
                "That is not a model's name or an address on \(sources.each("or") { $0.webHosts.first ?? $0.title }). "
                    + "Paste an address like https://huggingface.co/org/name, or the name as org/name."
            )
        }
        let isPlain = text.unicodeScalars.allSatisfy { scalar in
            switch scalar.properties.generalCategory {
            case .control, .format, .surrogate, .privateUse, .unassigned, .lineSeparator, .paragraphSeparator:
                false
            default:
                true
            }
        }
        guard text.count <= Self.longestWords, text.utf8.count <= Self.longestWordsBytes, isPlain else {
            return .refused("That text cannot be searched for. Type a few words, or a model's name as org/name.")
        }
        return .words(text)
    }

    /// The repository a text names, when it names one.
    func repository(in text: String) -> String? {
        if case let .repository(repo) = address(in: text) {
            return repo
        }
        return nil
    }
}
