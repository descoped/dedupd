import AppKit

/// Only one dedupd app runs for each account, whichever copy of it is opened:
/// the one in /Applications, one in a build folder, another version.
///
/// The app that runs holds a lock on a file for as long as it lives; the
/// system releases it when the app ends, however it ends. A second one finds
/// the lock taken, asks the first to show its window and ends.
@MainActor
final class SingleInstance {
    static let shared = SingleInstance(file: standardFile)

    /// Sent by a second app to the one that runs.
    nonisolated static let showWindow = Notification.Name("io.descoped.dedupd.app.showWindow")

    nonisolated static var standardFile: URL {
        URL.applicationSupportDirectory.appending(path: "io.descoped.dedupd.app/running.lock")
    }

    private let file: URL
    private var descriptor: Int32 = -1

    init(file: URL) {
        self.file = file
    }

    deinit {
        if descriptor >= 0 {
            close(descriptor)
        }
    }

    /// Whether this app may run. False only when another one holds the lock:
    /// a lock file that cannot be made must not keep the app from starting.
    func claim() -> Bool {
        if descriptor >= 0 {
            return true
        }
        try? FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        // Closed in the programs the app starts, which would keep the lock.
        let opened = open(file.path, O_RDWR | O_CREAT | O_CLOEXEC, 0o600)
        guard opened >= 0 else {
            return true
        }
        if flock(opened, LOCK_EX | LOCK_NB) != 0 {
            let isTaken = errno == EWOULDBLOCK
            close(opened)
            return !isTaken
        }
        descriptor = opened
        return true
    }

    /// Ask the app that runs to show its window, and name this process, which
    /// is about to end.
    func handOver() {
        DistributedNotificationCenter.default().postNotificationName(
            Self.showWindow, object: String(getpid()), userInfo: nil, deliverImmediately: true
        )
    }

    /// Bring this app to the front once the one that asked is gone.
    ///
    /// macOS does not let an app that was not clicked put itself in front, so
    /// the system is asked to open it, as a double click on it would. While
    /// the other one still ends, the system could take that one for it.
    static func comeForward(after other: pid_t?) async {
        for _ in 0 ..< 40 {
            guard let other, NSRunningApplication(processIdentifier: other) != nil else {
                break
            }
            try? await Task.sleep(for: .milliseconds(50))
        }
        _ = try? await NSWorkspace.shared.openApplication(at: Bundle.main.bundleURL, configuration: .init())
    }
}
