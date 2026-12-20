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

    /// An install goes through its stages and ends installed; an update
    /// brings the signatures to the canned date; a removal empties it.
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
        let steps: [(Stage, UInt64)] = switch action {
        case .install: [(.downloading, 40), (.downloading, 100), (.checking, 0), (.unpacking, 0), (.preparing, 0), (.signatures, 0)]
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
