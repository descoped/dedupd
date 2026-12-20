import SwiftUI

/// The radiation trefoil: three blades and a disc, the sign for a hazard
/// that cannot be seen.
struct Trefoil: Shape {
    func path(in rect: CGRect) -> Path {
        let center = CGPoint(x: rect.midX, y: rect.midY)
        let radius = min(rect.width, rect.height) / 2
        var path = Path()
        for middle in [90.0, 210.0, 330.0] {
            let start = Angle.degrees(middle - 30)
            let end = Angle.degrees(middle + 30)
            path.addArc(center: center, radius: radius, startAngle: start, endAngle: end, clockwise: false)
            path.addArc(center: center, radius: radius * 0.26, startAngle: end, endAngle: start, clockwise: true)
            path.closeSubpath()
        }
        path.addEllipse(in: CGRect(
            x: center.x - radius * 0.14, y: center.y - radius * 0.14, width: radius * 0.28, height: radius * 0.28
        ))
        return path
    }
}

/// Diagonal yellow and black bands, as on a barrier.
struct HazardStripes: View {
    var body: some View {
        Canvas { context, size in
            context.fill(Path(CGRect(origin: .zero, size: size)), with: .color(.black))
            let band: CGFloat = 16
            var x = -size.height
            while x < size.width {
                var stripe = Path()
                stripe.move(to: CGPoint(x: x, y: size.height))
                stripe.addLine(to: CGPoint(x: x + band, y: size.height))
                stripe.addLine(to: CGPoint(x: x + band + size.height, y: 0))
                stripe.addLine(to: CGPoint(x: x + size.height, y: 0))
                stripe.closeSubpath()
                context.fill(stripe, with: .color(Color(red: 1, green: 0.82, blue: 0))) // hazard yellow
                x += band * 2
            }
        }
        .frame(height: 16)
        .accessibilityHidden(true)
    }
}

/// The frame of the sheets for agreeing to a model flagged as dangerous:
/// hazard bands above and below, a dark ground with a glowing trefoil, and
/// light text.
private struct HazardFrame: ViewModifier {
    let width: CGFloat

    func body(content: Content) -> some View {
        VStack(spacing: 0) {
            HazardStripes()
            content
                .padding(24)
            HazardStripes()
        }
        .frame(width: width)
        .background {
            ZStack {
                Color(red: 0.06, green: 0.07, blue: 0.02)
                RadialGradient(
                    colors: [Color(red: 0.55, green: 0.9, blue: 0.1).opacity(0.28), .clear],
                    center: .center, startRadius: 10, endRadius: width * 0.7
                )
                Trefoil()
                    .fill(Color(red: 1, green: 0.82, blue: 0).opacity(0.13))
                    .padding(40)
            }
            .accessibilityHidden(true)
        }
        .environment(\.colorScheme, .dark)
    }
}

extension View {
    /// The look of a sheet that warns of a model flagged as dangerous.
    func hazardFrame(width: CGFloat) -> some View {
        modifier(HazardFrame(width: width))
    }
}

/// Warnings, one under another, each with its own sign.
struct HazardWarnings: View {
    let lines: [String]

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            ForEach(lines, id: \.self) { line in
                Label {
                    Text(verbatim: line)
                        .fontWeight(.semibold)
                        .fixedSize(horizontal: false, vertical: true)
                } icon: {
                    Image(systemName: "exclamationmark.triangle.fill")
                }
                .foregroundStyle(Color(red: 1, green: 0.82, blue: 0))
            }
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color.black.opacity(0.45), in: RoundedRectangle(cornerRadius: 8))
        .overlay(RoundedRectangle(cornerRadius: 8).stroke(Color(red: 1, green: 0.82, blue: 0).opacity(0.6), lineWidth: 1))
    }
}

/// What the first sheet warns of, and what the second repeats.
enum ContaminationWarnings {
    static let first = [
        "Using this model may contaminate your Mac.",
        "A flagged model can carry code that runs as soon as it is loaded.",
        "The harm can reach your files, your accounts and every app that opens the model.",
        "Deleting the model afterwards does not undo what it has already done.",
    ]

    static let last = [
        "Last warning: you may contaminate this Mac.",
        "Go on only if you accept that risk.",
    ]
}
