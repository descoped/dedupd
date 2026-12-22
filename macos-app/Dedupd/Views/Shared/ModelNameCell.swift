import DedupdClient
import SwiftUI

/// The widths of the columns that hold one short thing, the same in every
/// table of models. Each is as wide as the longest thing it shows.
enum TableWidth {
    /// A format tag; "Safetensors" is the longest.
    static let format: CGFloat = 68
    /// A symbol and "Bionic · Ollama".
    static let runs: CGFloat = 148
    /// "Ollama library", in the smaller type of the column.
    static let source: CGFloat = 84
    /// "156.38 GB".
    static let size: CGFloat = 70
    /// The short names of up to three apps.
    static let apps: CGFloat = 124
    /// One symbol under the word "State".
    static let state: CGFloat = 40
    /// "45 minutes ago".
    static let time: CGFloat = 100
}

/// A model's name in a table. Compact rows show `organisation/name` on one
/// line; larger rows put the name first and who made it, with the licence,
/// on a second line.
struct ModelNameCell: View {
    let name: String
    let organisation: String
    let detail: String
    let comfortable: Bool
    /// What this Mac makes of the model, where that is known.
    var fit: Fit?
    /// How many editions of the model the row stands for.
    var editions = 1
    /// The site the model is from, when no column says so.
    var source: String?

    var body: some View {
        HStack(spacing: 6) {
            names
                .opacity(fit?.state.isDimmed == true ? 0.55 : 1)
            if let source {
                Tag(text: source)
            }
            if editions > 1 {
                Tag(text: Editions.count(editions))
            }
        }
        .lineLimit(1)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(label)
    }

    private var label: String {
        var words = "\(organisation)/\(name)"
        if comfortable, !detail.isEmpty { words += ", \(detail)" }
        if let source { words += ", \(source)" }
        if editions > 1 { words += ", \(Editions.count(editions))" }
        return words
    }

    private var names: some View {
        Group {
            if comfortable {
                VStack(alignment: .leading, spacing: 2) {
                    Text(name)
                        .fontWeight(.medium)
                        .truncationMode(.middle)
                    Text([organisation, detail].filter { !$0.isEmpty }.joined(separator: " · "))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .truncationMode(.tail)
                }
                .padding(.vertical, 4)
            } else {
                // `organisation/name` when the column has room for all of
                // it; otherwise the model's own name, which is the part that
                // tells two rows apart. Never half an organisation.
                ViewThatFits(in: .horizontal) {
                    Text("\(Text(organisation + "/").foregroundStyle(.secondary))\(name)")
                        .fixedSize()
                    Text(name)
                        .truncationMode(.middle)
                }
                .help("\(organisation)/\(name)")
            }
        }
    }
}

/// The site a model is from, in a table's column; for editions from several
/// sites their number, with the names in the tooltip.
struct SourceCell: View {
    let repos: [String]
    /// Handed in, as `AppBadges` has it.
    let sources: ModelSources

    var body: some View {
        Text(verbatim: sources.label(of: repos))
            .font(.callout)
            .foregroundStyle(.secondary)
            .lineLimit(1)
            .help(names)
            .accessibilityLabel(names)
    }

    private var names: String {
        sources.titles(of: repos).joined(separator: ", ")
    }
}
