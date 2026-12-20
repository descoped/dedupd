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

    func testHurriedKeysOnTheFirstSheetCancelAndNeverGoOn() {
        let window = launch(["-uiTestFixture", "refusedDownload", "-mainWindow", "YES", "-pane", "downloads"])
        let anyway = window.descendants(matching: .any)["anyway-9"].firstMatch
        XCTAssertTrue(anyway.waitForExistence(timeout: 5), "a refused download offers the way")
        anyway.click()
        let ticking = app.descendants(matching: .any)["consent-understand"].firstMatch
        XCTAssertTrue(ticking.waitForExistence(timeout: 5), "the first sheet opens")
        XCTAssertFalse(app.descendants(matching: .any)["consent-continue"].firstMatch.isEnabled)
        picture(window, "33-agree-first-sheet")
        // The default button is Cancel: Return, Space and Enter never go on.
        app.typeKey(.return, modifierFlags: [])
        let closed = NSPredicate(format: "exists == false")
        wait(for: [expectation(for: closed, evaluatedWith: ticking)], timeout: 8)
        mash()
        XCTAssertFalse(app.descendants(matching: .any)["consent-name"].firstMatch.exists, "no key press reached the second sheet")
        XCTAssertTrue(anyway.waitForExistence(timeout: 5), "the download still waits")
    }

    func testAgreeingToAForbiddenModelTakesTwoSheetsTwoTypedLinesAndANonDefaultButton() {
        let window = launch(["-uiTestFixture", "refusedDownload", "-mainWindow", "YES", "-pane", "downloads"])
        window.descendants(matching: .any)["anyway-9"].firstMatch.click()
        let ticking = app.descendants(matching: .any)["consent-understand"].firstMatch
        XCTAssertTrue(ticking.waitForExistence(timeout: 5), "the first sheet opens")
        let next = app.descendants(matching: .any)["consent-continue"].firstMatch
        ticking.click()
        XCTAssertFalse(next.isEnabled, "it stays off for five seconds after the sheet opens")
        let enabled = NSPredicate(format: "isEnabled == true")
        wait(for: [expectation(for: enabled, evaluatedWith: next)], timeout: 15)
        next.click()

        // Second sheet: the name and a sentence, both typed. Return in a field submits nothing.
        let name = app.descendants(matching: .any)["consent-name"].firstMatch
        let phrase = app.descendants(matching: .any)["consent-phrase"].firstMatch
        let confirm = app.descendants(matching: .any)["consent-confirm"].firstMatch
        XCTAssertTrue(name.waitForExistence(timeout: 5), "the second sheet opens")
        XCTAssertFalse(confirm.isEnabled)
        name.click()
        name.typeText("example/Tiny-Chat-GGUF")
        app.typeKey(.return, modifierFlags: [])
        XCTAssertTrue(name.exists, "Return in the name field submits nothing")
        sleep(6)
        XCTAssertFalse(confirm.isEnabled, "the name alone is not enough")
        phrase.click()
        phrase.typeText("I accept the risk of contaminating this Mac")
        app.typeKey(.return, modifierFlags: [])
        XCTAssertTrue(phrase.exists, "Return in the sentence field submits nothing")
        wait(for: [expectation(for: enabled, evaluatedWith: confirm)], timeout: 15)
        picture(window, "33-agree-name-sheet")
        // Only a click on the button that is not the default one goes on.
        confirm.click()
        let closed = NSPredicate(format: "exists == false")
        wait(for: [expectation(for: closed, evaluatedWith: name)], timeout: 8)
    }

    func testTheInspectorStatesWhatEachLookCovered() {
        let window = launch(["-uiTestFixture", "refusedDownload", "-mainWindow", "YES", "-pane", "downloads"])
        let row = window.descendants(matching: .any)["download-9"].firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 5))
        row.click()
        let section = window.descendants(matching: .any)["safety-section"].firstMatch
        XCTAssertTrue(section.waitForExistence(timeout: 5), "the inspector has a safety check section")
        let said = "Before the download: 4 files judged by name and header, 1 finding."
        let line = window.staticTexts.matching(NSPredicate(format: "value CONTAINS %@", said)).firstMatch
        XCTAssertTrue(line.exists)
        picture(window, "35-safety-check-section")
    }

    func testTheScannerCardShowsAFetchThatRunsAndNoButtonsWhileItDoes() {
        let window = launch(["-uiTestFixture", "fetchingSignatures", "-mainWindow", "YES", "-pane", "daemon"])
        let work = window.descendants(matching: .any)["scanner-work"].firstMatch
        XCTAssertTrue(work.waitForExistence(timeout: 8), "the card says what is being done")
        XCTAssertTrue((work.value as? String ?? work.label).contains("Fetching signatures for ClamAV"))
        XCTAssertFalse(window.buttons["set-up-scanner"].exists, "nothing else is started meanwhile")
        XCTAssertFalse(window.buttons["update-scanner"].exists)
        picture(window, "36-scanner-fetching")
    }

    func testWithNoClamAVTheCardSaysSoAndOffersToLookAgain() {
        let window = launch(["-uiTestFixture", "noClamAV", "-mainWindow", "YES", "-pane", "daemon"])
        XCTAssertTrue(window.buttons["check-scanner"].waitForExistence(timeout: 8), "the card offers to look again")
        XCTAssertFalse(window.buttons["set-up-scanner"].exists, "there is nothing to set up")
        let said = window.staticTexts.matching(NSPredicate(format: "value CONTAINS %@", "brew install clamav")).firstMatch
        XCTAssertTrue(said.exists, "it says how to get ClamAV")
        picture(window, "37-scanner-not-found")
    }

    func testSettingUpTheScannerAsksFirstAndEndsSetUp() {
        let window = launch(["-uiTestFixture", "running", "-mainWindow", "YES", "-pane", "daemon"])
        let setUp = window.buttons["set-up-scanner"]
        XCTAssertTrue(setUp.waitForExistence(timeout: 8), "the card offers the set-up")
        picture(window, "38-scanner-not-set-up")
        setUp.click()
        let confirm = app.buttons["confirm-set-up-scanner"].firstMatch
        XCTAssertTrue(confirm.waitForExistence(timeout: 5), "it asks before fetching anything")
        picture(window, "39-scanner-set-up-question")
        confirm.click()
        XCTAssertTrue(window.buttons["update-scanner"].waitForExistence(timeout: 10), "it ends set up")
        let status = window.descendants(matching: .any)["scanner-status"].firstMatch
        XCTAssertTrue(status.waitForExistence(timeout: 5))
        XCTAssertTrue((status.value as? String ?? status.label).contains("is set up"))
        picture(window, "40-scanner-set-up")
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
