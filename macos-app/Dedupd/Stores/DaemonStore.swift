import DedupdClient
import Foundation
import Observation

/// What the app knows about the daemon as a whole: whether it answers, what
/// it holds, and its download queue.
///
/// Nothing is polled. One connection follows the daemon and delivers its
/// state whenever something changes; the status is read again only when the
/// daemon says the library changed.
@MainActor
@Observable
final class DaemonStore {
    enum Connection: Equatable {
        /// Nothing has been heard yet.
        case connecting
        /// Nothing answers at the address.
        case notRunning
        /// A daemon answers, but it is another build of dedupd and the app
        /// cannot read what it says; `reason` says what did not fit.
        case otherBuild(reason: String)
        /// A daemon answers and does not take this app: the token in its
        /// home folder was not read, or is not its own.
        case refused
        case running
    }

    enum ScanActivity: Equatable {
        case idle
        case running
        case finished(ScanResult)
        case failed(message: String)
    }

    private(set) var connection: Connection = .connecting
    /// The daemon's last status; kept while it is away, so the window does
    /// not go blank during a restart.
    private(set) var status: DaemonStatus?
    /// Every app, its installed version and the formats dedupd can give
    /// it; read when the daemon comes, and kept while it is away.
    private(set) var apps: [AppInfo] = []
    /// The sources the daemon downloads from; read and kept as the apps are.
    private(set) var sources = ModelSources()
    /// This Mac, which models are judged against; nil until the daemon has
    /// said, and where it could not read it.
    private(set) var machine: Machine?
    /// The download queue and the rate governor, as of the last event.
    private(set) var downloads: Downloads?
    /// The daemon is hashing its store.
    private(set) var checking = false
    /// The archive or restore of one model that is running, or the last one.
    private(set) var moving: ModelMove?
    /// The install, update or removal of a scanning engine that runs, or the last one.
    private(set) var scannerWork: EngineWork?
    /// Changes whenever the library may have changed or the daemon came
    /// back. Screens load their data again when it does.
    private(set) var revision = 0
    private(set) var scanActivity: ScanActivity = .idle
    /// Something the owner asked for failed; shown until dismissed.
    var problem: String?

    /// Called with the queue before and after each event, for notifications.
    /// Before is nil when there was no list: the first event after the app
    /// started or the daemon came back.
    @ObservationIgnored var onJobsChanged: (([Job]?, [Job]) -> Void)?

    @ObservationIgnored let client: any DaemonClient
    @ObservationIgnored let settings: AppSettings
    /// Run each time a daemon is first heard from, after its status is read.
    @ObservationIgnored var whenConnected: (@MainActor () async -> Void)?
    @ObservationIgnored private var follower: Task<Void, Never>?
    @ObservationIgnored private var following = ""
    @ObservationIgnored private var library: UInt64?
    /// The daemon has answered which apps there are, since following began.
    @ObservationIgnored private var appsRead = false
    /// Counts the daemons followed. What was asked of an earlier one is
    /// dropped when it answers after `start` moved on.
    @ObservationIgnored private var generation = 0
    @ObservationIgnored private var leaving: [() -> Void] = []

    init(client: any DaemonClient, settings: AppSettings) {
        self.client = client
        self.settings = settings
    }

    var address: String { settings.address }

    /// Have `work` run when the app turns to a daemon at another address.
    /// The screen stores drop what they hold of the old one there, so no
    /// list of one daemon is shown, or acted on, as another's.
    func whenAddressChanges(_ work: @escaping () -> Void) {
        leaving.append(work)
    }

    // MARK: - Derived state

    var isRunning: Bool { connection == .running }

    /// Every job in the daemon's queue: downloads and activations.
    var jobs: [Job] { downloads?.jobs ?? [] }

    /// The jobs that fetch files; the Downloads screen lists these.
    var downloadJobs: [Job] { jobs.filter { !$0.isActivation } }

    /// The jobs that put a stored model into apps; the Activity screen
    /// shows the ones that are not finished.
    var activationJobs: [Job] { jobs.filter(\.isActivation) }

    /// The downloads the daemon is working on or will get to.
    var activeJobs: [Job] { downloadJobs.filter { $0.state.isActive } }

    /// The downloads that wait for the owner.
    var attentionJobs: [Job] { downloadJobs.filter { $0.state == .needsAttention } }

    /// Downloads and activations that wait for the owner.
    var waitingJobs: [Job] { jobs.filter { $0.state == .needsAttention } }

    /// Something waits for the owner; the menu bar shows a warning.
    var needsOwner: Bool { !waitingJobs.isEmpty }

    var isScanning: Bool { scanActivity == .running }

    /// How far the downloads in flight have come, from 0 to 1; nil when
    /// nothing is being downloaded or no size is known yet.
    var downloadFraction: Double? {
        let active = activeJobs
        let total = active.map(\.bytesTotal).reduce(0, +)
        guard !active.isEmpty, total > 0 else {
            return nil
        }
        return min(1, Double(active.map(\.bytesDone).reduce(0, +)) / Double(total))
    }

    /// The SF Symbol for the menu bar.
    var menuBarSymbol: String {
        switch connection {
        case .connecting:
            "square.stack.3d.up"
        case .notRunning:
            "square.stack.3d.up.slash"
        case .otherBuild, .refused:
            "exclamationmark.triangle"
        case .running:
            if needsOwner {
                "exclamationmark.triangle"
            } else if !activeJobs.isEmpty {
                "arrow.down.circle"
            } else {
                "square.stack.3d.up.fill"
            }
        }
    }

    /// A daemon answers that is another build of dedupd.
    var isOtherBuild: Bool {
        if case .otherBuild = connection {
            return true
        }
        return false
    }

    /// A daemon answers and does not take this app (`Connection.refused`).
    var isRefused: Bool {
        connection == .refused
    }

    /// What to do about a daemon that does not take this app, in a
    /// sentence: it makes a new token each time it starts.
    static let refusedWords =
        "It asks for a token in its home folder, and this app could not read it or it is not the daemon's own. "
        + "Stop the daemon and start it again on the Daemon screen: it then makes a new one. If the app was started for "
        + "a daemon on another home folder, name that folder with -daemonHome. Your models are untouched."

    /// One line on the daemon's state, for headers and for VoiceOver.
    var summary: String {
        switch connection {
        case .connecting:
            "Looking for the daemon…"
        case .notRunning:
            "The daemon is not running"
        case .otherBuild:
            "The daemon is another build of dedupd"
        case .refused:
            "The daemon refused this app"
        case .running:
            status.map { "Running, version \($0.version)" } ?? "Running"
        }
    }

    /// One line on the downloads, for the menu bar panel; nil when the
    /// queue is empty.
    var downloadSummary: String? {
        let active = activeJobs
        if active.isEmpty {
            let waiting = attentionJobs.count
            return waiting == 0 ? nil : "\(waiting) download\(waiting == 1 ? "" : "s") need\(waiting == 1 ? "s" : "") attention"
        }
        let speed = downloads?.speed ?? 0
        let count = "\(active.count) download\(active.count == 1 ? "" : "s")"
        return speed > 0 ? "\(count) · \(ByteFormat.speed(speed))" : count
    }

    // MARK: - Following the daemon

    /// Start following the daemon at the address in the settings. Called
    /// again after the address changed, it follows the new one.
    func start() {
        let address = settings.address
        guard follower == nil || following != address else {
            return
        }
        let moved = follower != nil
        follower?.cancel()
        generation += 1
        following = address
        connection = .connecting
        status = nil
        apps = []
        sources = ModelSources()
        machine = nil
        appsRead = false
        downloads = nil
        library = nil
        moving = nil
        scannerWork = nil
        checking = false
        scanActivity = .idle
        if moved {
            for work in leaving {
                work()
            }
            // The screens read again, from the new address.
            revision += 1
        }
        follower = Task { [weak self, client] in
            for await signal in client.events(at: address) {
                guard let self, !Task.isCancelled else {
                    return
                }
                await self.receive(signal)
            }
        }
    }

    func stop() {
        follower?.cancel()
        follower = nil
    }

    /// Take in what the connection reports. Internal so tests can drive the
    /// store without a stream.
    func receive(_ signal: DaemonSignal) async {
        // `start` may turn to another daemon while this waits for an
        // answer; what is left of the signal is then not written.
        let mine = generation
        switch signal {
        case .connected:
            await connected()
        case .disconnected:
            connection = .notRunning
            downloads = nil
            checking = false
            moving = nil
            library = nil
        case let .unreadable(reason):
            connection = .otherBuild(reason: reason)
            downloads = nil
            checking = false
            moving = nil
            library = nil
        case .refused:
            connection = .refused
            downloads = nil
            checking = false
            moving = nil
            library = nil
        case let .event(event):
            if connection != .running {
                await connected()
                guard mine == generation else {
                    return
                }
            }
            let had = downloads?.jobs
            let before = jobs
            downloads = event.downloads
            checking = event.checking
            moving = event.moving
            scannerWork = event.scanner
            if had != event.downloads.jobs {
                onJobsChanged?(had, event.downloads.jobs)
            }
            // A job that is done put files into apps. The screens look again
            // then, whether or not the daemon also says the library changed.
            let first = library == nil
            let finished = event.downloads.jobs.contains { job in
                job.state == .done && before.first { $0.id == job.id }?.state != .done
            }
            let changed = library != event.library
            library = event.library
            // The apps could not be read when the daemon came; ask again,
            // since a download needs them to know where it goes. Once they
            // have been read, an event does not ask for them.
            if !appsRead {
                await refreshApps()
            }
            if !first, changed || finished, mine == generation {
                await refreshStatus()
                if mine == generation {
                    revision += 1
                }
            }
        }
    }

    private func connected() async {
        guard connection != .running else {
            return
        }
        let mine = generation
        connection = .running
        await refreshStatus()
        await refreshApps()
        if mine == generation {
            revision += 1
            await whenConnected?()
        }
    }

    /// Read the daemon's status now.
    func refreshStatus() async {
        let address = settings.address
        guard let answer = try? await client.status(at: address), address == settings.address else {
            return
        }
        status = answer
    }

    /// Read the apps and what they take. The installed versions change
    /// when an app is updated, which the daemon only notices when asked.
    func refreshApps() async {
        let address = settings.address
        guard let answer = try? await client.apps(at: address), address == settings.address else {
            return
        }
        apps = answer.apps
        sources = ModelSources(all: answer.sources)
        machine = answer.machine
        appsRead = true
    }

    // MARK: - Asking the daemon

    /// Run something the owner asked for; a failure is shown to them.
    @discardableResult
    func attempt<T: Sendable>(_ work: (any DaemonClient, String) async throws -> T) async -> T? {
        do {
            return try await work(client, settings.address)
        } catch {
            problem = describe(error)
            return nil
        }
    }

    /// Put a download in the queue. Returns whether the daemon took it.
    @discardableResult
    func enqueue(_ request: PullRequest) async -> Bool {
        await attempt { client, address in try await client.enqueue(request, at: address) } != nil
    }

    /// Ask again for what a stopped job asked for, without the limit that
    /// stopped it, and take the stopped job away once the daemon has the
    /// new one. If the daemon refuses, the stopped job stays and the problem
    /// is shown.
    func fetchOnline(_ job: Job) async {
        let request = PullRequest(model: job.model, apps: job.apps, include: job.include, offline: false, kind: job.kind)
        guard await enqueue(request) else {
            return
        }
        await act(.cancel, on: job)
        await act(.remove, on: job)
    }

    func act(_ action: JobAction, on job: Job) async {
        await attempt { client, address in try await client.downloadAction(action, id: job.id, at: address) }
    }

    func clearFinished() async {
        await attempt { client, address in try await client.clearDownloads(at: address) }
    }

    /// Have the daemon look at the app folders now.
    func scan() async {
        guard !isScanning else {
            return
        }
        scanActivity = .running
        let mine = generation
        let outcome: ScanActivity
        do {
            outcome = .finished(try await client.scan(at: settings.address))
        } catch {
            outcome = .failed(message: describe(error))
        }
        // Another daemon is followed now; this scan was the old one's.
        guard mine == generation else {
            return
        }
        scanActivity = outcome
        await refreshStatus()
        revision += 1
    }

    /// Clear the outcome of the last scan.
    func dismissScan() {
        if !isScanning {
            scanActivity = .idle
        }
    }

    /// Hold the downloads to so many bytes a second; 0 for no limit. The
    /// governor in the next event carries the new value.
    func setSpeedLimit(_ limit: UInt64) async {
        await attempt { client, address in
            try await client.updateSettings([SettingChange(key: .speedLimit, value: .number(value: limit))], at: address)
        }
    }

    /// Ask the daemon to start again, for a changed setting to take effect.
    func restart() async {
        await attempt { client, address in try await client.restart(at: address) }
    }
}
