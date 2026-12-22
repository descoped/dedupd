import DedupdClient
import Foundation
import Synchronization

/// What the connection that follows the daemon reports.
enum DaemonSignal: Sendable, Equatable {
    /// The daemon answers.
    case connected
    /// The daemon is away. The connection keeps trying by itself.
    case disconnected
    /// The daemon's state as of now: its downloads, and a number that changes
    /// when the library does.
    case event(DaemonEvent)
    /// The daemon answers in a form this app cannot read: it is another
    /// build. The reason says what did not fit.
    case unreadable(String)
    /// The daemon answers, and does not take this app: the token in its
    /// home folder was not read or is not the one it made.
    case refused
}

/// The daemon's control API as the app uses it. The live implementation calls
/// the Rust client; tests and UI tests use their own.
protocol DaemonClient: Sendable {
    /// What the daemon holds and what it is doing.
    func status(at address: String) async throws -> DaemonStatus
    /// Follow the daemon. The stream ends only when the caller stops reading.
    func events(at address: String) -> AsyncStream<DaemonSignal>
    /// Have the daemon look at the app folders now.
    func scan(at address: String) async throws -> ScanResult

    /// Every app, its installed version and the formats it takes.
    func apps(at address: String) async throws -> AppList
    func models(at address: String) async throws -> [LibraryModel]
    func model(_ repo: String, at address: String) async throws -> ModelDetail
    /// Every edition in the library of the model this repository is one of.
    func family(of repo: String, at address: String) async throws -> FamilyDetail
    func locations(at address: String) async throws -> Locations

    func search(_ query: SearchQuery, at address: String) async throws -> SearchPage
    func hubModel(_ repo: String, at address: String) async throws -> HubModel

    /// One download with its files and its history.
    func download(_ id: Int64, at address: String) async throws -> JobDetail
    /// Put a download in the queue. Returns at once.
    func enqueue(_ request: PullRequest, at address: String) async throws -> Enqueued
    func downloadAction(_ action: JobAction, id: Int64, at address: String) async throws
    /// Take the finished downloads off the list; returns how many.
    func clearDownloads(at address: String) async throws -> UInt64
    /// What happened to the models in the apps, newest first.
    func activity(at address: String) async throws -> [ActivityEntry]

    /// The favorite models, and how the likes on Hugging Face are brought in.
    func favorites(at address: String) async throws -> Favorites
    func setFavorite(_ repo: String, _ favorite: Bool, at address: String) async throws -> Favorites
    /// Read the likes on Hugging Face now.
    func syncFavorites(at address: String) async throws -> Favorites

    func checkUpstream(_ repo: String, at address: String) async throws -> UpstreamCheck
    func deletePlan(_ repo: String, at address: String) async throws -> DeletePlan
    func delete(_ repo: String, at address: String) async throws
    /// What removing `repo` from `app` would delete; with `apply`, remove it.
    /// `paths` limits the removal to the files the owner saw and agreed to.
    func unplace(_ repo: String, app: ModelApp, paths: [String]?, apply: Bool, at address: String) async throws
        -> UnplacePlan
    /// What archiving a model to the archive named `to` would do (nil: the
    /// backup archive, or the only one): which apps it is taken out of and
    /// how much leaves the internal disk.
    func archivePlan(_ repo: String, to archive: String?, at address: String) async throws -> ArchivePlan
    /// Start archiving a model. Returns at once; the events tell how it goes.
    func archive(_ repo: String, to archive: String?, at address: String) async throws
    /// Start copying an archived model back into the store named `into`
    /// (nil: the store in dedupd's home). Returns at once.
    func restore(_ repo: String, into store: String?, at address: String) async throws

    func gcPlan(offload: Bool, at address: String) async throws -> GcPlan
    func gcApply(orphans: [String], offload: [String], at address: String) async throws -> GcPlan
    func startStoreCheck(at address: String) async throws
    func storeCheck(at address: String) async throws -> StoreCheck

    func settings(at address: String) async throws -> DaemonSettings
    func updateSettings(_ changes: [SettingChange], at address: String) async throws -> DaemonSettings
    /// Set the whole list of archives and which one is the backup (by its
    /// folder). It takes effect at once.
    func setArchives(_ archives: [ArchiveEntry], backup: String?, at address: String) async throws -> DaemonSettings
    /// Set the stores besides the one in dedupd's home. It takes effect at
    /// once; the daemon refuses a folder that cannot hold a store.
    func setStores(_ stores: [ArchiveEntry], at address: String) async throws -> DaemonSettings
    func logTail(lines: UInt32, at address: String) async throws -> LogTail
    func restart(at address: String) async throws
    /// The virus scanner: found on this Mac or not, set up or not, and what
    /// is being done to it. Looks for ClamAV again.
    func scannerEngines(at address: String) async throws -> ScannerEngines
    /// Start fetching signatures (the first time sets the scanner up); it
    /// runs in the daemon.
    func scannerUpdate(engine: String, at address: String) async throws

    /// The key the daemon holds to check the owner's agreement to a model the
    /// safety check forbids.
    func overrideKey(at address: String) async throws -> OverrideKey
    /// Enroll the owner's key, or replace the enrolled one (`signature` is the
    /// old key's).
    func enrollOverrideKey(_ key: EnrollKey, at address: String) async throws -> OverrideKey
    /// What the owner would sign to let a stopped download go on.
    func consentRequest(_ id: Int64, at address: String) async throws -> ConsentRequest
    /// The owner's signature of that request.
    func consentGive(_ id: Int64, _ given: ConsentGiven, at address: String) async throws
}

extension DaemonClient {
    /// Archive to the backup archive, or the only one.
    func archive(_ repo: String, at address: String) async throws {
        try await archive(repo, to: nil, at: address)
    }

    func archivePlan(_ repo: String, at address: String) async throws -> ArchivePlan {
        try await archivePlan(repo, to: nil, at: address)
    }

    /// Restore into the store in dedupd's home.
    func restore(_ repo: String, at address: String) async throws {
        try await restore(repo, into: nil, at: address)
    }
}

/// Calls the daemon through the Rust client linked into the app.
struct LiveDaemonClient: DaemonClient {
    /// The folder the daemon runs on. Its token file in there is what the
    /// daemon asks every call for; the Rust client reads it for each call.
    let home: String

    /// The folder of the daemon the app installs, when no other is named.
    static var standardHome: String {
        NSHomeDirectory() + "/.dedupd"
    }

    init(home: String = LiveDaemonClient.standardHome) {
        self.home = home
    }

    private func daemon(_ address: String) -> Daemon {
        Daemon(address: address, home: home)
    }

    func status(at address: String) async throws -> DaemonStatus {
        try await Self.blocking { try DedupdClient.status(daemon: daemon(address)) }
    }

    /// One thread in the Rust client sleeps in a read and wakes for each
    /// line; nothing is polled. When the app is slower than the daemon, an
    /// event replaces the one still waiting, because each carries the whole
    /// state; a connection made or lost is never dropped (`SignalMailbox`).
    func events(at address: String) -> AsyncStream<DaemonSignal> {
        let following = Following(daemon: daemon(address))
        return AsyncStream(unfolding: { await following.mailbox.next() })
    }

    func scan(at address: String) async throws -> ScanResult {
        try await Self.blocking { try DedupdClient.scan(daemon: daemon(address)) }
    }

    func apps(at address: String) async throws -> AppList {
        try await Self.blocking { try DedupdClient.apps(daemon: daemon(address)) }
    }

    func models(at address: String) async throws -> [LibraryModel] {
        try await Self.blocking { try DedupdClient.models(daemon: daemon(address)) }
    }

    func model(_ repo: String, at address: String) async throws -> ModelDetail {
        try await Self.blocking { try DedupdClient.model(daemon: daemon(address), repo: repo) }
    }

    func family(of repo: String, at address: String) async throws -> FamilyDetail {
        try await Self.blocking { try DedupdClient.family(daemon: daemon(address), repo: repo) }
    }

    func locations(at address: String) async throws -> Locations {
        try await Self.blocking { try DedupdClient.locations(daemon: daemon(address)) }
    }

    func search(_ query: SearchQuery, at address: String) async throws -> SearchPage {
        try await Self.blocking { try DedupdClient.search(daemon: daemon(address), query: query) }
    }

    func hubModel(_ repo: String, at address: String) async throws -> HubModel {
        try await Self.blocking { try DedupdClient.hubModel(daemon: daemon(address), repo: repo) }
    }

    func download(_ id: Int64, at address: String) async throws -> JobDetail {
        try await Self.blocking { try DedupdClient.download(daemon: daemon(address), id: id) }
    }

    func enqueue(_ request: PullRequest, at address: String) async throws -> Enqueued {
        try await Self.blocking {
            try DedupdClient.enqueue(
                daemon: daemon(address),
                model: request.model,
                apps: request.apps,
                include: request.include,
                offline: request.offline,
                kind: request.kind
            )
        }
    }

    func activity(at address: String) async throws -> [ActivityEntry] {
        try await Self.blocking { try DedupdClient.activity(daemon: daemon(address)) }
    }

    func favorites(at address: String) async throws -> Favorites {
        try await Self.blocking { try DedupdClient.favorites(daemon: daemon(address)) }
    }

    func setFavorite(_ repo: String, _ favorite: Bool, at address: String) async throws -> Favorites {
        try await Self.blocking { try DedupdClient.setFavorite(daemon: daemon(address), repo: repo, favorite: favorite) }
    }

    func syncFavorites(at address: String) async throws -> Favorites {
        try await Self.blocking { try DedupdClient.syncFavorites(daemon: daemon(address)) }
    }

    func downloadAction(_ action: JobAction, id: Int64, at address: String) async throws {
        try await Self.blocking { try DedupdClient.downloadAction(daemon: daemon(address), id: id, action: action) }
    }

    func clearDownloads(at address: String) async throws -> UInt64 {
        try await Self.blocking { try DedupdClient.clearDownloads(daemon: daemon(address)) }
    }

    func checkUpstream(_ repo: String, at address: String) async throws -> UpstreamCheck {
        try await Self.blocking { try DedupdClient.checkUpstream(daemon: daemon(address), repo: repo) }
    }

    func deletePlan(_ repo: String, at address: String) async throws -> DeletePlan {
        try await Self.blocking { try DedupdClient.deletePlan(daemon: daemon(address), repo: repo) }
    }

    func delete(_ repo: String, at address: String) async throws {
        try await Self.blocking { try DedupdClient.deleteModel(daemon: daemon(address), repo: repo) }
    }

    func unplace(_ repo: String, app: ModelApp, paths: [String]?, apply: Bool, at address: String) async throws
        -> UnplacePlan {
        try await Self.blocking {
            try DedupdClient.unplace(daemon: daemon(address), repo: repo, app: app, apply: apply, paths: paths)
        }
    }

    func archivePlan(_ repo: String, to archive: String?, at address: String) async throws -> ArchivePlan {
        try await Self.blocking { try DedupdClient.archivePlan(daemon: daemon(address), repo: repo, to: archive) }
    }

    func archive(_ repo: String, to archive: String?, at address: String) async throws {
        try await Self.blocking { try DedupdClient.archiveModel(daemon: daemon(address), repo: repo, to: archive) }
    }

    func restore(_ repo: String, into store: String?, at address: String) async throws {
        try await Self.blocking { try DedupdClient.restoreModel(daemon: daemon(address), repo: repo, into: store) }
    }

    func gcPlan(offload: Bool, at address: String) async throws -> GcPlan {
        try await Self.blocking { try DedupdClient.gcPlan(daemon: daemon(address), offload: offload) }
    }

    func gcApply(orphans: [String], offload: [String], at address: String) async throws -> GcPlan {
        try await Self.blocking { try DedupdClient.gcApply(daemon: daemon(address), orphans: orphans, offload: offload) }
    }

    func startStoreCheck(at address: String) async throws {
        try await Self.blocking { try DedupdClient.startStoreCheck(daemon: daemon(address)) }
    }

    func storeCheck(at address: String) async throws -> StoreCheck {
        try await Self.blocking { try DedupdClient.storeCheck(daemon: daemon(address)) }
    }

    func settings(at address: String) async throws -> DaemonSettings {
        try await Self.blocking { try DedupdClient.settings(daemon: daemon(address)) }
    }

    func updateSettings(_ changes: [SettingChange], at address: String) async throws -> DaemonSettings {
        try await Self.blocking { try DedupdClient.updateSettings(daemon: daemon(address), changes: changes) }
    }

    func setArchives(_ archives: [ArchiveEntry], backup: String?, at address: String) async throws -> DaemonSettings {
        try await Self.blocking { try DedupdClient.setArchives(daemon: daemon(address), archives: archives, backup: backup) }
    }

    func setStores(_ stores: [ArchiveEntry], at address: String) async throws -> DaemonSettings {
        try await Self.blocking { try DedupdClient.setStores(daemon: daemon(address), stores: stores) }
    }

    func logTail(lines: UInt32, at address: String) async throws -> LogTail {
        try await Self.blocking { try DedupdClient.logTail(daemon: daemon(address), lines: lines) }
    }

    func restart(at address: String) async throws {
        try await Self.blocking { try DedupdClient.restart(daemon: daemon(address)) }
    }

    func scannerEngines(at address: String) async throws -> ScannerEngines {
        try await Self.blocking { try DedupdClient.scannerEngines(daemon: daemon(address)) }
    }

    func scannerUpdate(engine: String, at address: String) async throws {
        try await Self.blocking { try DedupdClient.scannerUpdate(daemon: daemon(address), engine: engine) }
    }

    func overrideKey(at address: String) async throws -> OverrideKey {
        try await Self.blocking { try DedupdClient.overrideKey(daemon: daemon(address)) }
    }

    func enrollOverrideKey(_ key: EnrollKey, at address: String) async throws -> OverrideKey {
        try await Self.blocking { try DedupdClient.enrollOverrideKey(daemon: daemon(address), key: key) }
    }

    func consentRequest(_ id: Int64, at address: String) async throws -> ConsentRequest {
        try await Self.blocking { try DedupdClient.consentRequest(daemon: daemon(address), id: id) }
    }

    func consentGive(_ id: Int64, _ given: ConsentGiven, at address: String) async throws {
        try await Self.blocking { try DedupdClient.consentGive(daemon: daemon(address), id: id, given: given) }
    }

    /// The Rust calls block until the daemon answers. They run on a dispatch
    /// queue so they never hold one of the few threads Swift concurrency
    /// shares between all tasks.
    private static func blocking<T: Sendable>(_ work: @escaping @Sendable () throws -> T) async throws -> T {
        try await withCheckedThrowingContinuation { continuation in
            DispatchQueue.global(qos: .userInitiated).async {
                continuation.resume(with: Result { try work() })
            }
        }
    }
}

/// What the connection delivered and the app has not read yet.
///
/// The Rust client's thread puts; the app takes one at a time. An event
/// carries the daemon's whole state, so a newer one replaces one that still
/// waits. The other signals are edges (the daemon came, went, or cannot be
/// read): each is kept, in order, so the app never misses that the daemon
/// went away and came back. Two equal edges in a row are one.
final class SignalMailbox: Sendable {
    private struct Held {
        var waiting: [DaemonSignal] = []
        var reader: CheckedContinuation<DaemonSignal?, Never>?
        var closed = false
    }

    private let held = Mutex(Held())

    func put(_ signal: DaemonSignal) {
        let reader = held.withLock { held -> CheckedContinuation<DaemonSignal?, Never>? in
            guard !held.closed else {
                return nil
            }
            if let reader = held.reader {
                held.reader = nil
                return reader
            }
            switch (held.waiting.last, signal) {
            case (.event, .event):
                held.waiting[held.waiting.count - 1] = signal
            case let (last?, _) where last == signal:
                break
            default:
                held.waiting.append(signal)
            }
            return nil
        }
        reader?.resume(returning: signal)
    }

    /// The next signal; nil once the mailbox is closed. One reader at a
    /// time.
    func next() async -> DaemonSignal? {
        await withTaskCancellationHandler {
            await withCheckedContinuation { continuation in
                let ready = held.withLock { held -> DaemonSignal?? in
                    if !held.waiting.isEmpty {
                        return .some(held.waiting.removeFirst())
                    }
                    if held.closed {
                        return .some(nil)
                    }
                    held.reader = continuation
                    return nil
                }
                if let ready {
                    continuation.resume(returning: ready)
                }
            }
        } onCancel: {
            close()
        }
    }

    /// Nothing more is delivered; a reader that waits gets nil.
    func close() {
        let reader = held.withLock { held -> CheckedContinuation<DaemonSignal?, Never>? in
            held.closed = true
            held.waiting = []
            defer { held.reader = nil }
            return held.reader
        }
        reader?.resume(returning: nil)
    }
}

/// One subscription to the daemon's events, for as long as its stream is
/// read: it ends when the stream is let go or its reader is cancelled.
private final class Following: Sendable {
    let mailbox = SignalMailbox()
    private let subscription: EventSubscription

    init(daemon: Daemon) {
        subscription = DedupdClient.subscribe(daemon: daemon, listener: SignalListener(mailbox))
    }

    deinit {
        subscription.cancel()
        mailbox.close()
    }
}

/// Hands what the Rust client's thread delivers to the mailbox the app reads.
private final class SignalListener: EventListener {
    private let mailbox: SignalMailbox

    init(_ mailbox: SignalMailbox) {
        self.mailbox = mailbox
    }

    func onEvent(event: DaemonEvent) {
        mailbox.put(.event(event))
    }

    func onConnection(connected: Bool) {
        mailbox.put(connected ? .connected : .disconnected)
    }

    func onUnreadable(reason: String) {
        mailbox.put(.unreadable(reason))
    }

    func onRefused() {
        mailbox.put(.refused)
    }
}

extension ClientError {
    /// The message to show a person: the sentence the Rust client has for
    /// the error (the command line prints the same one), with a capital
    /// and a full stop. What the daemon said itself is shown as it came.
    var message: String {
        if case let .Failed(message) = self {
            return message
        }
        let sentence = errorMessage(error: self)
        let capital = sentence.prefix(1).uppercased() + sentence.dropFirst()
        return capital.hasSuffix(".") ? capital : capital + "."
    }
}

/// The message for any error a client call can throw.
func describe(_ error: any Error) -> String {
    if let error = error as? ClientError {
        return error.message
    }
    if let error = error as? AgentError {
        return error.message
    }
    return error.localizedDescription
}
