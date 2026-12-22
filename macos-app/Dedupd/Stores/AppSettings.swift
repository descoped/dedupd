import DedupdClient
import Foundation
import Observation

/// What the user has chosen, kept in the app's preferences.
@MainActor
@Observable
final class AppSettings {
    private enum Key {
        static let address = "daemonAddress"
        static let density = "rowDensity"
        static let onlyRunnable = "onlyRunnable"
        static let groupEditions = "groupEditions"
        static let rowColors = "rowColors"
        static let rowStrength = "rowStrength"
        static let targets = "targets"
        static let notifications = "notifications"
        static let launched = "hasLaunchedBefore"
        static let activitySeen = "activitySeen"
        static let inspectorWidth = "inspectorWidth"
    }

    /// Where the daemon listens unless the user chose another address.
    let defaultAddress: String

    @ObservationIgnored private let defaults: UserDefaults

    /// What the user typed in Settings; empty means the default address.
    var customAddress: String {
        didSet {
            let trimmed = customAddress.trimmingCharacters(in: .whitespacesAndNewlines)
            if trimmed.isEmpty {
                defaults.removeObject(forKey: Key.address)
            } else {
                defaults.set(trimmed, forKey: Key.address)
            }
        }
    }

    /// How much room a row of the tables takes.
    var density: RowDensity {
        didSet { defaults.set(density.rawValue, forKey: Key.density) }
    }

    /// How wide the owner made the inspector, on every screen.
    var inspectorWidth: Double {
        didSet { defaults.set(inspectorWidth, forKey: Key.inspectorWidth) }
    }

    /// The lists of models show only what runs on this Mac.
    var onlyRunnable: Bool {
        didSet { defaults.set(onlyRunnable, forKey: Key.onlyRunnable) }
    }

    /// The lists show one row for each model, with its editions under it,
    /// and not one for each repository.
    var groupEditions: Bool {
        didSet { defaults.set(groupEditions, forKey: Key.groupEditions) }
    }

    /// The colours the rows are shaded with.
    var rowColors: RowColors {
        didSet {
            let chosen = ["runs": rowColors.runs, "tight": rowColors.tight, "cannot": rowColors.cannot]
            defaults.set(chosen.compactMapValues { $0 }, forKey: Key.rowColors)
            defaults.set(rowColors.strength, forKey: Key.rowStrength)
        }
    }

    /// The newest entry of the Activity list the owner has seen; a failure
    /// after it counts on the sidebar's badge.
    var activitySeen: Int64 {
        didSet { defaults.set(Int(activitySeen), forKey: Key.activitySeen) }
    }

    /// Tell the owner when a download is done or needs them.
    var notifications: Bool {
        didSet { defaults.set(notifications, forKey: Key.notifications) }
    }

    /// The apps a model goes into, as the owner chose them for each
    /// format: a GGUF file suits other apps than an MLX repository does.
    private(set) var targets: [ModelFormat: Set<ModelApp>] {
        didSet {
            let stored = Dictionary(uniqueKeysWithValues: targets.map { format, apps in
                (format.name, apps.map(\.name).sorted())
            })
            defaults.set(stored, forKey: Key.targets)
        }
    }

    /// The address every call to the daemon uses: `host:port`. A saved
    /// address that is not one (kept by a build that did not check) is not
    /// used; Settings says so.
    var address: String {
        let trimmed = customAddress.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty || !addressIsValid(address: trimmed) ? defaultAddress : trimmed
    }

    /// True the first time the app runs with these preferences.
    let isFirstLaunch: Bool

    /// `launchAddress` is an address given for this run (`-daemonAddress`):
    /// it stands in for the default and for a saved choice, and is not
    /// saved itself. One that is not an address of this Mac is kept as it
    /// is, so the run follows no daemon and says why: it never falls back
    /// to the saved or the default address, which may be the real daemon's
    /// when the run was meant for a scratch one.
    init(
        defaults: UserDefaults = .standard,
        defaultAddress: String = DedupdClient.defaultAddress(),
        launchAddress: String? = nil
    ) {
        self.defaults = defaults
        if let launchAddress {
            self.defaultAddress = launchAddress
            // Setting it here writes nothing: the saved choice stays for
            // the next run.
            customAddress = ""
        } else {
            self.defaultAddress = defaultAddress
            customAddress = defaults.string(forKey: Key.address) ?? ""
        }
        density = RowDensity(rawValue: defaults.string(forKey: Key.density) ?? "") ?? .compact
        inspectorWidth = defaults.object(forKey: Key.inspectorWidth) as? Double ?? PaneSize.inspectorStandard
        onlyRunnable = defaults.bool(forKey: Key.onlyRunnable)
        groupEditions = defaults.object(forKey: Key.groupEditions) as? Bool ?? true
        let colors = defaults.dictionary(forKey: Key.rowColors) as? [String: String] ?? [:]
        let strength = defaults.object(forKey: Key.rowStrength) as? Double ?? RowColors.standardStrength
        rowColors = RowColors(
            runs: colors["runs"], tight: colors["tight"], cannot: colors["cannot"],
            strength: min(max(strength, RowColors.strengths.lowerBound), RowColors.strengths.upperBound)
        )
        notifications = defaults.object(forKey: Key.notifications) as? Bool ?? true
        activitySeen = Int64(defaults.integer(forKey: Key.activitySeen))
        let stored = defaults.dictionary(forKey: Key.targets) as? [String: [String]] ?? [:]
        targets = Dictionary(uniqueKeysWithValues: stored.compactMap { kind, apps in
            ModelFormat(name: kind).map { ($0, Set(apps.compactMap(ModelApp.init(name:)))) }
        })
        isFirstLaunch = !defaults.bool(forKey: Key.launched)
        defaults.set(true, forKey: Key.launched)
    }

    /// Where a model of this format goes: what the owner chose last, or
    /// the daemon's apps that share the stored files at no cost.
    func apps(for format: ModelFormat, known: [AppInfo]) -> Set<ModelApp> {
        targets[format] ?? known.defaultApps(for: format)
    }

    /// The remembered apps a variant can actually be used by, in the order
    /// the daemon lists them.
    func apps(for format: ModelFormat, usable: [ModelApp], known: [AppInfo]) -> [ModelApp] {
        let chosen = apps(for: format, known: known)
        return usable.filter(chosen.contains)
    }

    func setApp(_ app: ModelApp, for format: ModelFormat, to enabled: Bool, known: [AppInfo]) {
        var apps = apps(for: format, known: known)
        if enabled {
            apps.insert(app)
        } else {
            apps.remove(app)
        }
        targets[format] = apps
    }
}
