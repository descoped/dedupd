import Foundation
import Testing

@testable import Dedupd

@Suite("The dedupd command in Terminal")
struct ShellCommandTests {
    private final class Marker {}

    private func state(_ link: ShellCommandState.Link, path: String = "/Users/example/.local/bin/dedupd") -> ShellCommandState {
        ShellCommandState(
            path: path,
            link: link,
            target: link == .absent ? nil : "/Applications/Dedupd.app/Contents/Helpers/dedupd",
            program: "/Applications/Dedupd.app/Contents/Helpers/dedupd",
            inApp: true
        )
    }

    private struct Refusing: ShellCommandControl {
        func state() async throws -> ShellCommandState { throw AgentError.failed("not today") }
        func install() async throws -> String { throw AgentError.failed("no room in that folder") }
        func remove() async throws -> String { throw AgentError.failed("not ours") }
    }

    @Test("The app reads what `dedupd shell-command status --json` prints")
    func decodes() throws {
        let url = try #require(
            Bundle(for: Marker.self).url(forResource: "shell-command", withExtension: "json", subdirectory: "control"),
            "the recorded shell-command.json is not in the test bundle"
        )
        let read = try JSONDecoder().decode(ShellCommandState.self, from: Data(contentsOf: url))
        #expect(read.link == .linked && read.inApp)
        #expect(read.path == "/Users/example/.local/bin/dedupd")
        #expect(read.target == read.program)
    }

    @Test("Each state is told in a sentence, and only what may be pressed is offered")
    func words() {
        #expect(ShellCommandWords.installTitle(state(.absent)) == "Install")
        #expect(ShellCommandWords.installTitle(state(.elsewhere)) == "Install Here")
        #expect(ShellCommandWords.installTitle(state(.broken)) == "Install Here")
        #expect(ShellCommandWords.installTitle(state(.linked)) == nil)
        #expect(ShellCommandWords.installTitle(state(.occupied)) == nil, "a file that is not ours is never written over")
        #expect(!ShellCommandWords.canRemove(state(.absent)))
        #expect(!ShellCommandWords.canRemove(state(.occupied)), "nor removed")
        #expect(ShellCommandWords.canRemove(state(.linked)) && ShellCommandWords.canRemove(state(.broken)))
        #expect(ShellCommandWords.status(state(.absent)) == "Not installed.")
        #expect(ShellCommandWords.status(state(.occupied)).contains("left alone"))
        #expect(ShellCommandWords.status(state(.broken)).contains("is gone"))
        #expect(ShellCommandWords.status(state(.elsewhere)).contains("another copy"))
        #expect(ShellCommandWords.status(state(.linked)).hasPrefix("Installed."))
    }

    @Test("Paths are written with ~ and $HOME for the home folder only")
    func paths() {
        let home = "/Users/example"
        #expect(ShellCommandWords.shown("/Users/example/.local/bin/dedupd", home: home) == "~/.local/bin/dedupd")
        #expect(ShellCommandWords.shown("/Users/exampled/bin", home: home) == "/Users/exampled/bin")
        #expect(ShellCommandWords.shown("/usr/local/bin/dedupd", home: home) == "/usr/local/bin/dedupd")
        #expect(ShellCommandWords.pathLine(state(.linked), home: home) == #"export PATH="$HOME/.local/bin:$PATH""#)
        let elsewhere = state(.linked, path: "/usr/local/bin/dedupd")
        #expect(ShellCommandWords.pathLine(elsewhere, home: home) == #"export PATH="/usr/local/bin:$PATH""#)
    }

    @Test("Install and remove change the state the store shows, one at a time")
    @MainActor func storeWorks() async {
        let store = ShellCommandStore(control: FixtureShellCommand(), isOffered: true)
        await store.reload()
        #expect(store.state.value?.link == .absent)
        await store.install()
        #expect(store.state.value?.link == .linked)
        #expect(store.lastOutput == "Put `dedupd` on your search path." && store.lastFailure == nil)
        await store.remove()
        #expect(store.state.value?.link == .absent)
        #expect(store.lastOutput == "Removed the link.")
    }

    @Test("A failure is shown, and the state is read again")
    @MainActor func storeShowsFailures() async {
        let store = ShellCommandStore(control: Refusing(), isOffered: true)
        await store.install()
        #expect(store.lastFailure == "no room in that folder")
        #expect(store.state.failure == "not today", "the state is read again after the failure")
        await store.remove()
        #expect(store.lastFailure == "not ours" && store.lastOutput == nil)
    }

    @Test("A copy that is not the installed app offers nothing and runs nothing")
    @MainActor func notOffered() async {
        let store = ShellCommandStore(control: Refusing(), isOffered: false)
        await store.reload()
        await store.install()
        #expect(store.state == .idle && store.lastFailure == nil)
    }
}
