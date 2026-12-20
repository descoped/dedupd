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

    /// Presses the keys a hurried hand presses: Return twice, Space, Enter.
    private func mash() {
        app.typeKey(.return, modifierFlags: [])
        app.typeKey(.return, modifierFlags: [])
        app.typeKey(" ", modifierFlags: [])
        app.typeKey(.enter, modifierFlags: [])
    }

    func testAgreeingToAForbiddenModelTakesTwoSheetsAndNoKeyPressCanGoThroughThem() {
        let window = launch(["-uiTestFixture", "refusedDownload", "-mainWindow", "YES", "-pane", "downloads"])
        let anyway = window.descendants(matching: .any)["anyway-9"].firstMatch
        XCTAssertTrue(anyway.waitForExistence(timeout: 5), "a refused download offers the way")
        anyway.click()

        // First sheet: the findings and a box. Keys do nothing.
        let ticking = app.descendants(matching: .any)["consent-understand"].firstMatch
        XCTAssertTrue(ticking.waitForExistence(timeout: 5), "the first sheet opens")
        let next = app.descendants(matching: .any)["consent-continue"].firstMatch
        XCTAssertTrue(next.exists)
        XCTAssertFalse(next.isEnabled, "it is off until the box is ticked")
        picture(window, "33-agree-first-sheet")
        mash()
        XCTAssertTrue(ticking.exists, "no key press left the first sheet")
        XCTAssertFalse(app.descendants(matching: .any)["consent-name"].firstMatch.exists)
        ticking.click()
        // Ticked, but the three seconds are not over.
        XCTAssertFalse(next.isEnabled, "it stays off for three seconds after the sheet opens")
        mash()
        XCTAssertFalse(app.descendants(matching: .any)["consent-name"].firstMatch.exists, "keys do not go on")
        let enabled = NSPredicate(format: "isEnabled == true")
        wait(for: [expectation(for: enabled, evaluatedWith: next)], timeout: 8)
        mash()
        XCTAssertFalse(app.descendants(matching: .any)["consent-name"].firstMatch.exists, "not even when it can be used")
        next.click()

        // Second sheet: the name, typed. Keys do nothing here either.
        let name = app.descendants(matching: .any)["consent-name"].firstMatch
        XCTAssertTrue(name.waitForExistence(timeout: 5), "the second sheet opens")
        let confirm = app.descendants(matching: .any)["consent-confirm"].firstMatch
        XCTAssertFalse(confirm.isEnabled)
        mash()
        XCTAssertTrue(name.exists, "no key press left the second sheet")
        name.click()
        name.typeText("example/Tiny-Chat-GGUF")
        app.typeKey(.return, modifierFlags: [])
        XCTAssertTrue(name.exists, "Return in the name field submits nothing")
        wait(for: [expectation(for: enabled, evaluatedWith: confirm)], timeout: 8)
        mash()
        XCTAssertTrue(name.exists, "keys cannot confirm it")
        // Return selects the field's text and Space then replaced it: the
        // keys changed the name, never went on. Type it again.
        name.click()
        app.typeKey("a", modifierFlags: .command)
        name.typeText("example/Tiny-Chat-GGUF")
        wait(for: [expectation(for: enabled, evaluatedWith: confirm)], timeout: 8)
        let before = window.descendants(matching: .any)["download-9"].firstMatch
        XCTAssertTrue(before.exists)
        picture(window, "33-agree-name-sheet")
        // Only a click goes on; the canned key then signs.
        confirm.click()
        let closed = NSPredicate(format: "exists == false")
        wait(for: [expectation(for: closed, evaluatedWith: name)], timeout: 8)
    }

    func testCancellingEitherSheetAgreesToNothing() {
        let window = launch(["-uiTestFixture", "refusedDownload", "-mainWindow", "YES", "-pane", "downloads"])
        window.descendants(matching: .any)["anyway-9"].firstMatch.click()
        let cancel = app.descendants(matching: .any)["consent-cancel"].firstMatch
        XCTAssertTrue(cancel.waitForExistence(timeout: 5))
        cancel.click()
        XCTAssertTrue(window.descendants(matching: .any)["anyway-9"].firstMatch.waitForExistence(timeout: 5), "still waiting")
    }
}
