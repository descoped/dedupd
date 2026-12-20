import Foundation

/// What `dedupd shell-command status --json` says about the `dedupd` command
/// on the owner's search path: a link to the program inside this app.
struct ShellCommandState: Equatable, Sendable, Decodable {
    enum Link: String, Equatable, Sendable, Decodable {
        /// Nothing is at the path.
        case absent
        /// A link to this app's program.
        case linked
        /// A link dedupd made, to the program of another copy of the app.
        case elsewhere
        /// A link dedupd made, to a program that is gone.
        case broken
        /// Something dedupd did not make is there; it is never touched.
        case occupied
    }

    /// Where the link is, or would be made.
    var path: String
    var link: Link
    /// Where the link leads, when dedupd made it.
    var target: String?
    /// The program of this app.
    var program: String
    var inApp: Bool

    private enum CodingKeys: String, CodingKey {
        case path, link, target, program
        case inApp = "in_app"
    }
}

/// Making and removing the `dedupd` command on the owner's search path.
protocol ShellCommandControl: Sendable {
    func state() async throws -> ShellCommandState
    /// Make the link, in a folder of the owner's own; no password is asked.
    func install() async throws -> String
    /// Remove the link, when dedupd made it.
    func remove() async throws -> String
}

/// Runs `shell-command` of the `dedupd` the app carries in `Contents/Helpers`.
struct BundledShellCommand: ShellCommandControl {
    private let program = BundledAgent()

    func state() async throws -> ShellCommandState {
        let text = try await program.run(["shell-command", "status", "--json"])
        do {
            return try JSONDecoder().decode(ShellCommandState.self, from: Data(text.utf8))
        } catch {
            throw AgentError.failed("dedupd shell-command status --json answered with something else: \(text)")
        }
    }

    func install() async throws -> String {
        try await program.run(["shell-command", "install"])
    }

    func remove() async throws -> String {
        try await program.run(["shell-command", "remove"])
    }
}

/// A command that answers from fixed data and reacts to what is done to it,
/// for UI tests and previews.
actor FixtureShellCommand: ShellCommandControl {
    private var link: ShellCommandState.Link

    init(link: ShellCommandState.Link = .absent) {
        self.link = link
    }

    func state() -> ShellCommandState {
        ShellCommandState(
            path: "/Users/example/.local/bin/dedupd",
            link: link,
            target: link == .absent ? nil : "/Applications/Dedupd.app/Contents/Helpers/dedupd",
            program: "/Applications/Dedupd.app/Contents/Helpers/dedupd",
            inApp: true
        )
    }

    func install() -> String {
        link = .linked
        return "Put `dedupd` on your search path."
    }

    func remove() -> String {
        link = .absent
        return "Removed the link."
    }
}
