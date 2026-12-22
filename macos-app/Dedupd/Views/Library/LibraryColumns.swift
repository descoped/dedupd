import SwiftUI

/// A column of the Library's table that steps aside when the table is too
/// narrow for all of them, in the order they go. A model's details show the
/// same.
enum LibraryColumn: CaseIterable {
    case added
    case format
    case size
    case apps

    static let modelMinimum: CGFloat = 140

    private var width: CGFloat {
        switch self {
        case .added: TableWidth.time
        case .format: TableWidth.format
        case .size: TableWidth.size
        case .apps: TableWidth.apps
        }
    }

    /// What the table puts around each column.
    private static let space: CGFloat = 17

    private static let alwaysShown = [modelMinimum, TableWidth.runs, TableWidth.state].reduce(0) { $0 + $1 + space }

    /// The columns left out of a table of this width.
    static func hidden(width: CGFloat) -> Set<LibraryColumn> {
        var needed = alwaysShown + allCases.reduce(0) { $0 + $1.width + space }
        var hidden: Set<LibraryColumn> = []
        for column in allCases where needed > width {
            hidden.insert(column)
            needed -= column.width + space
        }
        return hidden
    }
}
