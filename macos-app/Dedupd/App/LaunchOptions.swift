import AppKit

/// How the app was started.
///
/// Every option is written as a pair, `-name value`, the way AppKit reads
/// its own arguments. A name without a value in front of another option
/// shifts the pairs, the last word is then taken for a file to open, and an
/// app started to open a file shows no window of its own.
struct LaunchOptions: Equatable {
    /// The canned daemon a UI test asked for, with `-uiTestFixture <name>`.
    var fixture: FixtureScenario?
    /// Show the menu bar panel in an ordinary window, asked for with
    /// `-panelWindow YES`. A menu bar panel closes when it loses focus, so it
    /// can be neither driven by a UI test nor photographed.
    var showsPanelWindow = false
    /// Open the main window at launch, asked for with `-mainWindow YES`.
    var showsMainWindow = false
    /// The screen to start on, asked for with `-pane <name>`.
    var pane: Pane?
    /// Another home folder for the daemon the app installs: `-daemonHome <dir>`.
    var agentHome: String?
    /// Another launchd label for the daemon the app installs: `-agentLabel <label>`.
    var agentLabel: String?
    /// Where the daemon is, for this run only: `-daemonAddress host:port`.
    /// It is never saved to the preferences.
    var daemonAddress: String?
    /// A release feed on this Mac, for a trial of the updater:
    /// `-updateFeed http://127.0.0.1:<port>/appcast.xml`. Any other address
    /// is ignored.
    var updateFeed: String?
    /// Dark or light for this run whatever the Mac is set to: `-appearance
    /// dark`. The UI tests ask for dark, so the pictures in the docs are.
    /// Any other word is ignored.
    var appearance: NSAppearance.Name?
    /// The options that were named with no value after them.
    var malformed: [String] = []
    /// The app is hosting its unit tests and must leave the real daemon alone.
    var isHostingUnitTests = false

    /// This run may be beside another one: it shows canned data, hosts the
    /// unit tests, or is a trial that follows a daemon of its own.
    var mayRunBesideAnother: Bool {
        fixture != nil || isHostingUnitTests || agentHome != nil || agentLabel != nil || daemonAddress != nil
    }

    init(arguments: [String] = [], environment: [String: String] = [:]) {
        var unfinished: [String] = []
        // The word after the name, unless it is the next option's name or
        // there is none: `-daemonHome -agentLabel x` names no home.
        func value(of flag: String) -> String? {
            guard let index = arguments.firstIndex(of: flag) else {
                return nil
            }
            guard arguments.indices.contains(index + 1), !arguments[index + 1].hasPrefix("-") else {
                unfinished.append(flag)
                return nil
            }
            return arguments[index + 1]
        }
        fixture = value(of: "-uiTestFixture").flatMap(FixtureScenario.init(rawValue:))
        showsPanelWindow = value(of: "-panelWindow") == "YES"
        showsMainWindow = value(of: "-mainWindow") == "YES"
        pane = value(of: "-pane").flatMap(Pane.init(rawValue:))
        agentHome = value(of: "-daemonHome")
        agentLabel = value(of: "-agentLabel")
        daemonAddress = value(of: "-daemonAddress")
        updateFeed = UpdateStore.trialFeed(value(of: "-updateFeed"))
        appearance = value(of: "-appearance").flatMap { ["dark": NSAppearance.Name.darkAqua, "light": .aqua][$0] }
        malformed = unfinished
        isHostingUnitTests = environment["XCTestConfigurationFilePath"] != nil
    }

    init(process: ProcessInfo) {
        self.init(arguments: process.arguments, environment: process.environment)
    }
}
