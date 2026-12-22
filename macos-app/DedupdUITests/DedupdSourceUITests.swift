import XCTest

/// The sites models come from, as Discover and the inspectors show them: on
/// the canned daemon, which has a made-up second one, and on a real daemon.
@MainActor
final class DedupdSourceUITests: XCTestCase {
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

    private func element(
        _ identifier: String, in window: XCUIElement, timeout: TimeInterval = 5, line: UInt = #line
    ) -> XCUIElement {
        let element = window.descendants(matching: .any)[identifier].firstMatch
        XCTAssertTrue(element.waitForExistence(timeout: timeout), "\(identifier) is on screen", line: line)
        return element
    }

    private func picture(_ window: XCUIElement, _ name: String) {
        app.activate()
        let attachment = XCTAttachment(screenshot: window.screenshot())
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }

    /// Search at the site with this name, chosen in the Source menu, which
    /// offers all of `titles`.
    private func choose(_ title: String, of titles: [String], in window: XCUIElement) {
        element("discover-source", in: window, timeout: 15).click()
        for offered in titles {
            XCTAssertTrue(app.menuItems[offered].firstMatch.waitForExistence(timeout: 5), "the menu offers \(offered)")
        }
        app.menuItems[title].firstMatch.click()
    }

    private func search(_ words: String, in window: XCUIElement) {
        let field = window.searchFields.firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 10))
        field.click()
        field.typeKey("a", modifierFlags: .command)
        field.typeText(words + "\n")
    }

    func testDiscoverShowsTheModelsOfTheSourceThatIsChosen() {
        let window = launch(["-uiTestFixture", "running", "-pane", "discover"])
        let titles = ["Hugging Face", "Example Hub"]
        let plain = "unsloth/Qwen3.8-9B-Instruct-GGUF"
        _ = element("hit-\(plain)", in: window)

        choose("Example Hub", of: titles, in: window)
        element("hit-models.example/\(plain)", in: window).click()
        let here = window.descendants(matching: .any)["hit-\(plain)"].firstMatch
        XCTAssertTrue(here.waitForNonExistence(timeout: 5), "the other site's models are gone from the list")
        // It can go into the cache of its own source's tools, and only that.
        let cache = element("target-gguf-source-cache", in: window)
        XCTAssertEqual(cache.label, "EX cache")
        XCTAssertFalse(window.descendants(matching: .any)["target-gguf-hf"].firstMatch.exists)
        picture(window, "38-discover-source")

        // Outside Discover nothing else says where the model is from.
        element("favorite", in: window).click()
        element("pane-favorites", in: window).click()
        _ = element("favorite-models.example/\(plain)", in: window)
        let source = element("source-models.example/\(plain)", in: window)
        XCTAssertTrue([source.label, source.value as? String].contains("Example Hub"))
        picture(window, "39-favorites-source")
        element("pane-discover", in: window).click()

        choose("Hugging Face", of: titles, in: window)
        _ = element("hit-\(plain)", in: window)
    }

    /// Download a small model from ModelScope, then take the same one from
    /// Hugging Face, whose weights are then on this Mac (`just app-live`).
    func testLiveDaemonHasEverySource() throws {
        let live = try LiveDaemonSettings.fromEnvironment()
        // A row for each repository. Given as an option it holds for this run
        // only; the button would change the owner's own setting.
        let window = launch(live.launchArguments + ["-groupEditions", "<false/>"])
        let name = "bartowski/SmolLM2-135M-Instruct-GGUF"
        let there = "modelscope.cn/\(name)"

        openModel(there, at: "ModelScope", in: window)
        let download = element("download-Q4_K_M", in: window, timeout: 30)
        XCTAssertEqual(download.label, "Download")
        picture(window, "live-modelscope")
        download.click()
        element("pane-downloads", in: window).click()
        let done = window.descendants(matching: .any).matching(
            NSPredicate(format: "label CONTAINS %@ AND label CONTAINS 'Activated in'", "\(there):Q4_K_M")
        ).firstMatch
        XCTAssertTrue(done.waitForExistence(timeout: 300), "the download from ModelScope finishes")
        picture(window, "live-downloaded")

        openModel(name, at: "Hugging Face", in: window)
        let activate = element("download-Q4_K_M", in: window, timeout: 30)
        XCTAssertEqual(activate.label, "Activate", "the same file is stored once, whichever site it is from")
        picture(window, "live-hugging-face")
        activate.click()

        element("pane-library", in: window).click()
        element("model-\(name)", in: window, timeout: 60).click()
        let other = element("model-\(there)", in: window, timeout: 20)
        XCTAssertTrue(other.label.contains("ModelScope"), other.label)
        other.click()
        picture(window, "live-library")
    }

    private func openModel(_ repository: String, at title: String, in window: XCUIElement) {
        element("pane-discover", in: window).click()
        choose(title, of: ["Hugging Face", "ModelScope"], in: window)
        search("SmolLM2-135M-Instruct-GGUF", in: window)
        element("hit-\(repository)", in: window, timeout: 30).click()
    }
}
