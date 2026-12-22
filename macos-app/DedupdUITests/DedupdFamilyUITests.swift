import XCTest

/// A model that dedupd holds in two editions, on a canned daemon.
@MainActor
final class DedupdFamilyUITests: XCTestCase {
    private var app = XCUIApplication()
    private let family = "family:huggingfacetb/smollm2-135m-instruct"
    private let gguf = "bartowski/SmolLM2-135M-Instruct-GGUF"
    private let mlx = "mlx-community/SmolLM2-135M-Instruct-4bit"

    override func setUp() async throws {
        continueAfterFailure = false
    }

    override func tearDown() async throws {
        app.terminate()
    }

    private func launch(pane: String) -> XCUIElement {
        app = XCUIApplication()
        app.launchArguments = ["-uiTestFixture", "running", "-pane", pane, "-appearance", "dark"]
        app.launch()
        app.activate()
        let window = app.windows.firstMatch
        XCTAssertTrue(window.waitForExistence(timeout: 10), "the window opens")
        return window
    }

    private func element(_ identifier: String, in window: XCUIElement, line: UInt = #line) -> XCUIElement {
        let element = window.descendants(matching: .any)[identifier].firstMatch
        XCTAssertTrue(element.waitForExistence(timeout: 5), "\(identifier) is on screen", line: line)
        return element
    }

    private func picture(_ window: XCUIElement, _ name: String) {
        app.activate()
        let attachment = XCTAttachment(screenshot: window.screenshot())
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }

    func testAModelShowsItsEditionsAndWhichOneWouldDo() {
        let window = launch(pane: "library")
        element(family, in: window).click()
        let words = window.staticTexts.matching(
            NSPredicate(format: "value CONTAINS %@", "Bionic and Ollama can use \(gguf):Q4_K_M")
        ).firstMatch
        XCTAssertTrue(words.waitForExistence(timeout: 5), "one edition would do for both apps")
        picture(window, "35-model-editions")

        element("delete-\(mlx)", in: window).click()
        XCTAssertTrue(element("confirm-delete", in: window).exists, "nothing is deleted before the owner has seen the list")
        app.typeKey(.escape, modifierFlags: [])

        element("edition-\(gguf):Q4_K_M", in: window).click()
        _ = element("remove-ollama", in: window)
        _ = element("model-\(mlx)", in: window)
        picture(window, "36-model-opened")
    }

    func testTheArrowKeysOpenAndCloseAModel() {
        let window = launch(pane: "library")
        element(family, in: window).click()
        app.typeKey(.rightArrow, modifierFlags: [])
        let edition = element("model-\(mlx)", in: window)
        app.typeKey(.leftArrow, modifierFlags: [])
        XCTAssertTrue(edition.waitForNonExistence(timeout: 5), "the row closes again")
    }

    func testTheFlatListHasARowForEachRepository() {
        let window = launch(pane: "library")
        let row = element(family, in: window)
        XCTAssertFalse(window.descendants(matching: .any)["model-\(mlx)"].firstMatch.exists, "the editions are folded away")
        element("group-editions", in: window).click()
        XCTAssertTrue(row.waitForNonExistence(timeout: 5))
        _ = element("model-\(mlx)", in: window)
        _ = element("model-\(gguf)", in: window)
    }

    func testDiscoverLeadsWithOneEditionAndListsTheOthers() {
        let window = launch(pane: "discover")
        let hit = element("hit-unsloth/Qwen3.8-9B-Instruct-GGUF", in: window)
        XCTAssertTrue(hit.label.hasSuffix("2 editions"), hit.label)
        hit.click()
        element("related-mlx-community/Qwen3.8-9B-Instruct-4bit", in: window).click()
        XCTAssertTrue(
            element("related-unsloth/Qwen3.8-9B-Instruct-GGUF", in: window).exists, "the other edition's details are open"
        )
        picture(window, "37-discover-editions")
    }
}
