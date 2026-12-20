import Foundation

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
        return "Put dedupd on your search path."
    }

    func remove() -> String {
        link = .absent
        return "Removed the link."
    }
}
