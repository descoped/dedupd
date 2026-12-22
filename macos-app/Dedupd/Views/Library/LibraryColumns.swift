import SwiftUI

/// A column of the Library's table that steps aside when the table is too
/// narrow for all of them, in the order they go. A model's details show the
/// same.
enum LibraryColumn: CaseIterable {
    case added
    case source
    case format
    case size
    case apps

    static let modelMinimum: CGFloat = 140

    private var width: CGFloat {
        switch self {
        case .added: TableWidth.time
        case .source: TableWidth.source
        case .format: TableWidth.format
        case .size: TableWidth.size
        case .apps: TableWidth.apps
        }
    }

    /// What the table puts around each column.
    private static let space: CGFloat = 17

    private static let alwaysShown = [modelMinimum, TableWidth.runs, TableWidth.state].reduce(0) { $0 + $1 + space }

    /// The columns left out of a table of this width, besides those it does
    /// not need at all.
    static func hidden(width: CGFloat, unneeded: Set<LibraryColumn> = []) -> Set<LibraryColumn> {
        let columns = allCases.filter { !unneeded.contains($0) }
        var needed = alwaysShown + columns.reduce(0) { $0 + $1.width + space }
        var hidden = unneeded
        for column in columns where needed > width {
            hidden.insert(column)
            needed -= column.width + space
        }
        return hidden
    }
}
