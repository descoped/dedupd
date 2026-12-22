import DedupdClient
import SwiftUI

/// Asks the owner to confirm deleting a model for good, after listing
/// everything that goes.
struct DeleteSheet: View {
    let plan: DeletePlan

    @Environment(LibraryStore.self) private var library
    @Environment(DaemonStore.self) private var daemon

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(verbatim: "Delete \(plan.repo)?")
                .font(.headline)
            if let blocked = plan.blocked {
                FailureLabel(message: "\(blocked). Nothing can be deleted until that is put right.")
                    .accessibilityIdentifier("delete-blocked")
            } else {
                VStack(alignment: .leading, spacing: 6) {
                    ForEach(Array(plan.steps(daemon.sources).enumerated()), id: \.offset) { index, step in
                        HStack(alignment: .firstTextBaseline, spacing: 6) {
                            Text("\(index + 1).")
                                .monospacedDigit()
                                .foregroundStyle(.secondary)
                            Text(verbatim: step)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                    }
                }
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(plan.steps(daemon.sources).joined(separator: " "))
                .accessibilityIdentifier("delete-steps")
                ForEach(plan.notes, id: \.self) { note in
                    Text(verbatim: note)
                        .font(.callout)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                Text("This cannot be undone.")
                    .font(.callout.weight(.semibold))
            }
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) {
                    library.deleting = nil
                }
                .keyboardShortcut(.cancelAction)
                Button("Delete", role: .destructive) {
                    Task { await library.applyDelete() }
                }
                .disabled(plan.blocked != nil)
                .accessibilityIdentifier("confirm-delete")
            }
        }
        .padding(20)
        .frame(width: 520)
    }
}
