import Foundation
import Observation

/// The `dedupd` command in Terminal: whether it is installed, and making or
/// removing it.
@MainActor
@Observable
final class ShellCommandStore {
    private(set) var state: Loaded<ShellCommandState> = .idle
    /// An install or a removal is running.
    private(set) var isWorking = false
    /// Why the last install or removal failed.
    private(set) var lastFailure: String?
    /// This copy of the app may make the link: the one installed in
    /// /Applications, not a trial, a canned daemon or a build run from Xcode,
    /// whose program the next build replaces.
    let isOffered: Bool

    @ObservationIgnored private let control: any ShellCommandControl

    init(control: any ShellCommandControl, isOffered: Bool) {
        self.control = control
        self.isOffered = isOffered
    }

    func reload() async {
        guard isOffered else {
            return
        }
        do {
            state = .ready(try await control.state())
        } catch {
            state = .failed(describe(error))
        }
    }

    func install() async {
        await work { try await $0.install() }
    }

    func remove() async {
        await work { try await $0.remove() }
    }

    private func work(_ action: (any ShellCommandControl) async throws -> String) async {
        guard isOffered, !isWorking else {
            return
        }
        isWorking = true
        defer { isWorking = false }
        lastFailure = nil
        do {
            _ = try await action(control)
        } catch {
            lastFailure = describe(error)
        }
        await reload()
    }
}
