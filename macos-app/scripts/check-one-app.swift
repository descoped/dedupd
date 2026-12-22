// Opens the built app twice and checks that one is left, with its window in
// front. Only for GitHub's machines (uitest.yml): it starts the real app,
// which on the owner's Mac would follow the owner's daemon.
//
// Usage: swift check-one-app.swift <Dedupd.app>
import AppKit

func fail(_ why: String) -> Never {
    print("error: \(why)")
    exit(1)
}

guard ProcessInfo.processInfo.environment["GITHUB_ACTIONS"] == "true" else {
    fail("this runs on GitHub's machines only")
}
guard CommandLine.arguments.count == 2 else {
    fail("usage: check-one-app.swift <Dedupd.app>")
}
let app = CommandLine.arguments[1]
let bundle = "io.descoped.dedupd.app"

@discardableResult
func run(_ tool: String, _ arguments: String...) -> Int32 {
    let process = Process()
    process.executableURL = URL(filePath: tool)
    process.arguments = arguments
    do { try process.run() } catch { fail("\(tool): \(error)") }
    process.waitUntilExit()
    return process.terminationStatus
}

func wait(_ seconds: Double, until condition: () -> Bool) -> Bool {
    let end = Date(timeIntervalSinceNow: seconds)
    while Date() < end {
        // NSWorkspace learns of other apps through the run loop.
        RunLoop.current.run(until: Date(timeIntervalSinceNow: 0.2))
        if condition() { return true }
    }
    return condition()
}

func running() -> [pid_t] {
    NSRunningApplication.runningApplications(withBundleIdentifier: bundle).map(\.processIdentifier)
}

func windows(of pid: pid_t) -> Int {
    let all = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]]
    return (all ?? []).filter {
        $0[kCGWindowOwnerPID as String] as? pid_t == pid && $0[kCGWindowLayer as String] as? Int == 0
    }.count
}

func front() -> String { NSWorkspace.shared.frontmostApplication?.bundleIdentifier ?? "none" }

run("/usr/bin/pkill", "-x", "Dedupd")
_ = wait(10) { running().isEmpty }
// Not the first launch, which opens the window by itself.
run("/usr/bin/defaults", "write", bundle, "hasLaunchedBefore", "-bool", "YES")

run("/usr/bin/open", "-n", app)
guard wait(20, until: { running().count == 1 }), let first = running().first else { fail("the app did not start") }
_ = wait(4) { false }
guard windows(of: first) == 0 else { fail("the app opened a window by itself, so this shows nothing") }
run("/usr/bin/open", "-a", "TextEdit")
_ = wait(10) { front() == "com.apple.TextEdit" }
print("before: app \(first), windows \(windows(of: first)), in front \(front())")

// Another copy, as a build in another folder is; then the same one again.
let folder = FileManager.default.temporaryDirectory.appending(path: "second-\(getpid())")
let copy = folder.appending(path: "Dedupd.app").path
do { try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true) } catch { fail("\(error)") }
guard run("/usr/bin/ditto", app, copy) == 0 else { fail("the app could not be copied") }
// Each twice, as the hand-over depends on which app is gone first.
for second in [copy, app, copy, app] {
    run("/usr/bin/open", "-a", "TextEdit")
    _ = wait(10) { front() == "com.apple.TextEdit" }
    run("/usr/bin/open", "-n", second)
    let shown = wait(15) { windows(of: first) > 0 && front() == bundle }
    _ = wait(2) { false }
    print("after \(second == copy ? "another copy" : "the same copy"): apps \(running()), "
        + "windows of the first \(windows(of: first)), in front \(front())")
    guard running() == [first] else { fail("the second app did not leave it to the first") }
    guard shown else { fail("the first app's window is not in front") }
}
run("/usr/bin/pkill", "-x", "Dedupd")
print("One app runs, and opening another shows its window.")
