import XCTest

/// Opens every screen on a canned daemon, in a window that has to fit the
/// screen it is on. A window wider than its screen made the app abort while
/// it laid out the split view, so `uitest.yml` can run this on a small one.
@MainActor
final class DedupdScreenUITests: XCTestCase {
    func testEveryScreenOpensAndTheWindowFitsTheScreen() throws {
        let app = XCUIApplication()
        app.launchArguments = ["-uiTestFixture", "downloading", "-appearance", "dark"]
        app.launch()
        app.activate()
        defer { app.terminate() }
        let window = app.windows.firstMatch
        XCTAssertTrue(window.waitForExistence(timeout: 10), "the window opens")

        let panes = ["library", "discover", "favorites", "downloads", "activity", "storage", "daemon"]
        for (round, pane) in (panes + panes.reversed()).enumerated() {
            let row = window.descendants(matching: .any)["pane-\(pane)"].firstMatch
            XCTAssertTrue(row.waitForExistence(timeout: 5), "\(pane) is in the sidebar")
            row.click()
            XCTAssertEqual(app.state, .runningForeground, "the app runs on with \(pane) open")
            if round < panes.count {
                let picture = XCTAttachment(screenshot: window.screenshot())
                picture.name = "9\(round)-fits-\(pane)"
                picture.lifetime = .keepAlways
                add(picture)
            }
        }
        let screen = try XCTUnwrap(NSScreen.main).frame.width
        XCTAssertLessThanOrEqual(window.frame.width, screen, "the window fits the screen")
    }
}
