import SwiftUI

/// A click on a row gives the table the keyboard, so the arrow keys move in it
/// and open and close its rows. SwiftUI's table selects a clicked row and can
/// leave the keyboard where it was. A selection that changes for another
/// reason, such as text typed into the filter, leaves it there on purpose.
private struct KeyboardOnClick<Selection: Equatable>: ViewModifier {
    let selection: Selection
    @FocusState private var hasKeyboard: Bool

    func body(content: Content) -> some View {
        content
            .focused($hasKeyboard)
            .onChange(of: selection) {
                switch NSApp.currentEvent?.type {
                case .leftMouseDown, .leftMouseUp: hasKeyboard = true
                default: break
                }
            }
    }
}

extension View {
    /// Take the keyboard when a click changes `selection`.
    func takesKeyboardOnClick(selection: some Equatable) -> some View {
        modifier(KeyboardOnClick(selection: selection))
    }
}
