import DedupdClient
import SwiftUI

/// Everything about the model selected in the library.
struct LibraryInspector: View {
    @Environment(LibraryStore.self) private var library
    @Environment(DaemonStore.self) private var daemon
    @State private var tab = InspectorTab.overview

    var body: some View {
        if let model = library.selected {
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    ModelHeader(repo: model.repo, meta: model.meta)
                    HealthLabel(health: model.health, source: daemon.sources.title(of: model.repo))
                        .font(.callout)
                    Picker("Section", selection: $tab) {
                        ForEach(InspectorTab.allCases) { tab in
                            Text(tab.rawValue).tag(tab)
                        }
                    }
                    .pickerStyle(.segmented)
                    .labelsHidden()
                    .accessibilityIdentifier("inspector-tabs")
                    tabContent(model)
                }
                .padding(16)
            }
            .accessibilityIdentifier("library-inspector")
        } else if let family = library.selectedFamily {
            FamilyInspector(row: family)
        } else {
            ContentUnavailableView(
                "No model selected",
                systemImage: "sidebar.trailing",
                description: Text("Select a model to see its files, the apps that have it and its details.")
            )
        }
    }

    @ViewBuilder
    private func tabContent(_ model: LibraryModel) -> some View {
        switch tab {
        case .overview:
            LibraryOverview(model: model, detail: library.detail.value)
        case .files:
            if let detail = library.detail.value {
                LibraryFiles(detail: detail)
            } else {
                loading
            }
        case .readme:
            if let readme = library.detail.value?.readme {
                MarkdownText(readme)
            } else if library.detail.value != nil {
                Text("No README was kept with this model.")
                    .foregroundStyle(.secondary)
            } else {
                loading
            }
        case .json:
            if let json = library.detail.value?.infoJson {
                RawJSONView(json: json)
            } else if library.detail.value != nil {
                Text("The source's description of this model was not kept. It is kept the next time the model is checked.")
                    .foregroundStyle(.secondary)
            } else {
                loading
            }
        }
    }

    @ViewBuilder private var loading: some View {
        if let failure = library.detail.failure {
            FailureLabel(message: failure)
        } else {
            ProgressView()
                .frame(maxWidth: .infinity)
        }
    }
}

/// Where the model is, which apps have it, and what Hugging Face says
/// about it.
private struct LibraryOverview: View {
    let model: LibraryModel
    let detail: ModelDetail?

    @Environment(LibraryStore.self) private var library
    @Environment(DaemonStore.self) private var daemon
    @Environment(DiscoverStore.self) private var discover
    @Environment(Navigation.self) private var navigation

    var body: some View {
        InspectorSection(title: "On this Mac") {
            Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: 12, verticalSpacing: 5) {
                FactRow("Size", ByteFormat.string(model.bytes))
                FactRow("Stored", model.storedText)
                if let commit = model.shortCommit { FactRow("Revision", commit, monospaced: true) }
                if model.revisions > 1 { FactRow("Revisions kept", "\(model.revisions)") }
                if let fetched = model.fetchedAt { FactRow("Added", TimeFormat.full(TimeFormat.date(epoch: fetched))) }
                if let archived = model.archivedAt { FactRow("Archived", TimeFormat.full(TimeFormat.date(epoch: archived))) }
                if let held = detail?.archives, !held.isEmpty {
                    FactRow("Copies in", ListFormatter.localizedString(byJoining: held))
                }
                if let checked = model.checkedAt { FactRow("Last checked", TimeFormat.relative(TimeFormat.date(epoch: checked))) }
                if !model.ollamaTags.isEmpty { FactRow("Ollama tags", model.ollamaTags.joined(separator: ", ")) }
            }
            if let move = library.move {
                MoveStatus(move: move)
            }
            // A model from Ollama's own library has no site to ask.
            if daemon.sources.source(of: model.repo) != nil {
                upstream
            }
        }
        InspectorSection(title: "Apps") {
            ForEach(daemon.sources.apps(for: model.repo)) { app in
                AppRow(
                    app: app, presence: model.apps.first { $0.app == app }, variants: detail?.variants ?? [],
                    loaded: detail != nil
                )
            }
        }
        if let variants = detail?.variants {
            if !variants.isEmpty {
                InspectorSection(title: "Variants") {
                    ForEach(variants) { variant in
                        LocalVariantRow(variant: variant, archived: model.isArchived)
                    }
                    MachineNote()
                }
            }
        } else {
            // Until the daemon has answered: the section's shape, greyed out,
            // so nothing below it moves when the answer comes.
            InspectorSection(title: "Variants") {
                VStack(alignment: .leading, spacing: 1) {
                    Text("Variant name")
                        .font(.callout.weight(.medium))
                    Text("Files and size · stored")
                        .font(.caption)
                }
                .redacted(reason: .placeholder)
                .accessibilityHidden(true)
            }
        }
        InspectorSection(title: "About") {
            MetaFacts(meta: model.meta, memory: model.fit.memoryAbout)
            if !model.meta.plainTags.isEmpty {
                TagCloud(tags: model.meta.plainTags)
            }
        }
        Divider()
        HStack {
            Button("Show in Discover") {
                navigation.pane = .discover
                discover.open(model.repo)
            }
            .help("Show this model in Discover, with all its variants and files")
            Spacer()
            if model.isArchived, library.storeChoices.count > 1 {
                // With stores on several disks, the owner says which one.
                Menu("Restore") {
                    ForEach(library.storeChoices) { store in
                        Button(StoreWords.restoreChoice(store)) {
                            Task { await library.restore(into: store.name) }
                        }
                    }
                }
                .fixedSize()
                .disabled(library.isMoving || !ArchiveWords.canMove(daemon.status))
                .help(ArchiveWords.restoreHelp(daemon.status))
                .accessibilityIdentifier("restore-model")
            } else if model.isArchived {
                Button("Restore") {
                    Task { await library.restore() }
                }
                .disabled(library.isMoving || !ArchiveWords.canMove(daemon.status))
                .help(ArchiveWords.restoreHelp(daemon.status))
                .accessibilityIdentifier("restore-model")
            } else {
                Button("Archive…") {
                    Task { await library.planArchive() }
                }
                .disabled(library.isMoving || !ArchiveWords.canMove(daemon.status))
                .help(ArchiveWords.archiveHelp(daemon.status))
                .accessibilityIdentifier("archive-model")
            }
            Button("Delete…", role: .destructive) {
                Task { await library.planDelete(model.repo) }
            }
            .disabled(library.isMoving)
            .help("Remove the model for good: from every app, from this Mac and from the archives")
            .accessibilityIdentifier("delete-model")
        }
    }

    @ViewBuilder private var upstream: some View {
        HStack(spacing: 8) {
            Button("Check \(daemon.sources.title(of: model.repo))") {
                Task { await library.checkUpstream() }
            }
            .disabled(library.isChecking)
            .help("Ask \(daemon.sources.title(of: model.repo)) whether the model changed or was removed")
            if library.isChecking {
                ProgressView()
                    .controlSize(.small)
            }
        }
        if let check = library.upstream {
            Label(
                check.words(from: daemon.sources.title(of: model.repo)),
                systemImage: check.changed ? "arrow.down.circle" : "checkmark.circle"
            )
                .font(.callout)
                .foregroundStyle(.secondary)
                .accessibilityIdentifier("upstream-check")
        }
    }
}

/// One app and whether it has the model, with the way to change that.
private struct AppRow: View {
    let app: ModelApp
    let presence: AppPresence?
    let variants: [Variant]
    /// The daemon has answered what each app can do with the model.
    let loaded: Bool

    @Environment(LibraryStore.self) private var library
    @Environment(DaemonStore.self) private var daemon
    /// A variant whose activation copies files between stores first, until
    /// the owner agrees.
    @State private var copying: Variant?

    /// A download or activation of this model for this app is under way.
    private var isActivating: Bool {
        library.selected.map { daemon.jobs.isActivating($0.repo, in: app) } ?? false
    }

    /// The model is being archived or restored; the daemon takes no other
    /// change to it until that has finished.
    private var isMoving: Bool { library.move?.running == true }

    /// The variants this app can use and does not have yet, whose weights
    /// are stored.
    private var placeable: [Variant] { variants.activatable(in: app) }

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: app.symbol)
                .frame(width: 20)
                .foregroundStyle(presence == nil ? .tertiary : .primary)
            VStack(alignment: .leading, spacing: 1) {
                Text(daemon.sources.title(app))
                Text(detail)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    // What an app without the model can do with it is known
                    // once the daemon has answered; until then, its shape.
                    .redacted(reason: presence == nil && !loaded ? .placeholder : [])
            }
            Spacer()
            if presence == nil, isActivating {
                HStack(spacing: 6) {
                    ProgressView()
                        .controlSize(.small)
                    Text("Activating…")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                }
                .accessibilityElement(children: .ignore)
                .accessibilityLabel("Activating in \(daemon.sources.inSentence(app))")
                .accessibilityIdentifier("activating-\(app.name)")
            } else if presence != nil {
                Button("Deactivate…") {
                    Task { await library.planRemoval(from: app) }
                }
                .controlSize(.small)
                .disabled(isMoving)
                .help("Take the model out of \(daemon.sources.inSentence(app)). The stored copy stays.")
                .accessibilityIdentifier("remove-\(app.name)")
            } else if placeable.count == 1, let variant = placeable.first {
                Button("Activate") {
                    activate(variant)
                }
                .controlSize(.small)
                .disabled(isMoving)
                .help(isMoving ? "Wait until the move of this model has finished" : variant.placeHelp(for: app, daemon.sources))
                .accessibilityIdentifier("place-\(app.name)")
            } else if !placeable.isEmpty {
                Menu("Activate") {
                    ForEach(placeable) { variant in
                        Button(variant.name) {
                            activate(variant)
                        }
                    }
                }
                .controlSize(.small)
                .fixedSize()
                .disabled(isMoving)
            }
        }
        // As tall with a button as without one, so the row does not grow
        // when Activate appears.
        .frame(minHeight: 28)
        .accessibilityElement(children: .contain)
        .confirmationDialog(
            Text(verbatim: "Copy to the store on the disk of \(daemon.sources.inSentence(app))?"),
            isPresented: Binding(get: { copying != nil }, set: { if !$0 { copying = nil } }),
            presenting: copying
        ) { variant in
            Button("Copy and Activate") {
                Task { await library.place(variant, into: app) }
            }
            .accessibilityIdentifier("confirm-copy-\(app.name)")
        } message: { variant in
            Text(verbatim: variant.copyQuestion(for: app, daemon.sources))
        }
    }

    /// Activate at once, or first ask when the files must be copied into
    /// the store on the app's disk.
    private func activate(_ variant: Variant) {
        if variant.copyBytes(for: app) > 0 {
            copying = variant
        } else {
            Task { await library.place(variant, into: app) }
        }
    }

    private var detail: String { presence?.summary ?? variants.note(for: app) }
}

/// One way the model can be used: a quantization, or the whole repository.
private struct LocalVariantRow: View {
    let variant: Variant
    /// The model is on the archive disk only; Restore brings it back.
    let archived: Bool

    @Environment(LibraryStore.self) private var library

    @Environment(DaemonStore.self) private var daemon

    var body: some View {
        HStack(spacing: 8) {
            VariantLabel(variant: variant, detail: variant.libraryDetail(archived: archived))
                .layoutPriority(1)
            Spacer()
            AppBadges(apps: variant.placedIn, none: "", sources: daemon.sources)
            if !variant.canActivate, !archived {
                Button("Download") {
                    Task { await library.download(variant) }
                }
                .controlSize(.small)
                .help("Fetch the files of this variant that are not on this Mac")
            }
        }
        .shaded(by: variant.fit)
        .contextMenu {
            Button("Copy \(variant.spec)") {
                Pasteboard.copy(variant.spec)
            }
        }
    }
}
