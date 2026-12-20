import Foundation

/// What Settings says about the `dedupd` command in Terminal. Plain
/// functions of the command's answer, so a test can call each one.
enum ShellCommandWords {
    static let explanation = "Makes `dedupd` a command in Terminal. It is a link to the copy inside this app, "
        + "so it stays in step when the app updates, and it needs no password."

    /// How the link stands, in a sentence.
    static func status(_ state: ShellCommandState) -> String {
        switch state.link {
        case .absent:
            "Not installed."
        case .linked:
            "Installed. `dedupd` in Terminal runs this app's copy."
        case .elsewhere:
            "Leads to another copy of the app, \(state.target ?? "?"). Install points it at this one."
        case .broken:
            "Leads to a copy of the app that is gone, \(state.target ?? "?"). Install points it at this one."
        case .occupied:
            "A file named dedupd is already there, and this app did not make it, so it is left alone."
        }
    }

    /// The button that makes the link; nil when it must not be pressed.
    static func installTitle(_ state: ShellCommandState) -> String? {
        switch state.link {
        case .absent: "Install"
        case .elsewhere, .broken: "Install Here"
        case .linked, .occupied: nil
        }
    }

    /// Whether the link is one this app made and may remove.
    static func canRemove(_ state: ShellCommandState) -> Bool {
        switch state.link {
        case .linked, .elsewhere, .broken: true
        case .absent, .occupied: false
        }
    }

    /// The path as a person writes it: the home folder as `~`.
    static func shown(_ path: String, home: String = NSHomeDirectory()) -> String {
        path == home || path.hasPrefix(home + "/") ? "~" + path.dropFirst(home.count) : path
    }

    /// The line that adds the link's folder to the search path, for a shell
    /// that does not have it. The home folder is written `$HOME`.
    static func pathLine(_ state: ShellCommandState, home: String = NSHomeDirectory()) -> String {
        let folder = (state.path as NSString).deletingLastPathComponent
        let written = folder == home || folder.hasPrefix(home + "/") ? "$HOME" + folder.dropFirst(home.count) : folder
        return "export PATH=\"\(written):$PATH\""
    }

    /// Said under an installed link: macOS puts no folder of the owner's on
    /// the search path by itself.
    static let notFound = "If Terminal says “command not found”, add the folder to your search path:"
}
