import SwiftUI

/// The sizes every screen of the main window has in common, and how the
/// width beside the sidebar is shared between a screen and its inspector.
enum PaneSize {
    /// The window: narrower than the smallest screen a Mac offers (1024
    /// points), and room for the sidebar, a screen and the inspector.
    static let window = CGSize(width: 960, height: 540)
    static let content = CGSize(width: 380, height: 300)
    static let inspector: ClosedRange<CGFloat> = 300 ... 560
    static let inspectorStandard: CGFloat = 350
    /// The line between a screen and its inspector.
    static let divider: CGFloat = 1
    /// What a screen and its inspector need at least, side by side.
    static let both = content.width + divider + inspector.lowerBound

    /// How wide the inspector is drawn: as wide as the owner made it, as far
    /// as the screen beside it keeps its smallest width.
    static func inspectorWidth(wanted: CGFloat, available: CGFloat) -> CGFloat {
        let most = min(inspector.upperBound, available - content.width - divider)
        return max(inspector.lowerBound, min(wanted, most))
    }
}

extension View {
    /// A screen's own content, beside the sidebar and the inspector.
    func paneContent() -> some View {
        frame(
            minWidth: PaneSize.content.width, maxWidth: .infinity,
            minHeight: PaneSize.content.height, maxHeight: .infinity
        )
    }

    /// The details of what is selected, on the right of a screen.
    ///
    /// Not SwiftUI's own `inspector`: beside a sidebar in a window narrower
    /// than about 1200 points it lays the window out again and again until
    /// AppKit ends the app ("more Update Constraints in Window passes than
    /// there are views"; seen on macOS 27.0.1, with empty views too). Before
    /// going back to it, run `uitest.yml` with `small_screen`.
    func paneInspector(isPresented: Binding<Bool>, @ViewBuilder content: @escaping () -> some View) -> some View {
        PaneWithInspector(isPresented: isPresented, pane: self, inspector: content)
    }
}

private struct PaneWithInspector<Pane: View, Inspector: View>: View {
    @Binding var isPresented: Bool
    let pane: Pane
    @ViewBuilder let inspector: () -> Inspector

    @Environment(AppSettings.self) private var settings
    /// Starts at the narrowest, so a first drawing never has to shrink.
    @State private var available = PaneSize.both
    /// How wide the inspector was when the drag began.
    @State private var dragStart: CGFloat?
    /// The width during a drag; it is kept in the preferences at its end.
    @State private var dragged: CGFloat?

    private var width: CGFloat {
        PaneSize.inspectorWidth(wanted: dragged ?? settings.inspectorWidth, available: available)
    }

    var body: some View {
        HStack(spacing: 0) {
            pane
            if isPresented {
                Divider()
                    .frame(width: PaneSize.divider)
                    .overlay { handle }
                    // Above the inspector, so the whole handle can be taken.
                    .zIndex(1)
                inspector()
                    .frame(width: width)
                    .frame(maxHeight: .infinity)
                    .accessibilityElement(children: .contain)
                    .accessibilityLabel("Inspector")
            }
        }
        // Measured is the width there is, not the width the two take: this
        // frame is as wide as its place whatever is in it.
        .frame(minWidth: PaneSize.both, maxWidth: .infinity, alignment: .leading)
        .onGeometryChange(for: CGFloat.self, of: \.size.width) { available = $0 }
    }

    /// Takes the line between the two: drag to resize, double-click for the
    /// standard width.
    private var handle: some View {
        Color.clear
            .frame(width: 9)
            .contentShape(Rectangle())
            .pointerStyle(.columnResize)
            .gesture(
                DragGesture(minimumDistance: 1, coordinateSpace: .global)
                    .onChanged { drag in
                        let start = dragStart ?? width
                        dragStart = start
                        dragged = PaneSize.inspectorWidth(
                            wanted: start - drag.translation.width, available: available
                        )
                    }
                    .onEnded { _ in
                        settings.inspectorWidth = dragged ?? settings.inspectorWidth
                        dragStart = nil
                        dragged = nil
                    }
            )
            .onTapGesture(count: 2) { settings.inspectorWidth = PaneSize.inspectorStandard }
            .accessibilityElement()
            .accessibilityLabel("Inspector width")
            .accessibilityValue("\(Int(width)) points")
            .accessibilityAdjustableAction { direction in
                let step: CGFloat = direction == .increment ? 20 : -20
                settings.inspectorWidth = PaneSize.inspectorWidth(wanted: width + step, available: available)
            }
            .accessibilityIdentifier("inspector-width")
    }
}
