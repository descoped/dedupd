import XCTest

/// Drives the app with a canned daemon behind it. Started with
/// `-uiTestFixture <name>` the app opens its main window on fixed data and
/// touches neither the real daemon nor the owner's preferences.
///
/// Each test attaches pictures of the window; `just app-screenshots` exports
/// them.
@MainActor
final class DedupdUITests: XCTestCase {
    private var app = XCUIApplication()
    /// The version the app under test carries: this bundle is built from the
    /// same Version.xcconfig.
    private let appVersion = Bundle(for: DedupdUITests.self).infoDictionary?["CFBundleShortVersionString"] as? String ?? "?"

    override func setUp() async throws {
        continueAfterFailure = false
    }

    override func tearDown() async throws {
        app.terminate()
    }

    // MARK: - Helpers

    /// Start the app on a canned daemon and return its main window.
    private func launch(
        _ fixture: String, pane: String? = nil, file: StaticString = #filePath, line: UInt = #line
    ) -> XCUIElement {
        launch(arguments: ["-uiTestFixture", fixture] + (pane.map { ["-pane", $0] } ?? []), file: file, line: line)
    }

    /// A failure is reported at the test's own line, not in here.
    private func launch(arguments: [String], file: StaticString = #filePath, line: UInt = #line) -> XCUIElement {
        app = XCUIApplication()
        app.launchArguments = arguments + ["-appearance", "dark"]
        app.launch()
        app.activate()
        let window = app.windows.firstMatch
        XCTAssertTrue(window.waitForExistence(timeout: 10), "the window opens", file: file, line: line)
        return window
    }

    /// The element with this identifier, whatever kind it is.
    private func element(
        _ identifier: String, in window: XCUIElement, timeout: TimeInterval = 5, file: StaticString = #filePath,
        line: UInt = #line
    ) -> XCUIElement {
        let element = window.descendants(matching: .any)[identifier].firstMatch
        XCTAssertTrue(element.waitForExistence(timeout: timeout), "\(identifier) is on screen", file: file, line: line)
        return element
    }

    /// A piece of text on screen that has these words in it. On macOS a
    /// text's words are its accessibility value, not its label.
    private func text(_ words: String, in window: XCUIElement) -> XCUIElement {
        window.staticTexts.matching(NSPredicate(format: "value CONTAINS %@", words)).firstMatch
    }

    /// An element of any kind whose label has these words in it.
    private func labelled(_ words: String, in window: XCUIElement) -> XCUIElement {
        window.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS %@", words)).firstMatch
    }

    private func go(to pane: String, in window: XCUIElement) {
        element("pane-\(pane)", in: window).click()
    }

    /// A picture of the window. It is cut out of the screen, so the app is
    /// brought to the front first; a window of another app that is in front
    /// of it would be in the picture.
    private func screenshot(_ window: XCUIElement, _ name: String) {
        app.activate()
        let attachment = XCTAttachment(screenshot: window.screenshot())
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }

    // MARK: - The screens

    func testEverySidebarRowOpensItsScreen() {
        let window = launch("running")
        for (pane, title) in [
            ("downloads", "Downloads"), ("storage", "Storage"), ("daemon", "Daemon"),
            ("discover", "Discover"), ("favorites", "Favorites"), ("activity", "Activity"), ("library", "Library"),
        ] {
            go(to: pane, in: window)
            XCTAssertTrue(window.title.hasPrefix(title), "the \(pane) row opens its screen, not \(window.title)")
        }
    }

    func testLibraryListsTheModelsAndShowsOneInFull() {
        let window = launch("running")

        let model = element("model-bartowski/SmolLM2-135M-Instruct-GGUF", in: window)
        XCTAssertTrue(
            element("model-mlx-community/SmolLM-135M-Instruct-4bit", in: window).exists,
            "a model no app has is listed too"
        )
        XCTAssertEqual(element("sidebar-status", in: window).label, "Running, version \(appVersion)")
        screenshot(window, "01-library")

        model.click()
        XCTAssertTrue(element("remove-ollama", in: window).exists, "Ollama has the model, so it can be deactivated there")
        XCTAssertTrue(element("place-hf", in: window).exists, "the Hugging Face cache does not, so it can be activated there")
        XCTAssertTrue(labelled("Parameters: 135M", in: window).exists)
        screenshot(window, "02-library-inspector")

        element("row-density", in: window).click()
        XCTAssertEqual(
            element("model-bartowski/SmolLM2-135M-Instruct-GGUF", in: window).label,
            "bartowski/SmolLM2-135M-Instruct-GGUF, apache-2.0",
            "larger rows add a second line"
        )
        screenshot(window, "03-library-larger-rows")

        element("remove-ollama", in: window).click()
        XCTAssertTrue(element("confirm-removal", in: window).exists, "nothing is removed before the owner has seen the list")
        XCTAssertTrue(text("manifests/hf.co/bartowski/SmolLM2-135M-Instruct-GGUF/Q4_K_M", in: window).exists)
        screenshot(window, "04-remove-from-app")
    }

    func testAModelIsArchivedAndRestored() {
        let window = launch("running")
        element("model-lmstudio-community/Qwen3.8-27B-MLX-4bit", in: window).click()

        element("archive-model", in: window).click()
        XCTAssertTrue(element("confirm-archive", in: window).exists, "nothing is archived before the owner has seen what it does")
        XCTAssertTrue(element("archive-steps", in: window).label.contains("The model is taken out of Bionic."))
        XCTAssertTrue(element("archive-to", in: window).exists, "with two archives, the owner chooses")
        screenshot(window, "05-archive-a-model")

        element("confirm-archive", in: window).click()
        XCTAssertTrue(element("restore-model", in: window).waitForExistence(timeout: 5), "an archived model can be restored")
        XCTAssertFalse(
            window.descendants(matching: .any)["remove-bionic"].firstMatch.exists,
            "an archived model is in no app"
        )
        screenshot(window, "06-archived-model")

        // With stores on two disks, Restore is a menu that asks which one.
        element("restore-model", in: window).click()
        let internalStore = app.menuItems.matching(NSPredicate(format: "title BEGINSWITH %@", "Internal")).firstMatch
        XCTAssertTrue(internalStore.waitForExistence(timeout: 5), "Restore asks which store")
        internalStore.click()
        XCTAssertTrue(element("archive-model", in: window).waitForExistence(timeout: 5), "a restored model can be archived again")
    }

    func testDiscoverFindsAModelAndQueuesADownload() {
        let window = launch("running", pane: "discover")

        let hit = element("hit-unsloth/Qwen3.8-9B-Instruct-GGUF", in: window)
        XCTAssertTrue(labelled("In Bionic and Ollama", in: window).exists, "a model that is already here says so")
        hit.click()

        let ollama = element("target-gguf-ollama", in: window)
        XCTAssertEqual(ollama.value as? Int, 1, "GGUF goes into Ollama unless the owner chose otherwise")
        XCTAssertEqual(element("target-gguf-hf", in: window).value as? Int, 0)
        screenshot(window, "07-discover")
        element("other-versions", in: window).click()
        _ = element("download-Q8_0", in: window)
        screenshot(window, "30-discover-other-versions")
        element("other-versions", in: window).click()

        // A wider table has room for the columns that stepped aside, and
        // gives them up again when the inspector comes back.
        app.typeKey("i", modifierFlags: [.command, .option])
        screenshot(window, "28-discover-wide")
        app.typeKey("i", modifierFlags: [.command, .option])
        screenshot(window, "29-discover-narrow-again")

        element("download-Q4_K_M", in: window).click()
        go(to: "downloads", in: window)
        // The canned daemon numbers what the app queues from 20. The job in
        // the queue is what shows that the daemon took the download.
        let queued = element("download-20", in: window).label
        XCTAssertTrue(queued.contains("unsloth/Qwen3.8-9B-Instruct-GGUF:Q4_K_M"), "the download is in the queue: \(queued)")
        XCTAssertFalse(app.sheets.firstMatch.exists, "no failure was shown for it")
        screenshot(window, "08-download-queued")
    }

    func testDownloadsWithNothingToDownloadSaySo() {
        let window = launch("running", pane: "downloads")
        XCTAssertTrue(text("Nothing is being downloaded", in: window).waitForExistence(timeout: 5))
        screenshot(window, "23-downloads-idle")
    }

    func testDownloadsShowProgressAndCanBePaused() {
        let window = launch("downloading", pane: "downloads")

        let running = element("download-7", in: window)
        XCTAssertTrue(running.label.contains("41.94 MB of 106.07 MB"), "the progress of the download: \(running.label)")
        XCTAssertTrue(element("download-5", in: window).label.contains("accept the model's terms"), "why a download needs the owner")
        XCTAssertTrue(element("governor", in: window).exists)
        running.click()
        XCTAssertTrue(text("Found 4 files at revision", in: window).waitForExistence(timeout: 5), "the download's history")
        screenshot(window, "09-downloads")

        element("pause-7", in: window).click()
        XCTAssertTrue(element("resume-7", in: window).exists, "a paused download can be resumed")
        XCTAssertTrue(element("download-7", in: window).label.contains("Paused"))

        element("clear-finished", in: window).click()
        XCTAssertTrue(
            window.descendants(matching: .any)["download-4"].firstMatch.waitForNonExistence(timeout: 10),
            "the finished one is gone"
        )
        screenshot(window, "10-downloads-paused")
    }

    func testFavoritesListTheStarredModels() {
        let window = launch("running", pane: "favorites")
        XCTAssertTrue(window.title.hasPrefix("Favorites"))
        XCTAssertTrue(element("favorites-table", in: window).exists)
        XCTAssertTrue(element("favorites-sync", in: window).exists, "the likes can be read again")
        screenshot(window, "18-favorites")
    }

    func testActivityShowsTheHistory() {
        let window = launch("running", pane: "activity")
        XCTAssertTrue(window.title.hasPrefix("Activity"))
        XCTAssertTrue(element("activity-list", in: window).exists)
        screenshot(window, "19-activity")
    }

    func testStorageShowsThePlacesAndAsksBeforeCleaningUp() {
        let window = launch("running", pane: "storage")

        XCTAssertTrue(element("location-store", in: window).exists)
        XCTAssertTrue(element("archive-Archive", in: window).exists, "each archive has its row")
        XCTAssertTrue(element("archive-Drawer", in: window).exists)
        XCTAssertTrue(element("add-archive", in: window).exists)
        XCTAssertTrue(element("store-Internal", in: window).exists, "each store has its row")
        XCTAssertTrue(element("store-Studio", in: window).exists)
        XCTAssertTrue(element("add-store", in: window).exists)
        XCTAssertTrue(element("sharing-saves", in: window).exists)
        XCTAssertTrue(element("check-result", in: window).exists)
        screenshot(window, "11-storage")

        element("review-clean", in: window).click()
        XCTAssertTrue(element("confirm-clean", in: window).exists, "the files are listed before anything is removed")
        screenshot(window, "12-clean-up")

        element("confirm-clean", in: window).click()
        XCTAssertTrue(text("The last clean-up freed 4.92 GB.", in: window).waitForExistence(timeout: 5))
    }

    func testARightClickOffersWhatAppliesAndDeletesAModel() {
        let window = launch("running")
        let row = "model-bartowski/SmolLM2-135M-Instruct-GGUF"
        element(row, in: window).rightClick()
        for item in ["Deactivate from Ollama…", "Archive…", "Show in Discover", "Delete…"] {
            XCTAssertTrue(app.menuItems[item].firstMatch.waitForExistence(timeout: 5), "the menu offers \(item)")
        }
        screenshot(window, "25-right-click-menu")

        app.menuItems["Delete…"].firstMatch.click()
        XCTAssertTrue(element("delete-steps", in: window).label.contains("dedupd forgets the model."))
        XCTAssertTrue(element("confirm-delete", in: window).isEnabled)
        screenshot(window, "26-delete-a-model")

        element("confirm-delete", in: window).click()
        XCTAssertTrue(
            window.descendants(matching: .any)[row].firstMatch.waitForNonExistence(timeout: 10),
            "the deleted model leaves the list"
        )
    }

    func testSettingsHoldTheShadingAndTheLimits() {
        _ = launch("running")
        app.typeKey(",", modifierFlags: .command)
        let tab = app.buttons["This Mac"].firstMatch
        XCTAssertTrue(tab.waitForExistence(timeout: 10), "Settings has a tab for this Mac")
        tab.click()
        let settings = app.windows.containing(.any, identifier: "shade-strength").firstMatch
        XCTAssertTrue(settings.waitForExistence(timeout: 5))
        XCTAssertTrue(element("standard-colours", in: settings).exists)
        XCTAssertTrue(element("fit-up-to", in: settings).exists, "the limits are read from the daemon")
        XCTAssertTrue(element("tight-up-to", in: settings).exists)
        screenshot(settings, "27-settings-this-mac")
    }

    func testDaemonScreenShowsTheServiceAndItsSettings() {
        let window = launch("running", pane: "daemon")

        XCTAssertTrue(text("Running, version \(appVersion)", in: window).waitForExistence(timeout: 5))
        XCTAssertTrue(element("stop-agent", in: window).exists)
        XCTAssertTrue(element("uninstall-agent", in: window).exists)
        XCTAssertTrue(element("apply-settings", in: window).exists)
        XCTAssertFalse(element("apply-settings", in: window).isEnabled, "nothing to apply until something is changed")
        screenshot(window, "13-daemon")
    }

    func testWithoutADaemonTheAppOffersToInstallIt() {
        let window = launch("notRunning")

        XCTAssertTrue(text("The daemon is not running", in: window).waitForExistence(timeout: 5))
        XCTAssertEqual(element("sidebar-status", in: window).label, "The daemon is not running")
        screenshot(window, "14-not-running")

        element("go-to-daemon", in: window).click()
        XCTAssertTrue(element("install-agent", in: window).exists)
        screenshot(window, "15-install")
    }

    func testMenuBarPanelShowsTheStateAtAGlance() {
        let window = launch(arguments: ["-uiTestFixture", "downloading", "-panelWindow", "YES"])

        XCTAssertTrue(text("Running, version \(appVersion)", in: window).waitForExistence(timeout: 5))
        XCTAssertEqual(element("tile-store", in: window).label, "Store, 275.72 GB, 61 files")
        XCTAssertEqual(element("tile-shared", in: window).label, "Shared with apps, 270.83 GB, not stored twice")
        XCTAssertEqual(element("tile-archive", in: window).label, "Archives, 2 of 2 attached, backup: Archive")
        XCTAssertTrue(labelled("Downloading, 41.94 MB of 106.07 MB", in: window).exists, "the download in flight")
        XCTAssertTrue(element("open-main", in: window).isEnabled)
        screenshot(window, "16-menu-panel")

        element("scan-button", in: window).click()
        XCTAssertTrue(element("scan-result", in: window, timeout: 5).exists)
    }

    func testPanelOffersToFixAnActivationThatStopped() {
        let window = launch(arguments: ["-uiTestFixture", "stoppedActivation", "-panelWindow", "YES"])
        let fix = element("fetch-online-8", in: window)
        XCTAssertEqual(fix.label, "Fetch and Activate")
        XCTAssertTrue(element("cancel-8", in: window).exists, "and to give up")
        screenshot(window, "31-panel-stopped-activation")

        fix.click()
        XCTAssertTrue(window.descendants(matching: .any)["cancel-8"].waitForNonExistence(timeout: 5), "the stopped job is gone")
    }

    func testPanelFieldOpensAModelByItsAddress() {
        let window = launch(arguments: ["-uiTestFixture", "running", "-panelWindow", "YES"])
        let field = element("panel-find", in: window)

        // An address that only looks like Hugging Face's goes nowhere.
        field.click()
        field.typeText("https://huggingface.co@evil.example/org/repo\n")
        XCTAssertTrue(text("That is not a model's name or an address on huggingface.co", in: window).waitForExistence(timeout: 5))
        XCTAssertEqual(app.windows.count, 1, "no other window opened")
        screenshot(window, "17-menu-panel-refused")

        // The model's own address opens Discover on that model.
        field.click()
        field.typeKey("a", modifierFlags: .command)
        field.typeText("https://hf.co/bartowski/SmolLM2-135M-Instruct-GGUF?download=true\n")
        let shown = app.staticTexts.matching(
            NSPredicate(format: "value CONTAINS %@", "The inspector shows bartowski/SmolLM2-135M-Instruct-GGUF")
        ).firstMatch
        XCTAssertTrue(shown.waitForExistence(timeout: 10), "Discover shows the model")
        let main = app.windows.containing(.any, identifier: "pane-discover").firstMatch
        XCTAssertTrue(main.exists)
        screenshot(main, "24-discover-from-panel")
    }

    /// The real thing: the app, the Rust client and a running daemon. Skipped
    /// unless a daemon's address is given, because it downloads a model:
    ///
    ///     just app-live 127.0.0.1:8643
    ///
    /// Point it at a daemon with a scratch home, not at the real one.
    func testLiveDaemonDownloadsAModel() throws {
        let environment = ProcessInfo.processInfo.environment
        let address = (environment["DEDUPD_LIVE_ADDRESS"] ?? "").trimmingCharacters(in: .whitespaces)
        try XCTSkipIf(address.isEmpty, "set DEDUPD_LIVE_ADDRESS to run against a daemon")
        let model = environment["DEDUPD_LIVE_MODEL"] ?? "bartowski/SmolLM2-135M-Instruct-GGUF:Q4_K_M"
        let parts = model.split(separator: ":").map(String.init)
        let repository = try XCTUnwrap(parts.first, "DEDUPD_LIVE_MODEL is empty")
        let variant = parts.count > 1 ? parts[1] : "all files"

        let window = launch(arguments: ["-mainWindow", "YES", "-daemonAddress", address, "-pane", "discover"])
        XCTAssertTrue(
            element("sidebar-status", in: window).label.contains("Running, version"),
            "the daemon at \(address) answers"
        )

        let search = window.searchFields.firstMatch
        XCTAssertTrue(search.waitForExistence(timeout: 10))
        search.click()
        search.typeText(repository + "\n")
        let download = element("download-\(variant)", in: window, timeout: 30)
        screenshot(window, "20-live-model")
        download.click()

        go(to: "downloads", in: window)
        let done = window.descendants(matching: .any)
            .matching(NSPredicate(format: "label CONTAINS %@ AND label CONTAINS 'Activated in'", model)).firstMatch
        XCTAssertTrue(done.waitForExistence(timeout: 300), "the download of \(model) finishes")
        screenshot(window, "21-live-downloaded")

        go(to: "library", in: window)
        XCTAssertTrue(element("model-\(repository)", in: window, timeout: 20).exists, "the model is in the library")
        screenshot(window, "22-live-library")
    }
}
