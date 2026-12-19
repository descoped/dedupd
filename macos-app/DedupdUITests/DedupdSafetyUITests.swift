import XCTest

/// What the app shows of the audit's findings, on a canned daemon.
@MainActor
final class DedupdSafetyUITests: XCTestCase {
    private var app = XCUIApplication()

    override func setUp() async throws {
        continueAfterFailure = false
    }

    override func tearDown() async throws {
        app.terminate()
    }

    private func launch(_ arguments: [String]) -> XCUIElement {
        app = XCUIApplication()
        app.launchArguments = arguments + ["-appearance", "dark"]
        app.launch()
        app.activate()
        let window = app.windows.firstMatch
        XCTAssertTrue(window.waitForExistence(timeout: 10), "the window opens")
        return window
    }

    private func picture(_ window: XCUIElement, _ name: String) {
        app.activate()
        let attachment = XCTAttachment(screenshot: window.screenshot())
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }

    func testARefusedDownloadShowsTheForbiddenSignAndNoWayToTryAgain() {
        let window = launch(["-uiTestFixture", "refusedDownload", "-panelWindow", "YES"])
        let row = window.descendants(matching: .any)["download-progress"].firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 5), "the panel lists the job")
        XCTAssertTrue(window.descendants(matching: .any)["cancel-9"].waitForExistence(timeout: 5), "it can be given up")
        XCTAssertFalse(window.descendants(matching: .any)["retry-9"].exists, "asking again would be refused the same way")
        XCTAssertTrue(window.staticTexts.matching(NSPredicate(format: "value CONTAINS %@", "Not downloaded")).firstMatch.exists)
        picture(window, "32-panel-refused-download")
    }
}
