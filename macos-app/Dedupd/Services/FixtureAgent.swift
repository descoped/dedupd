import Foundation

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
