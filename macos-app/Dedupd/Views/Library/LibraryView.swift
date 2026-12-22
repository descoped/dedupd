import DedupdClient
import SwiftUI

/// The models on this Mac: one row each, with its editions under it, where
/// they are and whether they still match Hugging Face.
struct LibraryView: View {
    @Environment(LibraryStore.self) private var library
    @Environment(DaemonStore.self) private var daemon
    @Environment(AppSettings.self) private var settings
    @Environment(Navigation.self) private var navigation
    @State private var showsInspector = true

    /// The app the owner is asked about before files are copied between
    /// stores.
    private var copyingInto: String {
        library.copying.map { daemon.sources.inSentence($0.app) } ?? "the app"
    }

    var body: some View {
        @Bindable var library = library
        content
            .paneContent()
            .navigationTitle(Pane.library.title)
            .navigationSubtitle(library.hasLoaded ? library.countText(grouped: settings.groupEditions) : Pane.library.subtitle)
            .searchable(text: $library.filterText, placement: .toolbar, prompt: "Filter by name")
            .toolbar {
                ToolbarItemGroup {
                    filters
                }
                ToolbarSpacer(.fixed)
                ToolbarItemGroup {
                    GroupToggle()
                    DensityToggle()
                    Button("Scan", systemImage: "arrow.triangle.2.circlepath") {
                        Task { await daemon.scan() }
                    }
                    .disabled(!daemon.isRunning || daemon.isScanning)
                    .help("Scan the app folders now: add new models to the library and replace duplicate files with clones")
                    InspectorToggle(isShown: $showsInspector)
                }
            }
            .paneInspector(isPresented: $showsInspector) {
                LibraryInspector()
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
                Text(verbatim: "Copy to the store on the disk of \(copyingInto)?"),
                isPresented: Binding(get: { library.copying != nil }, set: { if !$0 { library.copying = nil } }),
                presenting: library.copying
            ) { pending in
                Button("Copy and Activate") {
                    Task { await library.place(pending.variant, into: pending.app) }
                }
            } message: { pending in
                Text(verbatim: pending.variant.copyQuestion(for: pending.app, daemon.sources))
            }
            .onChange(of: settings.groupEditions) {
                library.leaveFamily()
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
                Button("Search for Models") {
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
        let all = library.rows(grouped: settings.groupEditions, onlyRunnable: false)
        MachineBar(running: all.filter(\.lead.fit.runs).count, total: all.count)
        Divider()
    }

    private var rows: [LibraryRow] {
        library.rows(grouped: settings.groupEditions, onlyRunnable: settings.onlyRunnable)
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
                + daemon.sources.apps.map { FilterOption(value: $0.name, title: daemon.sources.title($0)) }
        )
        .help("Show only the models one app has")
    }

    private var table: some View {
        LibraryTable(rows: rows) { showsInspector = true }
    }
}
