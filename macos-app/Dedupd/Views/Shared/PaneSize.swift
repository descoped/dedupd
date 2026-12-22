import SwiftUI

/// The sizes every screen of the main window has in common.
///
/// A split view's column takes its smallest width from what is in it. When
/// that changed from one screen to the next, or while a screen settled, the
/// window kept laying itself out again, and in a narrow window AppKit gave up
/// with an exception ("more Update Constraints in Window passes than there
/// are views"). So the smallest sizes are fixed here, whatever is shown.
enum PaneSize {
    /// The window: narrower than the smallest screen a Mac offers (1024
    /// points), and room for the sidebar, a screen and the inspector.
    static let window = CGSize(width: 960, height: 540)
    static let content = CGSize(width: 400, height: 300)
    static let inspector: ClosedRange<CGFloat> = 320 ... 560
    static let inspectorIdeal: CGFloat = 390
}

extension View {
    /// A screen's own content, beside the sidebar and the inspector.
    func paneContent() -> some View {
        frame(
            minWidth: PaneSize.content.width, maxWidth: .infinity,
            minHeight: PaneSize.content.height, maxHeight: .infinity
        )
    }

    /// The inspector's column, as wide on every screen.
    func paneInspector() -> some View {
        inspectorColumnWidth(
            min: PaneSize.inspector.lowerBound, ideal: PaneSize.inspectorIdeal, max: PaneSize.inspector.upperBound
        )
    }
}
