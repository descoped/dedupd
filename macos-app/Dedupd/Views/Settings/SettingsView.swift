import DedupdClient
import SwiftUI

/// The app's own settings: where the daemon is, how the tables look, where
/// each kind of model goes, and what the app tells the owner. The daemon's
/// settings are on the Daemon screen.
struct SettingsView: View {
    @Environment(AppSettings.self) private var settings
    @Environment(DaemonStore.self) private var daemon
    @Environment(UpdateStore.self) private var updates
    /// The address as it is being typed. It becomes the setting on Return
    /// and when the field is left, so the app does not try to reach every
    /// half-typed address.
    @State private var addressDraft = ""
    @FocusState private var addressFocused: Bool
    @State private var addressRefused = false

    var body: some View {
        TabView {
            Tab("General", systemImage: "gearshape") {
                general
            }
            Tab("This Mac", systemImage: "paintpalette") {
                HighlightSettings()
                    .frame(width: 520)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .modifier(MainWindowOpener())
    }

    @ViewBuilder private var general: some View {
        @Bindable var settings = settings
        Form {
            Section("Daemon") {
                TextField("Address", text: $addressDraft, prompt: Text(settings.defaultAddress))
                    .autocorrectionDisabled()
                    .focused($addressFocused)
                    .onSubmit(applyAddress)
                    .onChange(of: addressFocused) { _, focused in
                        if !focused {
                            applyAddress()
                        }
                    }
                    .onAppear {
                        addressDraft = settings.customAddress
                        let saved = addressDraft.trimmingCharacters(in: .whitespacesAndNewlines)
                        addressRefused = !saved.isEmpty && !addressIsValid(address: saved)
                    }
                    .onChange(of: settings.customAddress) { _, address in
                        // Changed elsewhere while this window is open.
                        if !addressFocused {
                            addressDraft = address
                        }
                    }
                    .onDisappear(perform: applyAddress)
                    .accessibilityIdentifier("settings-address")
                if addressRefused {
                    Text("That is not an address of this Mac. Write it as host:port, for example \(settings.defaultAddress).")
                        .font(.caption)
                        .foregroundStyle(.orange)
                        .accessibilityIdentifier("settings-address-refused")
                }
                Text("Leave empty for \(settings.defaultAddress). Change it only if the daemon listens on another port.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                LabeledContent("State", value: daemon.summary)
            }
            Section("Window") {
                Picker("Table rows", selection: $settings.density) {
                    ForEach(RowDensity.allCases) { density in
                        Text(density.title).tag(density)
                    }
                }
                .pickerStyle(.radioGroup)
                Text("Compact rows show one line per model. Larger rows add a second line with the organization and a short description.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            Section("Where new models go") {
                if daemon.apps.isEmpty {
                    Text("Available when the daemon is running.")
                        .foregroundStyle(.secondary)
                }
                ForEach(ModelFormat.allCases) { format in
                    let apps = daemon.apps.apps(taking: format)
                    if !apps.isEmpty {
                        LabeledContent(format.title) {
                            HStack(spacing: 12) {
                                ForEach(apps) { app in
                                    Toggle(daemon.sources.shortTitle(app), isOn: binding(app, format))
                                        .toggleStyle(.checkbox)
                                }
                            }
                        }
                    }
                }
                Text("New downloads are activated in these apps. You can change the choice for each download in Discover.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            Section("Updates") {
                LabeledContent("This app", value: AppVersion.title)
                    .accessibilityIdentifier("settings-app-version")
                if updates.isAvailable {
                    @Bindable var updates = updates
                    Toggle("Check for updates automatically", isOn: $updates.checksAutomatically)
                    HStack {
                        Button("Check for Updates…") {
                            updates.check()
                        }
                        .disabled(!updates.canCheck)
                        Spacer()
                        if let checked = updates.lastChecked {
                            Text(UpdateWords.lastChecked(checked))
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                    }
                    Text(UpdateWords.howItWorks)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                } else {
                    Text(UpdateWords.notChecking)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
            Section("General") {
                Toggle("Notify me when a download finishes or needs attention", isOn: $settings.notifications)
                LoginItemToggle()
            }
            ShellCommandSettings()
        }
        .formStyle(.grouped)
        .frame(width: 520)
        .fixedSize(horizontal: false, vertical: true)
        .onChange(of: settings.address) {
            daemon.start()
        }
    }

    /// Take the typed address into use. Following starts again through the
    /// change of `settings.address`.
    private func applyAddress() {
        let typed = addressDraft.trimmingCharacters(in: .whitespacesAndNewlines)
        // The client's own rule for an address; one that does not pass is
        // not taken into use, and the field says why.
        addressRefused = !typed.isEmpty && !addressIsValid(address: typed)
        if !addressRefused, settings.customAddress != addressDraft {
            settings.customAddress = addressDraft
        }
    }

    private func binding(_ app: ModelApp, _ format: ModelFormat) -> Binding<Bool> {
        Binding {
            settings.apps(for: format, known: daemon.apps).contains(app)
        } set: { enabled in
            settings.setApp(app, for: format, to: enabled, known: daemon.apps)
        }
    }
}
