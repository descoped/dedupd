import DedupdClient
import SwiftUI

/// The sheets of agreeing to a model the safety check forbids. No button is
/// the default one and Return does nothing on them; the buttons that go on
/// stay off for three seconds after a sheet opens and until the box is
/// ticked or the name is typed; the button that goes on is not where the
/// last sheet's Cancel was. The system's authentication comes last, so
/// confirming a sheet changes nothing by itself.
struct ConsentFlowSheet: View {
    let flow: OverrideStore.Flow

    @Environment(OverrideStore.self) private var store

    var body: some View {
        switch flow.stage {
        case .preparing:
            ConsentWorking(text: "Checking the key and asking the daemon…")
        case .review:
            if let request = flow.request {
                ConsentReviewSheet(job: flow.job, request: request)
            }
        case .typeName:
            ConsentNameSheet(job: flow.job)
        case .signing:
            ConsentWorking(text: "Waiting for your password or Touch ID…")
        case let .failed(message):
            ConsentFailedSheet(message: message)
        }
    }
}

private struct ConsentWorking: View {
    let text: String

    @Environment(OverrideStore.self) private var store

    var body: some View {
        VStack(spacing: 14) {
            ProgressView()
            Text(verbatim: text)
            Button("Cancel") {
                store.cancel()
            }
            .keyboardShortcut(.defaultAction)
            .buttonStyle(.borderedProminent)
            .accessibilityIdentifier("consent-cancel")
        }
        .hazardFrame(width: 420)
    }
}

/// The first sheet: what was found, and a box to tick.
private struct ConsentReviewSheet: View {
    let job: Job
    let request: ConsentRequest

    @Environment(OverrideStore.self) private var store
    @State private var ticked = false
    @State private var waited = false

    @Environment(DaemonStore.self) private var daemon

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Label("DANGER: this model was flagged as dangerous", systemImage: "nosign")
                .font(.title3.bold())
                .foregroundStyle(.red)
            Text(verbatim: job.repo)
                .font(.headline)
            VStack(alignment: .leading, spacing: 6) {
                ForEach(Array(request.findings.enumerated()), id: \.offset) { _, finding in
                    Label {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(verbatim: finding.words)
                            Text(verbatim: finding.foundBy)
                                .font(.caption)
                                .foregroundStyle(.secondary)
                            Text(verbatim: finding.risk)
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                        .fixedSize(horizontal: false, vertical: true)
                    } icon: {
                        Image(systemName: finding.symbol).foregroundStyle(finding.tint)
                    }
                }
            }
            HazardWarnings(lines: ContaminationWarnings.first)
            Text(verbatim: job.consentEffect(daemon.sources))
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            Toggle("I understand this model was flagged as dangerous", isOn: $ticked)
                .toggleStyle(.checkbox)
                .accessibilityIdentifier("consent-understand")
            HStack {
                Button("Cancel") {
                    store.cancel()
                }
                .keyboardShortcut(.defaultAction)
                .buttonStyle(.borderedProminent)
                .accessibilityIdentifier("consent-cancel")
                Spacer()
                Button("Continue…") {
                    store.goToName()
                }
                .disabled(!ConsentRules.canContinue(ticked: ticked, waited: waited))
                .accessibilityIdentifier("consent-continue")
            }
        }
        .buttonStyle(.bordered)
        .hazardFrame(width: 560)
        .task {
            try? await Task.sleep(for: ConsentRules.wait)
            waited = true
        }
    }
}

/// The second sheet: the model's name, typed.
private struct ConsentNameSheet: View {
    let job: Job

    @Environment(OverrideStore.self) private var store
    @State private var typed = ""
    @State private var phrase = ""
    @State private var waited = false

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Label("Type the model's name and the sentence below to go on", systemImage: "keyboard")
                .font(.title3.bold())
            HazardWarnings(lines: ContaminationWarnings.last)
            Text(verbatim: job.repo)
                .font(.system(.body, design: .monospaced))
                .textSelection(.enabled)
            // Return in the field submits nothing.
            TextField("Name of the model", text: $typed)
                .onSubmit {
                    // Return in the field submits nothing.
                }
                .accessibilityIdentifier("consent-name")
            Text(verbatim: ConsentRules.phrase)
                .font(.system(.body, design: .monospaced))
                .textSelection(.enabled)
            TextField("The sentence above", text: $phrase)
                .onSubmit {
                    // Return in the field submits nothing.
                }
                .accessibilityIdentifier("consent-phrase")
            Text("Then the system asks for your login password (or Touch ID, if this Mac has it). Nothing is agreed to before that.")
                .font(.callout)
                .foregroundStyle(.secondary)
            HStack {
                Button("Cancel") {
                    store.cancel()
                }
                .keyboardShortcut(.defaultAction)
                .buttonStyle(.borderedProminent)
                .accessibilityIdentifier("consent-cancel")
                Spacer()
                Button(job.anywayTitle) {
                    Task { await store.confirm() }
                }
                .disabled(!ConsentRules.canConfirm(typed: typed, phrase: phrase, model: job.repo, waited: waited))
                .accessibilityIdentifier("consent-confirm")
            }
        }
        .buttonStyle(.bordered)
        .hazardFrame(width: 560)
        .task {
            try? await Task.sleep(for: ConsentRules.wait)
            waited = true
        }
    }
}

private struct ConsentFailedSheet: View {
    let message: String

    @Environment(OverrideStore.self) private var store

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Label("Nothing was agreed to", systemImage: "exclamationmark.triangle")
                .font(.title3.bold())
            Text(verbatim: message)
                .fixedSize(horizontal: false, vertical: true)
            HStack {
                Spacer()
                Button("Close") {
                    store.cancel()
                }
                .keyboardShortcut(.cancelAction)
                .accessibilityIdentifier("consent-close")
            }
        }
        .buttonStyle(.bordered)
        .padding(24)
        .frame(width: 460)
    }
}
