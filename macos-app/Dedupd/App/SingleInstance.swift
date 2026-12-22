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
        // For the next one to know whom to hand over to.
        let pid = Data("\(getpid())\n".utf8)
        ftruncate(opened, 0)
        _ = pid.withUnsafeBytes { pwrite(opened, $0.baseAddress, $0.count, 0) }
        return true
    }

    /// The process that holds the lock, as it wrote it down.
    var holder: pid_t? {
        (try? String(contentsOf: file, encoding: .utf8))
            .flatMap { pid_t($0.trimmingCharacters(in: .whitespacesAndNewlines)) }
    }

    /// Have the app that runs show its window, in front.
    ///
    /// The notification opens the window. macOS does not let an app that was
    /// not clicked put itself in front, and this one ends too early to be
    /// asked, so the system's own `open` brings the running copy forward, as
    /// a double click on it would.
    func handOver() {
        DistributedNotificationCenter.default().postNotificationName(
            Self.showWindow, object: nil, userInfo: nil, deliverImmediately: true
        )
        guard let copy = holder.flatMap(NSRunningApplication.init(processIdentifier:))?.bundleURL else {
            return
        }
        let opener = Process()
        opener.executableURL = URL(filePath: "/usr/bin/open")
        opener.arguments = [copy.path]
        try? opener.run()
    }
}
