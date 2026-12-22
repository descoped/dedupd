import AppKit
import SwiftUI
import Testing

@testable import Dedupd

@Suite("The keys of the Library's table")
@MainActor
struct LibraryTableKeyTests {
    private static let family = "family:huggingfacetb/smollm2-135m-instruct"

    /// The table in a window nobody sees, without the keyboard.
    private struct Shown {
        let library: LibraryStore
        let window: NSWindow
        let table: NSTableView
    }

    private func shown() async throws -> Shown {
        let daemon = await startedDaemon()
        let library = LibraryStore(daemon: daemon)
        await library.reload()
        let settings = AppSettings(defaults: try #require(UserDefaults(suiteName: "LibraryTableKeyTests")))
        let view = LibraryTable(rows: library.rows(grouped: true, onlyRunnable: false)) {}
            .environment(library)
            .environment(daemon)
            .environment(settings)
            .environment(Navigation())
            .environment(FavoritesStore(daemon: daemon))
            .environment(DiscoverStore(daemon: daemon))
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 1000, height: 500), styleMask: [.titled], backing: .buffered, defer: false
        )
        window.isReleasedWhenClosed = false
        window.alphaValue = 0
        window.contentView = NSHostingView(rootView: view)
        window.orderBack(nil)
        let content = try #require(window.contentView)
        #expect(await eventually { await self.outline(in: content)?.numberOfRows ?? 0 > 0 })
        let table = try #require(outline(in: content))
        window.makeFirstResponder(nil)
        return Shown(library: library, window: window, table: table)
    }

    private func outline(in view: NSView) -> NSTableView? {
        (view as? NSTableView) ?? view.subviews.lazy.compactMap { outline(in: $0) }.first
    }

    private func key(_ code: UInt16, _ scalar: Int, in window: NSWindow) throws -> NSEvent {
        let text = String(try #require(UnicodeScalar(scalar)))
        return try #require(NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: [.numericPad, .function], timestamp: 0,
            windowNumber: window.windowNumber, context: nil, characters: text, charactersIgnoringModifiers: text,
            isARepeat: false, keyCode: code
        ))
    }

    /// Make `event` the one the app is dealing with.
    private func current(_ event: NSEvent) {
        NSApp.postEvent(event, atStart: true)
        _ = NSApp.nextEvent(matching: .any, until: nil, inMode: .default, dequeue: true)
    }

    @Test("A click on a row gives the table the keyboard, and the arrow keys open and close the row")
    func click() async throws {
        let shown = try await shown()
        defer { shown.window.close() }
        current(try #require(NSEvent.mouseEvent(
            with: .leftMouseUp, location: .zero, modifierFlags: [], timestamp: 0,
            windowNumber: shown.window.windowNumber, context: nil, eventNumber: 1, clickCount: 1, pressure: 0
        )))
        shown.library.selection = Self.family
        #expect(await eventually { await shown.window.firstResponder === shown.table })
        #expect(await eventually { await shown.table.selectedRow == 0 })
        shown.window.sendEvent(try key(124, NSRightArrowFunctionKey, in: shown.window))
        #expect(await eventually { await shown.library.expanded == [Self.family] })
        shown.window.sendEvent(try key(123, NSLeftArrowFunctionKey, in: shown.window))
        #expect(await eventually { await shown.library.expanded.isEmpty })
    }

    @Test("A selection that changes while someone types leaves the keyboard where it is")
    func typing() async throws {
        let shown = try await shown()
        defer { shown.window.close() }
        current(try key(0, 97, in: shown.window))
        shown.library.selection = Self.family
        #expect(await eventually { await shown.table.selectedRow == 0 })
        #expect(shown.window.firstResponder !== shown.table)
    }
}
