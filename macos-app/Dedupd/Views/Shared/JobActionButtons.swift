import DedupdClient
import SwiftUI

/// The buttons for what can be done to a job, as the daemon lists them.
struct JobActionButtons: View {
    let job: Job

    @Environment(DaemonStore.self) private var daemon
    @Environment(OverrideStore.self) private var override
    @Environment(WindowControl.self) private var windows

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
                Button(job.anywayTitle, systemImage: "exclamationmark.triangle") {
                    windows.show()
                    override.begin(job)
                }
                // The glyph only, like the other buttons of the row: a wide red
                // label invites a click. The title is still the button's
                // accessibility label and its tooltip names the whole way. Not
                // the no-entry sign: that is the row's status mark.
                .foregroundStyle(.red)
                .help(
                    "\(job.isActivation ? "Activate" : "Download") anyway: agree, with your login password or Touch ID, "
                        + "to use this model although it was flagged as dangerous"
                )
                .accessibilityIdentifier("anyway-\(job.id)")
            }
        }
        .buttonStyle(.borderless)
        .labelStyle(.iconOnly)
    }
}
