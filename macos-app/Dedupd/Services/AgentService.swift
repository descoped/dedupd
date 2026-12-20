import Foundation
import ServiceManagement
import Synchronization

/// What the `dedupd` command says about the launchd agent that keeps the
/// daemon running.
struct AgentState: Equatable, Sendable, Decodable {
    /// The agent's name in launchd.
    var label: String
    /// The agent's definition under `~/Library/LaunchAgents`.
    var plist: String
    var installed: Bool
    var running: Bool
    var home: String
    /// The copy of `dedupd` the agent runs.
    var program: String
    /// The version of that copy; nil when it is not there.
    var installedVersion: String?
    /// The version of the `dedupd` inside this app.
    var version: String
    /// Whether that copy is the very build inside this app. Two builds can
    /// carry one version number; nil when the command does not say.
    var sameBuild: Bool?
    var log: String

    private enum CodingKeys: String, CodingKey {
        case label, plist, installed, running, home, program, version, log
        case installedVersion = "installed_version"
        case sameBuild = "same_build"
    }

    /// The app carries another daemon than the one installed: another
    /// version, or another build of the same version.
    var needsUpdate: Bool {
        installed && installedVersion != nil && (installedVersion != version || sameBuild == false)
    }

    /// What is different about the installed daemon, in a sentence.
    var updateReason: String {
        if installedVersion != version {
            return "The installed daemon is version \(installedVersion ?? "?"); this app carries \(version)."
        }
        return "The installed daemon is another build of version \(version) than the one in this app."
    }
}

enum AgentError: Error, Equatable {
    /// The app was built without the daemon inside it.
    case notBundled
    /// The command ran and failed; the text is what it wrote.
    case failed(String)

    var message: String {
        switch self {
        case .notBundled:
            "This build of the app has no dedupd inside it. Install the daemon from a terminal with `dedupd install`."
        case let .failed(text):
            text
        }
    }
}

/// Installing, removing, starting and stopping the daemon's launchd agent.
protocol AgentControl: Sendable {
    func state() async throws -> AgentState
    /// Copy the daemon to its home folder, register the agent and start it.
    /// Run again, it replaces the installed daemon with the one in the app.
    func install(setEnvironment: Bool) async throws -> String
    /// Stop the daemon and remove the agent. Models and the store are left
    /// alone.
    func uninstall() async throws -> String
    func start() async throws -> String
    func stop() async throws -> String
}

/// Runs the `dedupd` command the app carries in `Contents/Helpers`.
struct BundledAgent: AgentControl {
    /// Another home folder than `~/.dedupd`, for a trial.
    var home: String?
    /// Another launchd label than the daemon's own, for a trial.
    var label: String?

    /// Where the build puts the daemon inside the app.
    static var executable: URL {
        Bundle.main.bundleURL.appending(path: "Contents/Helpers/dedupd")
    }

    func state() async throws -> AgentState {
        let text = try await run(["agent", "--json"])
        do {
            return try JSONDecoder().decode(AgentState.self, from: Data(text.utf8))
        } catch {
            throw AgentError.failed("dedupd agent --json answered with something else: \(text)")
        }
    }

    func install(setEnvironment: Bool) async throws -> String {
        try await run(["install"] + (setEnvironment ? ["--env"] : []))
    }

    func uninstall() async throws -> String {
        try await run(["uninstall"])
    }

    func start() async throws -> String {
        try await run(["start"])
    }

    func stop() async throws -> String {
        try await run(["stop"])
    }

    /// The whole command line after the program's name.
    func arguments(_ command: [String]) -> [String] {
        var arguments: [String] = []
        if let home {
            arguments += ["--home", home]
        }
        arguments += command
        if let label {
            arguments += ["--label", label]
        }
        return arguments
    }

    /// Run the bundled command with these arguments; `BundledShellCommand` uses it too.
    func run(_ command: [String]) async throws -> String {
        let executable = Self.executable
        guard FileManager.default.isExecutableFile(atPath: executable.path) else {
            throw AgentError.notBundled
        }
        let arguments = arguments(command)
        return try await withCheckedThrowingContinuation { continuation in
            DispatchQueue.global(qos: .userInitiated).async {
                continuation.resume(with: Result { try Self.launch(executable, arguments) })
            }
        }
    }

    /// How long a command is given. The slowest, `install`, copies the
    /// program and asks launchd twice.
    static let patience: TimeInterval = 60

    /// Run a program to its end and return what it wrote. One that is not
    /// done after `patience` is stopped and reported as a failure, so the
    /// screen's action always ends.
    static func launch(_ executable: URL, _ arguments: [String], patience: TimeInterval = patience) throws -> String {
        let process = Process()
        process.executableURL = executable
        process.arguments = arguments
        let output = Pipe()
        let errors = Pipe()
        process.standardOutput = output
        process.standardError = errors
        process.standardInput = FileHandle.nullDevice
        do {
            try process.run()
        } catch {
            throw AgentError.failed("Could not run \(executable.path): \(error.localizedDescription)")
        }
        let gaveUp = Mutex(false)
        let timer = DispatchSource.makeTimerSource(queue: .global(qos: .userInitiated))
        timer.schedule(deadline: .now() + patience)
        timer.setEventHandler {
            gaveUp.withLock { $0 = true }
            process.terminate()
        }
        timer.resume()
        // The two pipes are read as they fill, so a long complaint cannot
        // fill one while the other is waited for.
        let written = Mutex(Data())
        let complaint = Mutex(Data())
        let ended = DispatchSemaphore(value: 0)
        func read(_ pipe: Pipe, into keep: @escaping @Sendable (Data) -> Void) {
            pipe.fileHandleForReading.readabilityHandler = { handle in
                let data = handle.availableData
                if data.isEmpty {
                    handle.readabilityHandler = nil
                    ended.signal()
                } else {
                    keep(data)
                }
            }
        }
        read(output) { data in written.withLock { $0.append(data) } }
        read(errors) { data in complaint.withLock { $0.append(data) } }
        process.waitUntilExit()
        timer.cancel()
        // What it wrote is read to its end. Something it started that
        // outlives it and holds a pipe open is not waited for.
        let limit = DispatchTime.now() + 2
        // One signal for each of the two pipes, so two waits; the second is
        // not made when the first has timed out.
        let firstEnded = ended.wait(timeout: limit)
        let secondEnded = firstEnded == .timedOut ? firstEnded : ended.wait(timeout: limit)
        if firstEnded == .timedOut || secondEnded == .timedOut {
            output.fileHandleForReading.readabilityHandler = nil
            errors.fileHandleForReading.readabilityHandler = nil
        }
        let said = String(bytes: written.withLock { $0 }, encoding: .utf8) ?? ""
        let complained = String(bytes: complaint.withLock { $0 }, encoding: .utf8) ?? ""
        if gaveUp.withLock({ $0 }) {
            throw AgentError.failed(
                "dedupd \(arguments.joined(separator: " ")) did not finish in \(Int(patience)) seconds and was stopped."
            )
        }
        guard process.terminationStatus == 0 else {
            let text = complained.trimmingCharacters(in: .whitespacesAndNewlines)
            throw AgentError.failed(text.isEmpty ? "dedupd \(arguments.joined(separator: " ")) failed." : text)
        }
        return said.trimmingCharacters(in: .whitespacesAndNewlines)
    }
}

/// An agent control that runs nothing and says why, for a launch whose
/// trial options cannot be followed.
struct RefusingAgent: AgentControl {
    var why: String

    func state() async throws -> AgentState { throw AgentError.failed(why) }
    func install(setEnvironment _: Bool) async throws -> String { throw AgentError.failed(why) }
    func uninstall() async throws -> String { throw AgentError.failed(why) }
    func start() async throws -> String { throw AgentError.failed(why) }
    func stop() async throws -> String { throw AgentError.failed(why) }
}

/// An agent that answers from fixed data, for UI tests and previews.
struct FixtureAgent: AgentControl {
    var installed = true

    func state() async throws -> AgentState {
        AgentState(
            label: "io.descoped.dedupd.daemon",
            plist: "/Users/example/Library/LaunchAgents/io.descoped.dedupd.daemon.plist",
            installed: installed,
            running: installed,
            home: "/Users/example/.dedupd",
            program: "/Users/example/.dedupd/bin/dedupd",
            installedVersion: installed ? AppVersion.current : nil,
            version: AppVersion.current,
            log: "/Users/example/.dedupd/daemon.log"
        )
    }

    func install(setEnvironment _: Bool) async throws -> String { "Installed and started the daemon." }
    func uninstall() async throws -> String { "Stopped the daemon and removed the agent." }
    func start() async throws -> String { "Started the daemon." }
    func stop() async throws -> String { "Stopped the daemon." }
}

/// Whether macOS opens the app at login, and the way to change it.
@MainActor
protocol LoginItemControl {
    var isEnabled: Bool { get }
    func set(_ enabled: Bool) throws
}

/// The app's login item as macOS keeps it. The owner can also change it in
/// System Settings › General › Login Items.
struct SystemLoginItem: LoginItemControl {
    var isEnabled: Bool {
        SMAppService.mainApp.status == .enabled
    }

    func set(_ enabled: Bool) throws {
        if enabled {
            try SMAppService.mainApp.register()
        } else {
            try SMAppService.mainApp.unregister()
        }
    }
}

/// A login item that is only remembered, for tests and canned daemons: the
/// real one would register the test host with macOS.
@MainActor
final class FixtureLoginItem: LoginItemControl {
    private(set) var isEnabled: Bool
    /// What `set` fails with, when a test wants it to.
    var refusal: (any Error)?

    init(isEnabled: Bool = false) {
        self.isEnabled = isEnabled
    }

    func set(_ enabled: Bool) throws {
        if let refusal {
            throw refusal
        }
        isEnabled = enabled
    }
}
