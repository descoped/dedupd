import DedupdClient
import SwiftUI

/// The virus scanner: the ClamAV the owner installed, set up for dedupd with
/// settings and signatures in dedupd's own folder. dedupd installs nothing.
struct ScannerCard: View {
    @Environment(ScannerStore.self) private var scanner
    @Environment(DaemonStore.self) private var daemon
    @State private var settingUp: ScannerEngine?

    var body: some View {
        Card(
            title: "Virus scanner",
            note: "dedupd can have ClamAV check downloaded code. It uses the ClamAV you installed, with settings and "
                + "signatures of its own in dedupd's folder. It starts only when a file is to be scanned and stops by itself "
                + "after ten idle minutes. Only the daily fetch of new signatures runs without a scan."
        ) {
            switch scanner.engines {
            case let .ready(answer):
                ForEach(answer.engines, id: \.id) { engine in
                    EngineRow(
                        engine: engine, off: answer.off, ownSocket: answer.ownSocket, work: scanner.work,
                        check: { Task { await scanner.reload() } }, setUp: { settingUp = engine }
                    )
                }
                if let refused = scanner.refused {
                    Text(verbatim: refused).foregroundStyle(.red).font(.callout).fixedSize(horizontal: false, vertical: true)
                }
            case let .failed(why):
                Text(verbatim: why).foregroundStyle(.red)
            case .idle, .loading:
                ProgressView().controlSize(.small)
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("scanner-card")
        .task(id: daemon.revision) { await scanner.reload() }
        .task(id: scanner.work?.running) { await scanner.reload() }
        .confirmationDialog(
            "Set up \(settingUp?.name ?? "the scanner") for dedupd?",
            isPresented: Binding(get: { settingUp != nil }, set: { if !$0 { settingUp = nil } }),
            presenting: settingUp
        ) { engine in
            Button("Fetch Signatures") {
                Task { await scanner.fetchSignatures(for: engine) }
            }
            .accessibilityIdentifier("confirm-set-up-scanner")
        } message: { engine in
            Text(verbatim: ScannerWords.setUpMessage(engine))
        }
    }
}

private struct EngineRow: View {
    @Environment(ScannerStore.self) private var scanner
    let engine: ScannerEngine
    let off: Bool
    let ownSocket: Bool
    let work: EngineWork?
    let check: () -> Void
    let setUp: () -> Void

    /// What runs now, for this scanner.
    private var running: EngineWork? {
        guard let work, work.running, work.engine == engine.id else {
            return nil
        }
        return work
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .firstTextBaseline) {
                Text(verbatim: engine.name).font(.title3.weight(.medium))
                Spacer()
                buttons
            }
            Text(verbatim: engine.about).foregroundStyle(.secondary).font(.callout)
                .fixedSize(horizontal: false, vertical: true)
            if running != nil {
                VStack(alignment: .leading, spacing: 4) {
                    ProgressView().progressViewStyle(.linear)
                    Text(verbatim: ScannerWords.work(engineName: engine.name)).font(.callout)
                        .accessibilityIdentifier("scanner-work")
                }
            } else {
                Text(verbatim: ScannerWords.status(engine, off: off, ownSocket: ownSocket))
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("scanner-status")
                if let failed = ScannerWords.failure(work), work?.engine == engine.id {
                    Text(verbatim: failed).foregroundStyle(.red).font(.callout)
                        .fixedSize(horizontal: false, vertical: true)
                        .accessibilityIdentifier("scanner-failed")
                }
            }
        }
    }

    @ViewBuilder private var buttons: some View {
        if !ownSocket, running == nil {
            if !engine.found {
                Button("Check Again", action: check)
                    .accessibilityIdentifier("check-scanner")
            } else if !engine.setUp {
                Button("Set Up…", action: setUp)
                    .accessibilityIdentifier("set-up-scanner")
            } else {
                Button("Update Signatures") {
                    Task { await scanner.fetchSignatures(for: engine) }
                }
                .accessibilityIdentifier("update-scanner")
            }
        }
    }
}
