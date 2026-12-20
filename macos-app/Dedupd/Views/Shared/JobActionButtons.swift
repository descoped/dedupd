import DedupdClient
import SwiftUI

/// The buttons for what can be done to a job, as the daemon lists them.
struct JobActionButtons: View {
    let job: Job

    @Environment(DaemonStore.self) private var daemon
    @Environment(OverrideStore.self) private var override
    @Environment(\.openWindow) private var openWindow

    var body: some View {
        HStack(spacing: 2) {
            ForEach(job.panelActions, id: \.self) { action in
                Button(action.title, systemImage: action.symbol) {
                    Task { await daemon.act(action, on: job) }
                }
                .help(action.help(activation: job.isActivation))
                .accessibilityIdentifier("\(action.name)-\(job.id)")
            }
            if job.overridable {
                // Only the app can agree to this, and only with the system's
                // authentication at the end. The sheets are the main window's.
                Button(job.anywayTitle, systemImage: "nosign") {
                    openWindow(id: MainWindow.id)
                    override.begin(job)
                }
                .labelStyle(.titleAndIcon)
                .foregroundStyle(.red)
                .help("Agree, with Touch ID or your password, to use this model although it was flagged as dangerous")
                .accessibilityIdentifier("anyway-\(job.id)")
            }
        }
        .buttonStyle(.borderless)
        .labelStyle(.iconOnly)
    }
}
