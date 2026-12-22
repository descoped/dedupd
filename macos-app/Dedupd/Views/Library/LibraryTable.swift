import DedupdClient
import SwiftUI

/// The Library's table: a row for each model, which opens to show its
/// editions, or a row for each repository.
struct LibraryTable: View {
    let rows: [LibraryRow]
    /// Open the details, where an action shows its result.
    let showDetails: () -> Void

    @Environment(LibraryStore.self) private var library
    @Environment(DaemonStore.self) private var daemon
    @Environment(AppSettings.self) private var settings
    @Environment(Navigation.self) private var navigation
    @Environment(FavoritesStore.self) private var favorites
    @Environment(DiscoverStore.self) private var discover
    /// How wide the table is, which decides the columns it has room for.
    @State private var width = CGFloat.infinity

    var body: some View {
        @Bindable var library = library
        let hidden = LibraryColumn.hidden(width: width, unneeded: daemon.sources.needColumn ? [] : [.source])
        Table(of: LibraryRow.self, selection: $library.selection, sortOrder: $library.sortOrder) {
            // The name takes whatever width is left. The other columns have
            // one width each, as wide as what they show, and step aside in a
            // narrow window, so the table does not scroll sideways.
            TableColumn("Model", value: \.repo) { row in
                name(row, marked: hidden.contains(.source))
            }
            .width(min: LibraryColumn.modelMinimum, ideal: 360)
            TableColumn("Runs here") { row in
                RunsHereCell(fit: row.lead.fit, formats: row.lead.meta.formats)
            }
            .width(TableWidth.runs)
            if !hidden.contains(.source) {
                TableColumn("Source") { row in
                    SourceCell(repos: row.models.map(\.repo), sources: daemon.sources)
                }
                .width(TableWidth.source)
            }
            if !hidden.contains(.format) {
                TableColumn("Format") { row in
                    format(row)
                        .frame(maxWidth: .infinity, alignment: .center)
                }
                .width(TableWidth.format)
                .alignment(.center)
            }
            if !hidden.contains(.size) {
                TableColumn("Size", value: \.bytes) { row in
                    Text(ByteFormat.string(row.bytes))
                        .monospacedDigit()
                        .frame(maxWidth: .infinity, alignment: .trailing)
                }
                .width(TableWidth.size)
                .alignment(.trailing)
            }
            if !hidden.contains(.apps) {
                TableColumn("Apps") { row in
                    AppBadges(
                        apps: row.apps, none: row.isArchived ? "Archived" : "Store only", sources: daemon.sources
                    )
                }
                .width(TableWidth.apps)
            }
            TableColumn("State") { row in
                // The symbol alone; the words are in its tooltip and in the
                // inspector, so the column stays narrow beside it.
                HealthLabel(health: row.health, source: daemon.sources.title(of: row.healthRepo), showsText: false)
                    .frame(maxWidth: .infinity, alignment: .center)
            }
            .width(TableWidth.state)
            .alignment(.center)
            if !hidden.contains(.added) {
                TableColumn("Added", value: \.fetched) { row in
                    Text(row.fetchedAt.map { TimeFormat.relative(TimeFormat.date(epoch: $0)) } ?? "—")
                        .foregroundStyle(.secondary)
                }
                .width(TableWidth.time)
            }
        } rows: {
            ForEach(rows) { row in
                if row.isFamily {
                    DisclosureTableRow(row, isExpanded: expansion(of: row)) {
                        ForEach(row.editions)
                    }
                } else {
                    TableRow(row)
                }
            }
        }
        .onGeometryChange(for: CGFloat.self, of: \.size.width) { width = $0 }
        .contextMenu(forSelectionType: LibraryRow.ID.self) { ids in
            menu(ids)
        }
        .takesKeyboardOnClick(selection: library.selection)
        .alternatingRowBackgrounds(.disabled)
        .accessibilityIdentifier("library-table")
    }

    /// `marked`: the source stands beside the name, as there is no column.
    private func name(_ row: LibraryRow, marked: Bool) -> some View {
        let verdict = row.lead.fit.verdict(formats: row.lead.meta.formats)
        return ModelNameCell(
            name: row.name,
            organisation: row.organisation,
            detail: row.lead.meta.license ?? "",
            comfortable: settings.density == .comfortable,
            fit: row.lead.fit,
            editions: row.models.count,
            source: marked ? daemon.sources.mark(of: row.models.map(\.repo)) : nil
        )
        .background(RowShade(color: settings.rowColors.shade(verdict.tone)))
        .accessibilityIdentifier(row.isFamily ? row.id : "model-\(row.repo)")
    }

    @ViewBuilder
    private func format(_ row: LibraryRow) -> some View {
        if row.formats.count > 1 {
            Text(verbatim: "\(row.formats.count) formats")
                .font(.caption)
                .foregroundStyle(.secondary)
                .help(row.formats.map(FormatBadge.title(for:)).joined(separator: ", "))
        } else {
            PrimaryFormat(meta: row.lead.meta)
        }
    }

    private func expansion(of row: LibraryRow) -> Binding<Bool> {
        Binding { library.isExpanded(row) } set: { library.expand(row, $0) }
    }

    @ViewBuilder
    private func menu(_ ids: Set<LibraryRow.ID>) -> some View {
        if let model = library.models.first(where: { ids.contains($0.id) }) {
            LibraryModelMenu(
                model: model, library: library, daemon: daemon, favorites: favorites, discover: discover,
                navigation: navigation, showDetails: showDetails
            )
        } else if let row = rows.first(where: { ids.contains($0.id) }) {
            // Every action is on one edition, so the model itself only opens.
            Button(library.isExpanded(row) ? "Hide Editions" : "Show Editions") {
                library.expand(row, !library.isExpanded(row))
            }
        }
    }
}
