import DedupdClient
import Foundation

extension FixtureDaemonClient {
    func scannerEngines(at address: String) async throws -> ScannerEngines {
        try await answering(address)
        return ScannerEngines(
            off: false,
            engines: [FixtureData.engine(installed: scannerInstalled, signaturesAt: scannerSignatures)],
            work: scannerWorkNow
        )
    }

    /// What the status says of the scanner: nothing before an engine is
    /// installed, then that it starts when a file needs it.
    var scannerInfo: ScannerInfo {
        scannerInstalled
            ? ScannerInfo(name: "ClamAV", state: .idle, signaturesAt: scannerSignatures)
            : ScannerInfo(name: "", state: .absent, signaturesAt: nil)
    }

    /// Start an install, an update or a removal, as the daemon does: the
    /// answer is that it started, and the stages follow in the event stream.
    func scannerWork(_ action: ScannerAction, engine: String, at address: String) async throws {
        try await answering(address)
        guard engine == "clamav" else {
            throw ClientError.Failed(message: "there is no scanning engine called \(engine)")
        }
        guard scannerWorkNow?.running != true else {
            throw ClientError.Failed(
                message: "dedupd is already working on a scanning engine; try again when that has finished"
            )
        }
        let kind: WorkKind = switch action {
        case .install: .install
        case .update: .update
        case .remove: .remove
        }
        scannerWorkNow = EngineWork(
            engine: engine, kind: kind, stage: action == .update ? .signatures : .downloading, done: 0, total: 0,
            running: true, failed: nil
        )
        changed()
        Task { await self.runScannerStages(action, kind: kind, engine: engine) }
    }

    /// The stages of the work in the background, ending installed, updated
    /// or removed.
    private func runScannerStages(_ action: ScannerAction, kind: WorkKind, engine: String) async {
        let steps: [(Stage, UInt64)] = switch action {
        case .install:
            [(.downloading, 40), (.downloading, 100), (.checking, 0), (.unpacking, 0), (.preparing, 0), (.signatures, 0)]
        case .update: [(.signatures, 0)]
        case .remove: [(.preparing, 0)]
        }
        for (stage, percent) in steps {
            let total: UInt64 = stage == .downloading ? 153_556_707 : 0
            scannerWorkNow = EngineWork(
                engine: engine, kind: kind, stage: stage, done: total / 100 * percent, total: total, running: true, failed: nil
            )
            changed()
            try? await Task.sleep(for: .milliseconds(120))
        }
        switch action {
        case .install, .update:
            scannerInstalled = true
            scannerSignatures = FixtureData.signaturesAt
        case .remove:
            scannerInstalled = false
            scannerSignatures = nil
        }
        scannerWorkNow = EngineWork(
            engine: engine, kind: kind, stage: steps[steps.count - 1].0, done: 0, total: 0, running: false, failed: nil
        )
        changed()
    }
}
