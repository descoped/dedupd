import Foundation
import XCTest

/// What the live test is told about the daemon it runs against, from the
/// environment `just app-live` sets.
struct LiveDaemonSettings {
    let address: String
    /// The daemon's home folder: the daemon asks for the token in it.
    let home: String
    /// What was asked for, as `org/name:variant`.
    let model: String
    let repository: String
    let variant: String

    static func fromEnvironment() throws -> LiveDaemonSettings {
        let environment = ProcessInfo.processInfo.environment
        func given(_ name: String) -> String {
            (environment[name] ?? "").trimmingCharacters(in: .whitespaces)
        }
        let address = given("DEDUPD_LIVE_ADDRESS")
        try XCTSkipIf(address.isEmpty, "set DEDUPD_LIVE_ADDRESS to run against a daemon")
        let home = given("DEDUPD_LIVE_HOME")
        try XCTSkipIf(home.isEmpty, "set DEDUPD_LIVE_HOME to the daemon's home folder")
        let model = environment["DEDUPD_LIVE_MODEL"] ?? "bartowski/SmolLM2-135M-Instruct-GGUF:Q4_K_M"
        let parts = model.split(separator: ":").map(String.init)
        let repository = try XCTUnwrap(parts.first, "DEDUPD_LIVE_MODEL is empty")
        return LiveDaemonSettings(
            address: address,
            home: home,
            model: model,
            repository: repository,
            variant: parts.count > 1 ? parts[1] : "all files"
        )
    }

    var launchArguments: [String] {
        ["-mainWindow", "YES", "-daemonAddress", address, "-daemonHome", home, "-pane", "discover"]
    }
}
