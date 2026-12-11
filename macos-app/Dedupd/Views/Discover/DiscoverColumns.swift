import DedupdClient
import SwiftUI

/// A column of Discover's table that steps aside when the table is too narrow
/// for all of them, in the order they go. A model's details show the same.
enum DiscoverColumn: CaseIterable {
    case likes
    case parameters
    case downloads

    /// The narrowest the column is drawn.
    var minimum: CGFloat {
        switch self {
        case .likes: 40
        case .parameters: 50
        case .downloads: 80
        }
    }

    /// The narrowest the other columns are drawn.
    static let favoriteWidth: CGFloat = 18
    static let modelMinimum: CGFloat = 170
    static let installedMinimum: CGFloat = 80
    /// Room for "11 months ago".
    static let updatedMinimum: CGFloat = 92

    /// What the table puts around each column.
    private static let space: CGFloat = 17

    private static let alwaysShown = [
        favoriteWidth, modelMinimum, TableWidth.runs, installedMinimum, TableWidth.format, updatedMinimum
    ].reduce(0) { $0 + $1 + space }

    /// The columns left out of a table of this width. The one the list is
    /// ordered by goes last.
    static func hidden(width: CGFloat, sort: SearchSort) -> Set<DiscoverColumn> {
        var order = allCases
        if sort == .likes {
            order.removeAll { $0 == .likes }
            order.append(.likes)
        }
        var needed = alwaysShown + order.reduce(0) { $0 + $1.minimum + space }
        var hidden: Set<DiscoverColumn> = []
        for column in order where needed > width {
            hidden.insert(column)
            needed -= column.minimum + space
        }
        return hidden
    }
}
