import DedupdClient
import SwiftUI

/// The models on this Mac: one row each, with where it is and whether it
/// still matches Hugging Face.
struct LibraryView: View {
    @Environment(LibraryStore.self) private var library
    @Environment(DaemonStore.self) private var daemon
    @Environment(AppSettings.self) private var settings
    @Environment(Navigation.self) private var navigation
    @Environment(FavoritesStore.self) private var favorites
    @Environment(DiscoverStore.self) private var discover
    @State private var showsInspector = true
    /// How wide the table is, which decides the columns it has room for.
    @State private var tableWidth = CGFloat.infinity

    var body: some View {
        @Bindable var library = library
        content
            .navigationTitle(Pane.library.title)
            .navigationSubtitle(library.hasLoaded ? library.countText : Pane.library.subtitle)
            .searchable(text: $library.filterText, placement: .toolbar, prompt: "Filter by name")
            .toolbar {
                ToolbarItemGroup {
                    filters
                }
                ToolbarSpacer(.fixed)
                ToolbarItemGroup {
                    DensityToggle()
                    Button("Scan", systemImage: "arrow.triangle.2.circlepath") {
                        Task { await daemon.scan() }
                    }
                    .disabled(!daemon.isRunning || daemon.isScanning)
                    .help("Scan the app folders now: add new models to the library and replace duplicate files with clones")
                    InspectorToggle(isShown: $showsInspector)
                }
            }
            .inspector(isPresented: $showsInspector) {
                LibraryInspector()
                    .inspectorColumnWidth(min: 300, ideal: 350, max: 560)
            }
            .sheet(isPresented: showsRemoval) {
                if let plan = library.removal {
                    RemovalSheet(plan: plan)
                }
            }
            .sheet(isPresented: showsArchive) {
                if let plan = library.archiving {
                    ArchiveSheet(plan: plan)
                }
            }
            .confirmationDialog(
                Text(verbatim: "Copy to the store on the disk of \(library.copying?.app.title ?? "the app")?"),
                isPresented: Binding(get: { library.copying != nil }, set: { if !$0 { library.copying = nil } }),
                presenting: library.copying
            ) { pending in
                Button("Copy and Activate") {
                    Task { await library.place(pending.variant, into: pending.app) }
                }
            } message: { pending in
                Text(verbatim: pending.variant.copyQuestion(for: pending.app))
            }
            .task(id: daemon.revision) {
                await library.reload()
            }
            .task(id: library.selection) {
                // Quietly: a model looked at before keeps its last answer on
                // screen until the new one is there.
                await library.loadDetail(quietly: true)
            }
    }

    private var showsRemoval: Binding<Bool> {
        Binding {
            library.removal != nil
        } set: { shown in
            if !shown {
                library.removal = nil
            }
        }
    }

    private var showsArchive: Binding<Bool> {
        Binding {
            library.archiving != nil
        } set: { shown in
            if !shown {
                library.archiving = nil
            }
        }
    }

    @ViewBuilder private var content: some View {
        if !daemon.isRunning, library.models.isEmpty {
            DaemonAwayView()
        } else if let failure = library.failure, library.models.isEmpty {
            ContentUnavailableView(
                "The library could not be read", systemImage: "exclamationmark.triangle", description: Text(failure)
            )
        } else if library.hasLoaded, library.models.isEmpty {
            ContentUnavailableView {
                Label("No models yet", systemImage: "books.vertical")
            } description: {
                Text(
                    "Models that Ollama, Bionic or a Hugging Face tool already have appear here after a scan. "
                        + "Download new ones in Discover."
                )
            } actions: {
                Button("Search Hugging Face") {
                    navigation.pane = .discover
                }
                Button("Scan the App Folders") {
                    Task { await daemon.scan() }
                }
            }
        } else if let failure = library.failure, daemon.isRunning {
            // The list is the last one read; the daemon answers, and the
            // reading after it failed.
            VStack(spacing: 0) {
                FailureLabel(message: "The list is not current: \(failure)")
                    .padding(.horizontal, 12)
                    .padding(.vertical, 6)
                    .accessibilityIdentifier("library-stale")
                Divider()
                bar
                table
            }
        } else {
            VStack(spacing: 0) {
                bar
                table
            }
        }
    }

    @ViewBuilder private var bar: some View {
        MachineBar(running: library.visible.filter(\.fit.runs).count, total: library.visible.count)
        Divider()
    }

    private var shown: [LibraryModel] {
        settings.onlyRunnable ? library.visible.filter(\.fit.runs) : library.visible
    }

    @ViewBuilder private var filters: some View {
        @Bindable var library = library
        FilterMenu(
            title: "Format",
            selection: $library.filterFormat,
            options: [FilterOption(value: "", title: "All formats")]
                + library.formats.map { FilterOption(value: $0, title: FormatBadge.title(for: $0)) }
        )
        .help("Show only models of one format")
        .accessibilityIdentifier("library-format")
        FilterMenu(
            title: "App",
            selection: $library.filterApp,
            options: [FilterOption(value: "", title: "All apps")]
                + ModelApp.allCases.map { FilterOption(value: $0.name, title: $0.title) }
        )
        .help("Show only the models one app has")
    }

    private var table: some View {
        @Bindable var library = library
        let comfortable = settings.density == .comfortable
        let hidden = LibraryColumn.hidden(width: tableWidth)
        return Table(shown, selection: $library.selection, sortOrder: $library.sortOrder) {
            // The name takes whatever width is left. The other columns have
            // one width each, as wide as what they show, and step aside in a
            // narrow window, so the table does not scroll sideways.
            TableColumn("Model", value: \.repo) { model in
                ModelNameCell(
                    name: model.name,
                    organisation: model.organisation,
                    detail: model.meta.license ?? "",
                    comfortable: comfortable,
                    fit: model.fit
                )
                .background(RowShade(color: settings.rowColors.shade(model.fit.verdict(formats: model.meta.formats).tone)))
                .accessibilityIdentifier("model-\(model.repo)")
            }
            .width(min: LibraryColumn.modelMinimum, ideal: 360)
            TableColumn("Runs here") { model in
                RunsHereCell(fit: model.fit, formats: model.meta.formats)
            }
            .width(TableWidth.runs)
            if !hidden.contains(.format) {
                TableColumn("Format") { model in
                    PrimaryFormat(meta: model.meta)
                        .frame(maxWidth: .infinity, alignment: .center)
                }
                .width(TableWidth.format)
                .alignment(.center)
            }
            if !hidden.contains(.size) {
                TableColumn("Size", value: \.bytes) { model in
                    Text(ByteFormat.string(model.bytes))
                        .monospacedDigit()
                        .frame(maxWidth: .infinity, alignment: .trailing)
                }
                .width(TableWidth.size)
                .alignment(.trailing)
            }
            if !hidden.contains(.apps) {
                TableColumn("Apps") { model in
                    AppBadges(apps: model.appNames, none: model.isArchived ? "Archived" : "Store only")
                }
                .width(TableWidth.apps)
            }
            TableColumn("State") { model in
                // The symbol alone; the words are in its tooltip and in the
                // inspector, so the column stays narrow beside it.
                HealthLabel(health: model.health, showsText: false)
                    .frame(maxWidth: .infinity, alignment: .center)
            }
            .width(TableWidth.state)
            .alignment(.center)
            if !hidden.contains(.added) {
                TableColumn("Added", value: \.fetched) { model in
                    Text(model.fetchedAt.map { TimeFormat.relative(TimeFormat.date(epoch: $0)) } ?? "—")
                        .foregroundStyle(.secondary)
                }
                .width(TableWidth.time)
            }
        }
        .onGeometryChange(for: CGFloat.self, of: \.size.width) { tableWidth = $0 }
        .contextMenu(forSelectionType: LibraryModel.ID.self) { ids in
            if let model = library.models.first(where: { ids.contains($0.id) }) {
                LibraryModelMenu(
                    model: model, library: library, daemon: daemon, favorites: favorites, discover: discover,
                    navigation: navigation
                ) { showsInspector = true }
            }
        }
        .alternatingRowBackgrounds(.disabled)
        .accessibilityIdentifier("library-table")
    }
}
