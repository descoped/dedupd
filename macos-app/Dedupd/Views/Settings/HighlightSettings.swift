import DedupdClient
import SwiftUI

/// How the rows are shaded, and where a model stops fitting this Mac. The
/// colours are the app's own; the limits are the daemon's, which judges.
struct HighlightSettings: View {
    @Environment(AppSettings.self) private var settings
    @Environment(DaemonStore.self) private var daemon
    /// The limits as the daemon has them; nil until it has answered.
    @State private var limits: Limits?

    private struct Limits: Equatable {
        var fits: UInt64
        var tight: UInt64
    }

    var body: some View {
        @Bindable var settings = settings
        Form {
            Section("Row colours") {
                colorRow("Runs here", .runs, \.runs)
                colorRow("Tight", .tight, \.tight)
                colorRow("Cannot run", .no, \.cannot)
                Slider(value: $settings.rowColors.strength, in: RowColors.strengths) {
                    Text("Strength")
                }
                .accessibilityIdentifier("shade-strength")
                Button("Use the Standard Colours") {
                    settings.rowColors = .standard
                }
                .disabled(settings.rowColors == .standard)
                .accessibilityIdentifier("standard-colours")
            }
            Section("What fits") {
                if let limits {
                    Stepper(value: fits(limits), in: 10...limits.tight, step: 5) {
                        LabeledContent("Fits up to", value: "\(limits.fits) %")
                    }
                    .accessibilityIdentifier("fit-up-to")
                    Stepper(value: tight(limits), in: limits.fits...100, step: 5) {
                        LabeledContent("Too large above", value: "\(limits.tight) %")
                    }
                    .accessibilityIdentifier("tight-up-to")
                    Text(
                        "Percent of the memory macOS lets the GPU use. Weights between the two are tight. "
                            + "Fits up to 80 % and too large above 100 % are the standard."
                    )
                    .font(.caption)
                    .foregroundStyle(.secondary)
                } else {
                    Text("Shown once dedupd is running: it judges the models.")
                        .foregroundStyle(.secondary)
                }
            }
        }
        .formStyle(.grouped)
        .task(id: daemon.isRunning) {
            await read()
        }
    }

    private func colorRow(_ title: String, _ tone: Verdict.Tone, _ key: WritableKeyPath<RowColors, String?>) -> some View {
        ColorPicker(
            title,
            selection: Binding {
                Color(nsColor: settings.rowColors.base(tone) ?? .clear)
            } set: { chosen in
                settings.rowColors[keyPath: key] = RowColors.hex(NSColor(chosen))
            },
            supportsOpacity: false
        )
    }

    private func fits(_ now: Limits) -> Binding<UInt64> {
        Binding { now.fits } set: { value in
            change(Limits(fits: value, tight: now.tight), .fitUpTo, value)
        }
    }

    private func tight(_ now: Limits) -> Binding<UInt64> {
        Binding { now.tight } set: { value in
            change(Limits(fits: now.fits, tight: value), .tightUpTo, value)
        }
    }

    private func read() async {
        let found = await daemon.isRunning
            ? try? daemon.client.settings(at: daemon.address)
            : nil
        limits = found.map { Limits(fits: $0.fitUpTo, tight: $0.tightUpTo) }
    }

    /// Tell the daemon, and read what it judges by now: the Mac's limits are
    /// shown over the lists.
    private func change(_ wanted: Limits, _ key: Setting, _ value: UInt64) {
        limits = wanted
        Task {
            await daemon.attempt { client, address in
                try await client.updateSettings([SettingChange(key: key, value: .number(value: value))], at: address)
            }
            await daemon.refreshApps()
            await read()
        }
    }
}
