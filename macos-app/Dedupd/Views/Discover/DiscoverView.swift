import DedupdClient
import SwiftUI

/// Search a source through the daemon, and look at a model before
/// downloading it.
struct DiscoverView: View {
    @Environment(DiscoverStore.self) private var discover
    @Environment(DaemonStore.self) private var daemon
    @Environment(AppSettings.self) private var settings
    @Environment(FavoritesStore.self) private var favorites
    @Environment(LibraryStore.self) private var library
    @Environment(Navigation.self) private var navigation
    @State private var showsInspector = true
    /// How wide the table is, which decides the columns it has room for.
    @State private var tableWidth = CGFloat.infinity

    /// What makes the inspector read its model again: another selection, or
    /// a change on this Mac.
    private struct DetailKey: Equatable {
        var selection: String?
        var revision: Int
    }

    /// What makes the rows' "Downloading" and "In Bionic" worth reading
    /// again: a change on this Mac, or another set of downloads under way.
    private struct LocalKey: Equatable {
        var revision: Int
        var downloading: [String]
    }

    var body: some View {
        @Bindable var discover = discover
        content
            .paneContent()
            .navigationTitle(Pane.discover.title)
            .navigationSubtitle(subtitle)
            .searchable(text: $discover.text, placement: .toolbar, prompt: "Search, or paste a model's name or address")
            .onSubmit(of: .search) {
                Task { await discover.search() }
            }
            .toolbar {
                ToolbarItemGroup {
                    filters
                }
                ToolbarSpacer(.fixed)
                ToolbarItemGroup {
                    GroupToggle()
                    DensityToggle()
                    InspectorToggle(isShown: $showsInspector)
                }
            }
            .paneInspector(isPresented: $showsInspector) {
                DiscoverInspector()
            }
            .task(id: daemon.isRunning) {
                if daemon.isRunning, !discover.hasSearched {
                    await discover.search()
                }
            }
            .task(id: DetailKey(selection: discover.selection, revision: daemon.revision)) {
                await discover.loadDetail(quietly: true)
            }
            .task(id: LocalKey(revision: daemon.revision, downloading: daemon.activeJobs.map(\.repo))) {
                await discover.refreshLocal()
            }
            .onChange(of: [discover.sourceID, discover.format, discover.task, "\(discover.sort)"]) {
                Task { await discover.search() }
            }
            .onChange(of: discover.text) { _, text in
                // Clearing the field goes back to the list without a Return.
                if text.isEmpty, discover.hasSearched {
                    Task { await discover.search() }
                }
            }
    }

    private var subtitle: String {
        if discover.isSearching {
            return "Searching…"
        }
        if discover.hasSearched, !discover.hits.isEmpty {
            let count = HitGroup.groups(of: discover.hits, grouped: settings.groupEditions).count
            return "\(count) model\(count == 1 ? "" : "s")\(discover.next == nil ? "" : ", more to load")"
        }
        return Pane.discover.subtitle
    }

    @ViewBuilder private var filters: some View {
        @Bindable var discover = discover
        // Nothing to choose with a daemon that has one source.
        if daemon.sources.all.count > 1 {
            FilterMenu(
                title: "Source",
                selection: Binding { discover.source?.id ?? "" } set: { discover.choose(source: $0) },
                options: daemon.sources.all.map { FilterOption(value: $0.id, title: $0.title) }
            )
            .help("Where to search for models")
            .accessibilityIdentifier("discover-source")
        }
        FilterMenu(
            title: "Format",
            selection: $discover.format,
            options: DiscoverStore.formats.map {
                FilterOption(value: $0, title: $0.isEmpty ? "Any format" : FormatBadge.title(for: $0))
            }
        )
        .help("Show only models that come in this format")
        .accessibilityIdentifier("discover-format")
        FilterMenu(
            title: "Task",
            selection: $discover.task,
            options: DiscoverStore.tasks.map { FilterOption(value: $0, title: $0.isEmpty ? "Any task" : $0) }
        )
        .help("Show only models made for this task")
        FilterMenu(
            title: "Order",
            selection: $discover.sort,
            options: (discover.source?.sorts ?? [.trending]).map { FilterOption(value: $0, title: $0.title(at: discover.source)) }
        )
        .help("The order \(discover.sourceTitle) lists the models in")
    }

    @ViewBuilder private var content: some View {
        if !daemon.isRunning {
            DaemonAwayView()
        } else if let failure = discover.failure {
            ContentUnavailableView {
                Label("\(discover.sourceTitle) could not be searched", systemImage: "wifi.exclamationmark")
            } description: {
                Text(failure)
            } actions: {
                Button("Try Again") {
                    Task { await discover.search() }
                }
            }
        } else if let notice = discover.notice {
            ContentUnavailableView(
                "Not a model dedupd can open",
                systemImage: "questionmark.circle",
                description: Text(verbatim: notice)
            )
            .accessibilityIdentifier("discover-notice")
        } else if discover.hits.isEmpty, discover.selection != nil {
            ContentUnavailableView(
                "One model, by name",
                systemImage: "arrow.right.circle",
                description: Text(verbatim: "The inspector shows \(discover.selection ?? ""). Clear the search field to list models again.")
            )
        } else if discover.hits.isEmpty, discover.hasSearched, !discover.isSearching {
            ContentUnavailableView.search(text: discover.text)
        } else if discover.hits.isEmpty {
            ProgressView("Asking \(discover.sourceTitle)…")
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            VStack(spacing: 0) {
                let all = HitGroup.groups(of: discover.hits, grouped: settings.groupEditions)
                MachineBar(running: all.filter(\.lead.fit.runs).count, total: all.count)
                Divider()
                table
            }
        }
    }

    /// The results listed, by model: all of them, or those that run on this
    /// Mac.
    private var shown: [HitGroup] {
        HitGroup.groups(
            of: settings.onlyRunnable ? discover.hits.filter(\.fit.runs) : discover.hits, grouped: settings.groupEditions
        )
    }

    private var table: some View {
        @Bindable var discover = discover
        let comfortable = settings.density == .comfortable
        let hidden = DiscoverColumn.hidden(width: tableWidth, sort: discover.sort)
        let groups = shown
        let editions = Dictionary(groups.map { ($0.id, $0.count) }) { first, _ in first }
        return Table(of: SearchHit.self, selection: $discover.selection) {
            TableColumn("") { hit in
                FavoriteMark(isFavorite: favorites.isFavorite(hit.id))
                    .frame(maxWidth: .infinity, alignment: .center)
            }
            .width(DiscoverColumn.favoriteWidth)
            TableColumn("Model") { hit in
                ModelNameCell(
                    name: hit.name,
                    organisation: hit.organisation,
                    detail: [hit.meta.pipelineTag, hit.meta.license].compactMap { $0 }.joined(separator: " · "),
                    comfortable: comfortable,
                    fit: hit.fit,
                    editions: editions[hit.id] ?? 1
                )
                .background(RowShade(color: settings.rowColors.shade(hit.fit.verdict(formats: hit.meta.formats).tone)))
                .accessibilityIdentifier("hit-\(hit.id)")
            }
            .width(min: DiscoverColumn.modelMinimum, ideal: 320)
            TableColumn("Runs here") { hit in
                RunsHereCell(fit: hit.fit, formats: hit.meta.formats)
                    .accessibilityIdentifier("runs-\(hit.id)")
            }
            .width(TableWidth.runs)
            TableColumn("Installed") { hit in
                HStack(spacing: 4) {
                    if hit.downloading {
                        Label("Downloading", systemImage: "arrow.down.circle")
                            .foregroundStyle(Color.accentColor)
                    } else if !hit.apps.isEmpty {
                        AppBadges(apps: hit.apps, sources: daemon.sources)
                    } else if hit.archived {
                        Tag(text: "Store")
                    }
                }
                .help(hit.localState(daemon.sources) ?? "Not on this Mac")
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(hit.localState(daemon.sources) ?? "Not on this Mac")
            }
            .width(min: DiscoverColumn.installedMinimum, ideal: 110, max: 220)
            TableColumn("Format") { hit in
                PrimaryFormat(meta: hit.meta)
                    .frame(maxWidth: .infinity, alignment: .center)
            }
            .width(TableWidth.format)
            .alignment(.center)
            if !hidden.contains(.parameters) {
                TableColumn("Params") { hit in
                    Text(hit.meta.parameters.map(ByteFormat.parameters) ?? "—")
                        .monospacedDigit()
                        .frame(maxWidth: .infinity, alignment: .trailing)
                }
                .width(min: DiscoverColumn.parameters.minimum, ideal: 64, max: 100)
                .alignment(.trailing)
            }
            if !hidden.contains(.downloads) {
                TableColumn("Downloads") { hit in
                    Text(hit.meta.downloads.map(ByteFormat.count) ?? "—")
                        .monospacedDigit()
                        .frame(maxWidth: .infinity, alignment: .trailing)
                }
                .width(min: DiscoverColumn.downloads.minimum, ideal: 88, max: 110)
                .alignment(.trailing)
            }
            if !hidden.contains(.likes) {
                TableColumn("Likes") { hit in
                    Text(hit.meta.likes.map(ByteFormat.count) ?? "—")
                        .monospacedDigit()
                        .frame(maxWidth: .infinity, alignment: .trailing)
                }
                .width(min: DiscoverColumn.likes.minimum, ideal: 50, max: 80)
                .alignment(.trailing)
            }
            TableColumn("Updated") { hit in
                Text(hit.meta.modified.map { TimeFormat.relative($0) } ?? "—")
                    .foregroundStyle(.secondary)
            }
            .width(min: DiscoverColumn.updatedMinimum, ideal: 100, max: 140)
        } rows: {
            ForEach(groups) { group in
                if group.others.isEmpty {
                    TableRow(group.lead)
                } else {
                    DisclosureTableRow(group.lead) {
                        ForEach(group.others)
                    }
                }
            }
        }
        .onGeometryChange(for: CGFloat.self, of: \.size.width) { tableWidth = $0 }
        .contextMenu(forSelectionType: SearchHit.ID.self) { ids in
            if let repo = ids.first {
                HubModelMenu(
                    repo: repo, isKept: discover.hits.first { $0.id == repo }?.archived == true, library: library,
                    discover: discover, daemon: daemon, favorites: favorites, settings: settings, navigation: navigation
                ) { showsInspector = true }
            }
        }
        .safeAreaInset(edge: .bottom, spacing: 0) {
            if discover.next != nil {
                HStack {
                    Spacer()
                    Button(discover.isLoadingMore ? "Loading…" : "Load More") {
                        Task { await discover.loadMore() }
                    }
                    .disabled(discover.isLoadingMore)
                    .accessibilityIdentifier("load-more")
                    Spacer()
                }
                .padding(8)
                .background(.bar)
            }
        }
        .takesKeyboardOnClick(selection: discover.selection)
        .alternatingRowBackgrounds(.disabled)
        .accessibilityIdentifier("discover-table")
    }
}
