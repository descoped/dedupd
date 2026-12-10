import AppKit
import SwiftUI

/// Shades the whole row of a table behind its cells. SwiftUI's `Table` has no
/// way to colour a row, so this finds the AppKit row view its cell is in.
/// Every row of a shaded table carries one: AppKit reuses row views, and one
/// with no colour takes the shade of the row before it away.
struct RowShade: NSViewRepresentable {
    let color: NSColor?

    func makeNSView(context: Context) -> Marker {
        let marker = Marker()
        marker.color = color
        return marker
    }

    func updateNSView(_ marker: Marker, context: Context) {
        marker.color = color
    }

    /// An empty view in a cell, which gives its row the shade.
    final class Marker: NSView {
        var color: NSColor? {
            didSet { needsLayout = true }
        }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            needsLayout = true
        }

        override func layout() {
            super.layout()
            var view = superview
            while let current = view, !(current is NSTableRowView) {
                view = current.superview
            }
            guard let row = view else {
                return
            }
            let shade = row.subviews.lazy.compactMap { $0 as? Shade }.first ?? Shade.add(to: row)
            shade.color = color
        }

        override func hitTest(_ point: NSPoint) -> NSView? { nil }
    }

    /// The colour itself, behind every cell of the row. It is translucent, so
    /// that the selection shows through it.
    final class Shade: NSView {
        var color: NSColor? {
            didSet { needsDisplay = true }
        }

        static func add(to row: NSView) -> Shade {
            let shade = Shade(frame: row.bounds)
            shade.autoresizingMask = [.width, .height]
            row.addSubview(shade, positioned: .below, relativeTo: nil)
            return shade
        }

        override func draw(_ dirtyRect: NSRect) {
            guard let color else {
                return
            }
            color.setFill()
            NSBezierPath(roundedRect: bounds.insetBy(dx: 10, dy: 1), xRadius: 6, yRadius: 6).fill()
        }

        override func hitTest(_ point: NSPoint) -> NSView? { nil }
    }
}

extension Verdict.Tone {
    /// The colour behind a row with this answer; none where it is not known.
    var shade: NSColor? {
        switch self {
        case .runs: NSColor.systemGreen.withAlphaComponent(0.11)
        case .tight: NSColor.systemOrange.withAlphaComponent(0.11)
        case .no: NSColor.systemRed.withAlphaComponent(0.08)
        case .unsure: nil
        }
    }
}
