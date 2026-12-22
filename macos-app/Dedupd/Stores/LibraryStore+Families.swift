import DedupdClient
import Foundation

/// The library by model: one row for each, with its editions under it.
extension LibraryStore {
    /// The rows the list shows after filtering, in the chosen order.
    func rows(grouped: Bool, onlyRunnable: Bool) -> [LibraryRow] {
        let shown = onlyRunnable ? visible.filter(\.fit.runs) : visible
        return LibraryRow.rows(of: shown, grouped: grouped).sorted(using: sortOrder)
    }

    /// "5 models · 290.12 GB", or how many of them the filter leaves.
    func countText(grouped: Bool) -> String {
        let shown = visible
        let (count, all) = grouped
            ? (Set(shown.map(\.familyKey)).count, Set(models.map(\.familyKey)).count)
            : (shown.count, models.count)
        let counted = shown.count == models.count ? "\(all) model\(all == 1 ? "" : "s")" : "\(count) of \(all) models"
        return "\(counted) · \(ByteFormat.string(shown.map(\.bytes).reduce(0, +)))"
    }

    /// The model selected as a whole, when its row is the selected one.
    /// With every edition of it, also those a filter leaves out of the list:
    /// whether one edition would do is judged by all of them.
    var selectedFamily: LibraryRow? {
        guard let selection else {
            return nil
        }
        return LibraryRow(editions: models.filter { LibraryRow.familyID($0) == selection })
    }

    /// A selected model of which one edition is left is that edition; one
    /// that is gone is not selected.
    func settleSelection() {
        if let family = selectedFamily {
            if !family.isFamily {
                selection = family.lead.id
            }
        } else if selected == nil, selection != nil {
            selection = nil
        }
    }

    func isExpanded(_ row: LibraryRow) -> Bool { expanded.contains(row.id) }

    func expand(_ row: LibraryRow, _ open: Bool) {
        if open {
            expanded.insert(row.id)
        } else {
            expanded.remove(row.id)
        }
    }

    /// Open or close the selected model's row. False when there is nothing
    /// to open or close.
    func openSelected(_ open: Bool) -> Bool {
        guard let row = selectedFamily, isExpanded(row) != open else {
            return false
        }
        expand(row, open)
        return true
    }

    /// The list turned to one row for each repository, or back: a row that
    /// is no longer there is not the selected one.
    func leaveFamily() {
        if selectedFamily != nil {
            selection = nil
        }
    }
}
