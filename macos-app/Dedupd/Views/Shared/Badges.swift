import DedupdClient
import SwiftUI

/// A small rounded label: a format, a tag, a state.
struct Tag: View {
    let text: String
    var tint: Color = .secondary

    var body: some View {
        Text(text)
            .font(.caption2.weight(.medium))
            .lineLimit(1)
            .fixedSize()
            .padding(.horizontal, 6)
            .padding(.vertical, 2)
            .foregroundStyle(tint)
            .background(tint.opacity(0.14), in: .rect(cornerRadius: 4))
    }
}

/// The formats a model comes in, as tags.
struct FormatBadges: View {
    let formats: [String]

    var body: some View {
        HStack(spacing: 4) {
            ForEach(formats, id: \.self) { format in
                Tag(text: FormatBadge.title(for: format), tint: FormatBadge.tint(for: format))
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(formats.map(FormatBadge.title(for:)).joined(separator: ", "))
    }
}

/// The one format that says how a model is used, for a table row.
struct PrimaryFormat: View {
    let meta: ModelMeta

    var body: some View {
        if let format = meta.primaryFormat {
            Tag(text: FormatBadge.title(for: format), tint: FormatBadge.tint(for: format))
                .help(meta.formats.map(FormatBadge.title(for:)).joined(separator: ", "))
                .accessibilityLabel(FormatBadge.title(for: format))
        }
    }
}

/// What this Mac makes of one way to take a model, in a word, with why in its
/// tooltip. The row's shade carries the colour.
struct FitMark: View {
    let fit: Fit

    var body: some View {
        if let mark = fit.mark {
            Tag(text: mark)
                .help(fit.explanation)
                .accessibilityLabel("\(mark): \(fit.explanation)")
        }
    }
}

/// One model's answer in a list: can it be run on this Mac, and where.
struct RunsHereCell: View {
    let fit: Fit
    let formats: [String]

    var body: some View {
        let verdict = fit.verdict(formats: formats)
        HStack(spacing: 4) {
            Image(systemName: verdict.symbol)
            Text(verbatim: verdict.text)
                .fontWeight(verdict.tone == .runs ? .semibold : .regular)
                .lineLimit(1)
        }
        .foregroundStyle(verdict.tone == .unsure ? .secondary : .primary)
        .help(fit.explanation)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(verdict.text)
    }
}

/// This Mac, above a list of models, and the switch that hides what does not
/// run on it.
struct MachineBar: View {
    let running: Int
    let total: Int

    @Environment(DaemonStore.self) private var daemon
    @Environment(AppSettings.self) private var settings

    var body: some View {
        @Bindable var settings = settings
        if let machine = daemon.machine {
            HStack(spacing: 10) {
                Image(systemName: "desktopcomputer")
                    .font(.title3)
                VStack(alignment: .leading, spacing: 1) {
                    Text(verbatim: machine.profile)
                        .fontWeight(.semibold)
                    Text(verbatim: "\(machine.limit) · \(running) of \(total) listed run here")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                .lineLimit(1)
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("machine-bar")
                Spacer(minLength: 12)
                Toggle("Only what runs here", isOn: $settings.onlyRunnable)
                    .toggleStyle(.switch)
                    .controlSize(.small)
                    .accessibilityIdentifier("only-runnable")
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
        }
    }
}

extension View {
    /// A row of a list of downloads, shaded by what this Mac makes of it.
    func shaded(by fit: Fit) -> some View {
        modifier(VariantShade(tone: fit.verdict(formats: []).tone))
    }
}

private struct VariantShade: ViewModifier {
    let tone: Verdict.Tone

    @Environment(AppSettings.self) private var settings

    func body(content: Content) -> some View {
        content
            .padding(.horizontal, 8)
            .padding(.vertical, 4)
            .background(
                settings.rowColors.shade(tone).map { Color(nsColor: $0) } ?? Color.clear,
                in: .rect(cornerRadius: 6)
            )
    }
}

/// The name of one way to take a model, with what this Mac makes of it, and
/// a line about it. A model that does not run here is dimmed; it can still be
/// downloaded.
struct VariantLabel: View {
    let variant: Variant
    let detail: String

    var body: some View {
        VStack(alignment: .leading, spacing: 1) {
            HStack(spacing: 6) {
                Text(variant.name)
                    .font(.callout.weight(.medium))
                    .fixedSize()
                    .help(variant.fit.explanation)
                if variant.recommended {
                    Tag(text: "Recommended", tint: .primary)
                        .help("The best balance of size and quality that fits in this Mac's GPU memory")
                }
                FitMark(fit: variant.fit)
            }
            Text(verbatim: detail)
                .font(.caption)
                .foregroundStyle(.secondary)
            if let memory = variant.memoryLine {
                Text(verbatim: memory)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .fixedSize()
            }
            if let warning = variant.diskWarning {
                Text(warning)
                    .font(.caption)
                    .foregroundStyle(.orange)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .opacity(variant.fit.state.isDimmed ? 0.55 : 1)
    }
}

/// Which Mac the marks are about.
struct MachineNote: View {
    @Environment(DaemonStore.self) private var daemon

    var body: some View {
        if let machine = daemon.machine {
            Text(verbatim: "Marked for this Mac: \(machine.summary). Memory needed is an estimate: "
                + "the weights and a quarter again. A long context needs more.")
                .font(.caption)
                .foregroundStyle(.tertiary)
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityIdentifier("machine-note")
        }
    }
}

/// The apps that have a model, as their short names.
struct AppBadges: View {
    let apps: [ModelApp]
    /// What to show when no app has it.
    var none = "—"
    /// What the apps are called. Handed in, not read from the environment:
    /// a table can make a cell that has none, which ends the app.
    let sources: ModelSources

    var body: some View {
        if apps.isEmpty {
            Text(none)
                .foregroundStyle(.tertiary)
        } else {
            HStack(spacing: 4) {
                ForEach(apps) { app in
                    Tag(text: sources.badge(app), tint: .primary)
                }
            }
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(apps.map(sources.shortTitle).joined(separator: ", "))
        }
    }
}

/// A model's state against its source: a symbol and, when there is room,
/// the words.
struct HealthLabel: View {
    let health: ModelHealth
    /// What the model's source is called.
    let source: String
    var showsText = true

    private var label: String { health.label(source: source) }

    var body: some View {
        HStack(spacing: 4) {
            Image(systemName: health.symbol)
                .foregroundStyle(health.tint)
            if showsText {
                Text(label)
            }
        }
        .help(label)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(label)
    }
}

/// A titled block of an inspector.
struct InspectorSection<Content: View>: View {
    let title: String
    @ViewBuilder var content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(title)
                .font(.caption.weight(.semibold))
                .foregroundStyle(.secondary)
                .textCase(.uppercase)
                .accessibilityAddTraits(.isHeader)
            content
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        // The same column for the names of the facts in every section and
        // for every model, so the values stay where they are when the
        // owner goes from one model to the next. Sized for the longest
        // name today, "Revisions kept"; a longer one needs a wider column.
        .environment(\.factLabelWidth, 104)
    }
}

extension EnvironmentValues {
    /// The least width of the column of names in a list of facts; nil
    /// where the column is as wide as its longest name.
    @Entry var factLabelWidth: CGFloat?
}

/// One fact about a model: its name on the left, its value on the right.
/// Used inside a `Grid`.
struct FactRow: View {
    let label: String
    let value: String
    var monospaced = false

    init(_ label: String, _ value: String, monospaced: Bool = false) {
        self.label = label
        self.value = value
        self.monospaced = monospaced
    }

    @Environment(\.factLabelWidth) private var labelWidth

    var body: some View {
        GridRow(alignment: .firstTextBaseline) {
            Text(label)
                .foregroundStyle(.secondary)
                .frame(minWidth: labelWidth, alignment: .trailing)
                .gridColumnAlignment(.trailing)
            Text(value)
                .font(monospaced ? .callout.monospaced() : .callout)
                .textSelection(.enabled)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .font(.callout)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(label): \(value)")
    }
}

/// The facts Hugging Face gives about a model, the ones that are known.
struct MetaFacts: View {
    let meta: ModelMeta
    var commit: String?
    /// "about 13.38 GB", when the size is known.
    var memory: String?
    /// Only what helps to choose a model; the rest is in the JSON.
    var isBrief = false

    var body: some View {
        Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: 12, verticalSpacing: 5) {
            if let task = meta.pipelineTag { FactRow("Task", task) }
            if let memory { FactRow("Memory", memory) }
            if let library = meta.libraryName, !isBrief { FactRow("Library", library) }
            if let parameters = meta.parameters { FactRow("Parameters", ByteFormat.parameters(parameters)) }
            if let architecture = meta.architecture, !isBrief { FactRow("Architecture", architecture) }
            if let context = meta.contextLength, !isBrief { FactRow("Context", "\(context.formatted()) tokens") }
            if let license = meta.license { FactRow("Licence", license) }
            if let base = meta.baseModel, !isBrief { FactRow("Based on", base) }
            if !meta.languages.isEmpty, !isBrief { FactRow("Languages", meta.languages.joined(separator: ", ")) }
            if let downloads = meta.downloads { FactRow("Downloads", ByteFormat.count(downloads)) }
            if let likes = meta.likes { FactRow("Likes", ByteFormat.count(likes)) }
            if let size = meta.usedStorage, !isBrief { FactRow("Repository", ByteFormat.string(size)) }
            if let modified = meta.modified { FactRow("Updated", TimeFormat.full(modified)) }
            if let created = meta.createdAt.flatMap(TimeFormat.date(iso:)), !isBrief {
                FactRow("Created", TimeFormat.full(created))
            }
            if meta.gated { FactRow("Access", "Gated: the terms must be accepted on the model's page") }
            if let commit, !isBrief { FactRow("Revision", String(commit.prefix(12)), monospaced: true) }
        }
    }
}

/// Tags that wrap onto as many lines as they need.
struct TagCloud: View {
    let tags: [String]

    var body: some View {
        FlowLayout(spacing: 4) {
            ForEach(tags, id: \.self) { tag in
                Tag(text: tag)
            }
        }
    }
}

/// Lays its children out in rows, starting a new row when one is full.
struct FlowLayout: Layout {
    var spacing: CGFloat = 4

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache _: inout ()) -> CGSize {
        let rows = arrange(subviews, width: proposal.width ?? .infinity)
        return CGSize(width: proposal.width ?? rows.width, height: rows.height)
    }

    func placeSubviews(in bounds: CGRect, proposal _: ProposedViewSize, subviews: Subviews, cache _: inout ()) {
        let rows = arrange(subviews, width: bounds.width)
        for (subview, point) in zip(subviews, rows.points) {
            subview.place(at: CGPoint(x: bounds.minX + point.x, y: bounds.minY + point.y), proposal: .unspecified)
        }
    }

    private struct Arrangement {
        var points: [CGPoint]
        var width: CGFloat
        var height: CGFloat
    }

    private func arrange(_ subviews: Subviews, width: CGFloat) -> Arrangement {
        var points: [CGPoint] = []
        var origin = CGPoint.zero
        var rowHeight: CGFloat = 0
        var widest: CGFloat = 0
        for subview in subviews {
            let size = subview.sizeThatFits(.unspecified)
            if origin.x > 0, origin.x + size.width > width {
                origin = CGPoint(x: 0, y: origin.y + rowHeight + spacing)
                rowHeight = 0
            }
            points.append(origin)
            origin.x += size.width + spacing
            rowHeight = max(rowHeight, size.height)
            widest = max(widest, origin.x - spacing)
        }
        return Arrangement(points: points, width: widest, height: origin.y + rowHeight)
    }
}
