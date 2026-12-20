import DedupdClient
import SwiftUI

/// The scanning engines dedupd carries for itself: install one, keep its
/// signatures new, remove it. Everything it needs is in dedupd's own folder.
struct ScannerCard: View {
    @Environment(ScannerStore.self) private var scanner
    @Environment(DaemonStore.self) private var daemon
    @State private var installing: ScannerEngine?
    @State private var removing: ScannerEngine?

    var body: some View {
        Card(
            title: "Virus scanner",
            note: "dedupd carries its own scanner, kept in its own folder, and runs it only while it is needed. "
                + "Nothing is installed anywhere else on this Mac."
        ) {
            switch scanner.engines {
            case let .ready(answer):
                ForEach(answer.engines, id: \.id) { engine in
                    EngineRow(
                        engine: engine, off: answer.off, work: scanner.work,
                        install: { installing = engine }, remove: { removing = engine }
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
            "Install \(installing?.name ?? "the scanner")?",
            isPresented: Binding(get: { installing != nil }, set: { if !$0 { installing = nil } }),
            presenting: installing
        ) { engine in
            Button("Install \(engine.name)") {
                Task { await scanner.start(.install, engine: engine) }
            }
            .accessibilityIdentifier("confirm-install-scanner")
        } message: { engine in
            Text(verbatim: ScannerWords.installMessage(engine))
        }
        .confirmationDialog(
            "Remove \(removing?.name ?? "the scanner")?",
            isPresented: Binding(get: { removing != nil }, set: { if !$0 { removing = nil } }),
            presenting: removing
        ) { engine in
            Button("Remove", role: .destructive) {
                Task { await scanner.start(.remove, engine: engine) }
            }
        } message: { engine in
            Text(verbatim: ScannerWords.removeMessage(engine))
        }
    }
}

private struct EngineRow: View {
    @Environment(ScannerStore.self) private var scanner
    let engine: ScannerEngine
    let off: Bool
    let work: EngineWork?
    let install: () -> Void
    let remove: () -> Void

    /// What runs now, for this engine.
    private var running: EngineWork? {
        guard let work, work.running, work.engine == engine.id else {
            return nil
        }
        return work
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .firstTextBaseline) {
                Text(verbatim: "\(engine.name) \(engine.version)").font(.title3.weight(.medium))
                Spacer()
                buttons
            }
            Text(verbatim: engine.about).foregroundStyle(.secondary).font(.callout)
                .fixedSize(horizontal: false, vertical: true)
            if let running {
                VStack(alignment: .leading, spacing: 4) {
                    if let fraction = ScannerWords.fraction(running) {
                        ProgressView(value: fraction)
                    } else {
                        ProgressView().progressViewStyle(.linear)
                    }
                    Text(verbatim: ScannerWords.work(running, engineName: engine.name)).font(.callout)
                        .accessibilityIdentifier("scanner-work")
                }
            } else {
                Text(verbatim: ScannerWords.status(engine, off: off)).accessibilityIdentifier("scanner-status")
                if let failed = ScannerWords.failure(work), work?.engine == engine.id {
                    Text(verbatim: failed).foregroundStyle(.red).font(.callout)
                        .fixedSize(horizontal: false, vertical: true)
                        .accessibilityIdentifier("scanner-failed")
                }
            }
        }
    }

    @ViewBuilder private var buttons: some View {
        if engine.available, running == nil {
            if engine.installed {
                Button("Update Signatures") {
                    Task { await scanner.start(.update, engine: engine) }
                }
                .accessibilityIdentifier("update-scanner")
                Button("Remove…", role: .destructive, action: remove)
                    .accessibilityIdentifier("remove-scanner")
            } else {
                Button("Install \(engine.name)…", action: install)
                    .accessibilityIdentifier("install-scanner")
            }
        }
    }
}
