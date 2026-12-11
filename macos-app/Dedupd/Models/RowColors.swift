import AppKit
import DedupdClient

/// The colours the rows are shaded with, by what this Mac makes of a model.
struct RowColors: Equatable {
    /// `#RRGGBB`; nil is the system's own green, orange and red.
    var runs: String?
    var tight: String?
    var cannot: String?
    /// How strong the shade is, as an opacity.
    var strength = Self.standardStrength

    static let standardStrength = 0.11
    static let strengths = 0.04...0.35
    static let standard = RowColors()

    /// The colour of an answer at full strength; none where it is not known.
    func base(_ tone: Verdict.Tone) -> NSColor? {
        switch tone {
        case .runs: runs.flatMap(Self.color) ?? .systemGreen
        case .tight: tight.flatMap(Self.color) ?? .systemOrange
        case .no: cannot.flatMap(Self.color) ?? .systemRed
        case .unsure: nil
        }
    }

    /// The colour behind a row with this answer. What cannot run is a little
    /// lighter than the rest: red carries further.
    func shade(_ tone: Verdict.Tone) -> NSColor? {
        base(tone)?.withAlphaComponent(tone == .no ? strength * 0.73 : strength)
    }

    /// A colour as `#RRGGBB`.
    static func hex(_ color: NSColor) -> String? {
        guard let rgb = color.usingColorSpace(.sRGB) else {
            return nil
        }
        let byte = { (part: CGFloat) in Int((part * 255).rounded()) }
        return String(format: "#%02X%02X%02X", byte(rgb.redComponent), byte(rgb.greenComponent), byte(rgb.blueComponent))
    }

    /// The colour `#RRGGBB` names; nil for anything else.
    static func color(_ hex: String) -> NSColor? {
        guard hex.count == 7, hex.hasPrefix("#"), let value = UInt32(hex.dropFirst(), radix: 16) else {
            return nil
        }
        let part = { (shift: UInt32) in CGFloat((value >> shift) & 0xFF) / 255 }
        return NSColor(srgbRed: part(16), green: part(8), blue: part(0), alpha: 1)
    }
}
