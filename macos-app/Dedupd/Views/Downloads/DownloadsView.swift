import DedupdClient
import SwiftUI

/// The download queue: what is being fetched, what waits, what finished,
/// and how hard Hugging Face is being asked.
struct DownloadsView: View {
    @Environment(DaemonStore.self) private var daemon
    @Environment(LibraryStore.self) private var library
    @Environment(DiscoverStore.self) private var discover
    @Environment(Navigation.self) private var navigation
    @Environment(OverrideStore.self) private var override
    @State private var selection: Job.ID?
    @State private var showsInspector = true

    /// The speed limits the toolbar offers, in bytes a second; 0 is none.
    private static let limits: [UInt64] = [0, 1_000_000, 5_000_000, 10_000_000, 25_000_000, 50_000_000]

    var body: some View {
        content
            .paneContent()
            .navigationTitle(Pane.downloads.title)
            .navigationSubtitle(daemon.downloadSummary ?? Pane.downloads.subtitle)
            .toolbar {
                ToolbarItemGroup {
                    Menu("Speed Limit", systemImage: "speedometer") {
                        ForEach(Self.limits, id: \.self) { limit in
                            Toggle(limit == 0 ? "No limit" : ByteFormat.speed(limit), isOn: limitBinding(limit))
                        }
                    }
                    .disabled(!daemon.isRunning)
                    .help("Maximum download speed. Takes effect immediately.")
                    Button("Clear Finished", systemImage: "checklist.checked") {
                        Task { await daemon.clearFinished() }
                    }
                    .disabled(!daemon.downloadJobs.contains { $0.state.isFinished })
                    .help("Remove finished and cancelled downloads from the list")
                    .accessibilityIdentifier("clear-finished")
                    InspectorToggle(isShown: $showsInspector)
                }
            }
            .paneInspector(isPresented: $showsInspector) {
                DownloadInspector(job: daemon.downloadJobs.first { $0.id == selection })
            }
    }

    private func limitBinding(_ limit: UInt64) -> Binding<Bool> {
        Binding {
            (daemon.downloads?.governor.speedLimit ?? 0) == limit
        } set: { chosen in
            if chosen {
                Task { await daemon.setSpeedLimit(limit) }
            }
        }
    }

    @ViewBuilder private var content: some View {
        if !daemon.isRunning {
            DaemonAwayView()
        } else {
            VStack(spacing: 0) {
                if let downloads = daemon.downloads {
                    GovernorStrip(downloads: downloads)
                    Divider()
                }
                if daemon.downloadJobs.isEmpty {
                    // At the top, under the strip, not in the middle of
                    // what is left of the window.
                    VStack(spacing: 10) {
                        Image(systemName: "arrow.down.circle")
                            .font(.system(size: 40))
                            .foregroundStyle(.secondary)
                            .accessibilityHidden(true)
                        Text("Nothing is being downloaded")
                            .font(.title2.weight(.semibold))
                        Text(
                            "Downloads start from Discover. They continue when the app is closed, "
                                + "and pick up where they stopped after a restart."
                        )
                        .foregroundStyle(.secondary)
                        .multilineTextAlignment(.center)
                        .frame(maxWidth: 420)
                        Button("Search for Models") {
                            navigation.pane = .discover
                        }
                        .padding(.top, 6)
                    }
                    .padding(.top, 48)
                    .padding(.horizontal, 20)
                    .frame(maxWidth: .infinity)
                    Spacer(minLength: 0)
                } else {
                    List(daemon.downloadJobs, selection: $selection) { job in
                        DownloadRow(job: job)
                            .tag(job.id)
                    }
                    .listStyle(.inset)
                    .contextMenu(forSelectionType: Job.ID.self) { ids in
                        if let job = daemon.downloadJobs.first(where: { ids.contains($0.id) }) {
                            DownloadMenu(
                                job: job, library: library, discover: discover, daemon: daemon, navigation: navigation,
                                override: override
                            )
                        }
                    }
                    .accessibilityIdentifier("downloads-list")
                }
            }
        }
    }
}

/// One download: what it is, how far it is, and what can be done to it.
struct DownloadRow: View {
    let job: Job

    @Environment(DaemonStore.self) private var daemon

    var body: some View {
        HStack(spacing: 10) {
            Image(systemName: job.symbol)
                .font(.title3)
                .foregroundStyle(job.tint)
                .frame(width: 24)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 4) {
                Text(job.model)
                    .fontWeight(.medium)
                    .lineLimit(1)
                    .truncationMode(.middle)
                if job.state.isActive || job.state == .paused, job.state != .queued || job.bytesDone > 0, let fraction = job.fraction {
                    ProgressView(value: fraction)
                        .controlSize(.small)
                        .tint(job.state == .paused ? .secondary : .accentColor)
                }
                Text(job.line(daemon.sources))
                    .font(.caption)
                    .foregroundStyle(job.state == .needsAttention ? .orange : .secondary)
                    .lineLimit(2)
            }
            Spacer(minLength: 12)
            actions
        }
        .padding(.vertical, 4)
        .accessibilityElement(children: .contain)
        .accessibilityLabel("\(job.model): \(job.line(daemon.sources))")
        .accessibilityIdentifier("download-\(job.id)")
    }

    /// What the daemon says can be done to the job now.
    private var actions: some View {
        JobActionButtons(job: job)
    }
}

/// How hard the daemon is asking Hugging Face right now, and what the
/// server allows.
struct GovernorStrip: View {
    let downloads: Downloads
    @State private var explains = false

    var body: some View {
        HStack(alignment: .top, spacing: 24) {
            // In a narrow window the figures the server gives step aside.
            ViewThatFits(in: .horizontal) {
                figures(spacing: 24, budgets: true)
                figures(spacing: 14, budgets: true)
                figures(spacing: 24, budgets: false)
                figures(spacing: 14, budgets: false, shortPause: true)
            }
            Spacer(minLength: 0)
            Button("How downloads are paced", systemImage: "questionmark.circle") {
                explains.toggle()
            }
            .labelStyle(.iconOnly)
            .buttonStyle(.borderless)
            .popover(isPresented: $explains, arrowEdge: .bottom) {
                Text("""
                The daemon starts with a few connections and adds one for as long as the site answers normally. \
                When the server says it is being asked too much, the daemon halves its connections and waits for as \
                long as the server asks. The server also publishes how many requests it still allows; the daemon \
                slows down before that runs out.
                """)
                .font(.callout)
                .padding(14)
                .frame(width: 340)
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 10)
        .background(.bar)
        .accessibilityIdentifier("governor")
    }

    private func figures(spacing: CGFloat, budgets: Bool, shortPause: Bool = false) -> some View {
        let governor = downloads.governor
        return HStack(alignment: .top, spacing: spacing) {
            figure(
                "Connections",
                "\(governor.connections) of \(governor.window)",
                "at most \(governor.maxConnections)",
                fraction: governor.window == 0 ? 0 : Double(governor.connections) / Double(governor.window)
            )
            figure(
                "Speed",
                ByteFormat.speed(downloads.speed),
                governor.speedLimit == 0 ? "no limit" : "limit \(ByteFormat.speed(governor.speedLimit))",
                fraction: governor.speedLimit == 0 ? nil : Double(downloads.speed) / Double(governor.speedLimit)
            )
            ForEach(budgets ? governor.budgets : [], id: \.name) { budget in
                figure(
                    budget.title,
                    "\(budget.remaining) of \(budget.quota) left",
                    "more in \(ByteFormat.duration(seconds: budget.resetsIn))",
                    fraction: budget.fraction
                )
            }
            if governor.holdSeconds > 0 {
                let pause = ByteFormat.duration(seconds: governor.holdSeconds)
                Label(shortPause ? "Paused: \(pause)" : "The server asked for a pause: \(pause)", systemImage: "hourglass")
                    .font(.callout)
                    .foregroundStyle(.orange)
            }
        }
        .lineLimit(1)
    }

    private func figure(_ title: String, _ value: String, _ note: String, fraction: Double?) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(title)
                .font(.caption2)
                .foregroundStyle(.secondary)
            Text(value)
                .font(.callout.weight(.semibold))
                .monospacedDigit()
            if let fraction {
                ProgressView(value: min(1, max(0, fraction)))
                    .controlSize(.mini)
                    .frame(width: 90)
            }
            Text(note)
                .font(.caption2)
                .foregroundStyle(.tertiary)
        }
        // One width whatever the figures are, so what fits in the strip does
        // not change while a download runs.
        .frame(minWidth: 100, alignment: .leading)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(title): \(value), \(note)")
    }
}
