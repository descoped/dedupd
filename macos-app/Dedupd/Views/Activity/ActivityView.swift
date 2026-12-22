import DedupdClient
import SwiftUI

/// What happened to the models in the apps: the archive or restore and the
/// activations that are running, then each activation, deactivation,
/// archive and restore with its result, a refusal or a failure included.
/// Double-click a line to open the model in the Library.
struct ActivityView: View {
    @Environment(DaemonStore.self) private var daemon
    @Environment(ActivityStore.self) private var activity
    @Environment(LibraryStore.self) private var library
    @Environment(DiscoverStore.self) private var discover
    @Environment(Navigation.self) private var navigation
    @State private var selection: ActivityLine?

    var body: some View {
        // The sidebar keeps the list current; this screen only shows it.
        content
            .paneContent()
            .navigationTitle(Pane.activity.title)
            .navigationSubtitle(Pane.activity.subtitle)
            // Seen once it is on the screen, also what arrives while it is.
            .onChange(of: activity.entries.first?.id, initial: true) {
                activity.markSeen()
            }
    }

    @ViewBuilder private var content: some View {
        if !daemon.isRunning {
            DaemonAwayView()
        } else if activity.entries.isEmpty, activity.runningCount == 0 {
            ContentUnavailableView {
                Label("Nothing has happened yet", systemImage: Pane.activity.symbol)
            } description: {
                Text("When a model is activated in an app, taken out of one, archived or restored, it is listed here.")
            } actions: {
                Button("Open the Library") {
                    navigation.pane = .library
                }
            }
        } else {
            List(selection: $selection) {
                if activity.runningCount > 0 {
                    Section("Now") {
                        if let move = activity.move {
                            RunningMoveRow(move: move)
                                .tag(ActivityLine.move)
                        }
                        ForEach(activity.running) { job in
                            RunningActivationRow(job: job)
                                .tag(ActivityLine.job(job.id))
                        }
                    }
                }
                Section(activity.runningCount == 0 ? "" : "Earlier") {
                    ForEach(activity.entries, id: \.id) { entry in
                        ActivityRow(entry: entry)
                            .tag(ActivityLine.entry(entry.id))
                    }
                }
            }
            .listStyle(.inset)
            .contextMenu(forSelectionType: ActivityLine.self) { lines in
                if let repo = lines.first.flatMap(activity.repo(of:)) {
                    // A deleted model is in no library to be shown in.
                    if library.models.contains(where: { $0.repo == repo }) || !library.hasLoaded {
                        Button("Show in Library") { show(repo) }
                    }
                    Button("Show in Discover") {
                        navigation.pane = .discover
                        discover.open(repo)
                    }
                    NameItems(repo: repo, sources: daemon.sources)
                }
            } primaryAction: { lines in
                if let repo = lines.first.flatMap(activity.repo(of:)) {
                    show(repo)
                }
            }
            .accessibilityIdentifier("activity-list")
        }
    }

    private func show(_ repo: String) {
        library.select(repo: repo)
        navigation.pane = .library
    }
}

/// One thing that happened: what, to which model, and when.
struct ActivityRow: View {
    let entry: ActivityEntry

    @Environment(DaemonStore.self) private var daemon

    var body: some View {
        HStack(spacing: 10) {
            Image(systemName: entry.ok ? entry.symbol : "exclamationmark.circle.fill")
                .font(.title3)
                .foregroundStyle(entry.ok ? Color.secondary : Color.orange)
                .frame(width: 24)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 3) {
                Text(entry.subject)
                    .fontWeight(.medium)
                    .lineLimit(1)
                    .truncationMode(.middle)
                Text(entry.ok ? entry.text : "\(entry.failureTitle(daemon.sources)). \(entry.text)")
                    .font(.caption)
                    .foregroundStyle(entry.ok ? .secondary : Color.orange)
                    .lineLimit(3)
            }
            Spacer(minLength: 12)
            Text(TimeFormat.relative(TimeFormat.date(epoch: entry.at)))
                .font(.caption)
                .foregroundStyle(.secondary)
                .help(TimeFormat.full(TimeFormat.date(epoch: entry.at)))
        }
        .padding(.vertical, 3)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(entry.subject): \(entry.ok ? entry.text : "\(entry.failureTitle(daemon.sources)). \(entry.text)")")
        .accessibilityIdentifier("activity-\(entry.id)")
    }
}

/// The archive or restore the daemon is doing: how far it is, how fast it
/// goes and how long it has left.
private struct RunningMoveRow: View {
    let move: ModelMove

    var body: some View {
        HStack(spacing: 10) {
            Image(systemName: move.isArchive ? "archivebox" : "arrow.uturn.backward.circle")
                .font(.title3)
                .foregroundStyle(.secondary)
                .frame(width: 24)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 4) {
                Text(move.repo)
                    .fontWeight(.medium)
                    .lineLimit(1)
                    .truncationMode(.middle)
                if let fraction = move.fraction {
                    ProgressView(value: fraction)
                        .controlSize(.small)
                } else {
                    ProgressView()
                        .progressViewStyle(.linear)
                        .controlSize(.small)
                }
                Text([move.statusText, move.pace()].compactMap(\.self).joined(separator: " · "))
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .monospacedDigit()
                    .lineLimit(2)
            }
        }
        .padding(.vertical, 3)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(move.repo): \(move.statusText)")
        .accessibilityIdentifier("moving")
    }
}

/// An activation the daemon is working on, or one that waits for the owner.
private struct RunningActivationRow: View {
    let job: Job

    @Environment(DaemonStore.self) private var daemon

    var body: some View {
        HStack(spacing: 10) {
            Group {
                if job.state == .needsAttention {
                    Image(systemName: job.state.symbol)
                        .foregroundStyle(job.state.tint)
                } else {
                    ProgressView()
                        .controlSize(.small)
                }
            }
            .font(.title3)
            .frame(width: 24)
            VStack(alignment: .leading, spacing: 3) {
                Text(job.repo)
                    .fontWeight(.medium)
                    .lineLimit(1)
                    .truncationMode(.middle)
                Text(job.state == .needsAttention ? job.statusText(daemon.sources) : "Activating in \(job.appList(daemon.sources))…")
                    .font(.caption)
                    .foregroundStyle(job.state == .needsAttention ? Color.orange : .secondary)
                    .lineLimit(3)
            }
            Spacer(minLength: 12)
            if job.state == .needsAttention {
                JobActionButtons(job: job)
            }
        }
        .padding(.vertical, 3)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("activating-\(job.id)")
    }
}
