import DedupdClient
import Foundation

/// The screens of the main window, as the sidebar lists them.
enum Pane: String, CaseIterable, Identifiable, Sendable {
    case library
    case discover
    case favorites
    case downloads
    case activity
    case storage
    case daemon

    var id: String { rawValue }

    var title: String {
        switch self {
        case .library: "Library"
        case .discover: "Discover"
        case .favorites: "Favorites"
        case .downloads: "Downloads"
        case .activity: "Activity"
        case .storage: "Storage"
        case .daemon: "Daemon"
        }
    }

    var symbol: String {
        switch self {
        case .library: "books.vertical"
        case .discover: "magnifyingglass"
        case .favorites: "star"
        case .downloads: "arrow.down.circle"
        case .activity: "clock.arrow.circlepath"
        case .storage: "internaldrive"
        case .daemon: "gearshape.2"
        }
    }

    /// What the screen is for, shown under its title.
    var subtitle: String {
        switch self {
        case .library: "The models on this Mac and the apps that have them"
        case .discover: "Search \(ModelSource.each("or", \.title)), and look before downloading"
        case .favorites: "The models you starred, and the ones you like on Hugging Face"
        case .downloads: "Running, queued and finished downloads, with speed and request limits"
        case .activity: "Activations, deactivations, archives and restores"
        case .storage: "Disk use, stores, archives and clean-up"
        case .daemon: "The background service: status, settings and log"
        }
    }
}

/// How much room a table row takes.
enum RowDensity: String, CaseIterable, Identifiable, Sendable {
    /// One line per row.
    case compact
    /// Two lines per row: the name, and what else there is to say under it.
    case comfortable

    var id: String { rawValue }

    var title: String {
        switch self {
        case .compact: "Compact rows"
        case .comfortable: "Larger rows"
        }
    }

    var symbol: String {
        switch self {
        case .compact: "list.bullet"
        case .comfortable: "list.bullet.rectangle"
        }
    }
}
