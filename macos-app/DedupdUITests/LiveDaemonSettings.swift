import Foundation
import XCTest

/// What the live test is told about the daemon it runs against, from the
/// environment `just app-live` sets.
struct LiveDaemonSettings {
    let address: String
    /// The daemon's home folder: the daemon asks for the token in it.
    let home: String

    static func fromEnvironment() throws -> LiveDaemonSettings {
        let environment = ProcessInfo.processInfo.environment
        func given(_ name: String) -> String {
            (environment[name] ?? "").trimmingCharacters(in: .whitespaces)
        }
        let address = given("DEDUPD_LIVE_ADDRESS")
        try XCTSkipIf(address.isEmpty, "set DEDUPD_LIVE_ADDRESS to run against a daemon")
        let home = given("DEDUPD_LIVE_HOME")
        try XCTSkipIf(home.isEmpty, "set DEDUPD_LIVE_HOME to the daemon's home folder")
        return LiveDaemonSettings(address: address, home: home)
    }

    var launchArguments: [String] {
        ["-mainWindow", "YES", "-daemonAddress", address, "-daemonHome", home, "-pane", "discover"]
    }
}
