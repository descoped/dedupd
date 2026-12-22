import SwiftUI

/// Where the app starts. A second app ends here, before it has made a menu
/// bar icon or called the daemon.
@main
enum Start {
    static func main() {
        if !LaunchOptions(process: .processInfo).mayRunBesideAnother, !SingleInstance.shared.claim() {
            SingleInstance.shared.handOver()
            return
        }
        DedupdApp.main()
    }
}

/// The dedupd app: an icon in the menu bar that is always there, and a
/// window for everything else.
///
/// The app holds no model data of its own. Everything it shows comes from the
/// daemon's control API, so the daemon keeps working when the app is closed.
/// Closing the window leaves the icon; quitting the app leaves the daemon.
struct DedupdApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var delegate
    private let environment = AppEnvironment.shared

    var body: some Scene {
        MenuBarExtra {
            MenuPanel()
                .appEnvironment(environment)
        } label: {
            MenuBarLabel(environment: environment)
        }
        .menuBarExtraStyle(.window)

        Window("dedupd", id: MainWindow.id) {
            MainWindow()
                .appEnvironment(environment)
        }
        .defaultSize(width: 1440, height: 860)
        .defaultLaunchBehavior(environment.opensMainWindowAtLaunch ? .presented : .suppressed)
        .restorationBehavior(.disabled)
        .commands {
            MainCommands(environment: environment)
        }

        Settings {
            SettingsView()
                .appEnvironment(environment)
        }
    }
}

/// The menu bar's own commands for the main window.
struct MainCommands: Commands {
    let environment: AppEnvironment

    var body: some Commands {
        CommandGroup(replacing: .appInfo) {
            Button("About dedupd") {
                // The bundle's own version is a number even in a development build.
                NSApp.orderFrontStandardAboutPanel(options: [.applicationVersion: AppVersion.current, .version: ""])
            }
            if environment.updates.isAvailable {
                Button("Check for Updates…") {
                    environment.updates.check()
                }
                .disabled(!environment.updates.canCheck)
            }
        }
        CommandGroup(replacing: .newItem) {
            // The app has no document to create: the menu has no New item.
        }
        CommandMenu("Go") {
            ForEach(Array(Pane.allCases.enumerated()), id: \.element) { index, pane in
                // Command-1 to Command-9: a tenth screen has no digit.
                if index < 9, let digit = "\(index + 1)".first {
                    Button(pane.title) {
                        environment.showMainWindow(pane)
                    }
                    .keyboardShortcut(KeyEquivalent(digit), modifiers: .command)
                } else {
                    Button(pane.title) {
                        environment.showMainWindow(pane)
                    }
                }
            }
        }
        CommandGroup(after: .toolbar) {
            Button("Scan App Folders Now") {
                Task { await environment.daemon.scan() }
            }
            .keyboardShortcut("r", modifiers: [.command, .shift])
            .disabled(!environment.daemon.isRunning || environment.daemon.isScanning)
        }
    }
}
