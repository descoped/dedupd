import DedupdClient
import Foundation
import Observation

/// A line of the Activity list: an activation under way, the archive or
/// restore under way, or an entry of the history.
enum ActivityLine: Hashable, Sendable {
    case job(Int64)
    case move
    case entry(Int64)
}

/// What happened to the models in the apps: the Activity screen's list, and
/// the failures the owner has not seen yet, for the sidebar's badge.
@MainActor
@Observable
final class ActivityStore {
    private(set) var entries: [ActivityEntry] = []

    @ObservationIgnored private let daemon: DaemonStore

    init(daemon: DaemonStore) {
        self.daemon = daemon
        daemon.whenAddressChanges { [weak self] in self?.entries = [] }
    }

    /// Failures that came after the owner last looked.
    var unseenFailures: Int {
        let seen = daemon.settings.activitySeen
        return entries.filter { !$0.ok && $0.id > seen }.count
    }

    /// Activations the daemon is working on, or that wait for the owner.
    var running: [Job] {
        daemon.activationJobs.filter { !$0.state.isFinished }
    }

    /// The archive or restore the daemon is doing. Once it has finished,
    /// its result is an entry of the history.
    var move: ModelMove? {
        daemon.moving.flatMap { $0.running ? $0 : nil }
    }

    /// Everything under way: activations and the move.
    var runningCount: Int { running.count + (move == nil ? 0 : 1) }

    /// The model a line is about.
    func repo(of line: ActivityLine) -> String? {
        switch line {
        case let .job(id): running.first { $0.id == id }?.repo
        case .move: move?.repo
        case let .entry(id): entries.first { $0.id == id && !$0.repo.isEmpty }?.repo
        }
    }

    /// Read the list again. Quiet on failure: the list is history, and the
    /// daemon being away is shown elsewhere.
    func reload() async {
        let address = daemon.address
        guard daemon.isRunning, let answer = try? await daemon.client.activity(at: address),
              address == daemon.address
        else {
            return
        }
        entries = answer
        // The mark is the newest entry seen. A newest entry below it means
        // the history started over (another home, or the file was removed),
        // and nothing in the new one has been seen.
        if let newest = answer.first?.id, newest < daemon.settings.activitySeen {
            daemon.settings.activitySeen = 0
        }
    }

    /// The owner is looking at the list: what is in it now is seen.
    func markSeen() {
        guard let newest = entries.first?.id, newest > daemon.settings.activitySeen else {
            return
        }
        daemon.settings.activitySeen = newest
    }
}
