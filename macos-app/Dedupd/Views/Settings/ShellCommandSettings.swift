import SwiftUI

/// The `dedupd` command in Terminal, as a section of the General settings.
struct ShellCommandSettings: View {
    @Environment(ShellCommandStore.self) private var store

    var body: some View {
        if store.isOffered {
            Section("Command line") {
                content
                    .task { await store.reload() }
            }
        }
    }

    @ViewBuilder private var content: some View {
        switch store.state {
        case .idle, .loading:
            ProgressView().controlSize(.small)
        case let .failed(message):
            Text(message)
                .font(.caption)
                .foregroundStyle(.orange)
        case let .ready(state):
            LabeledContent("Link", value: ShellCommandWords.shown(state.path))
                .textSelection(.enabled)
            Text(ShellCommandWords.status(state))
                .accessibilityIdentifier("shell-command-status")
            HStack {
                if let title = ShellCommandWords.installTitle(state) {
                    Button(title) { Task { await store.install() } }
                        .accessibilityIdentifier("shell-command-install")
                }
                if ShellCommandWords.canRemove(state) {
                    Button("Remove") { Task { await store.remove() } }
                        .accessibilityIdentifier("shell-command-remove")
                }
            }
            .disabled(store.isWorking)
            if let failure = store.lastFailure {
                Text(failure)
                    .font(.caption)
                    .foregroundStyle(.orange)
            }
            if state.link == .linked {
                Text(ShellCommandWords.notFound)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                Text(ShellCommandWords.pathLine(state))
                    .font(.caption.monospaced())
                    .textSelection(.enabled)
            }
            Text(ShellCommandWords.explanation)
                .font(.caption)
                .foregroundStyle(.secondary)
        }
    }
}
