import DedupdClient
import Foundation

extension FixtureDaemonClient {
    func scannerEngines(at address: String) async throws -> ScannerEngines {
        try await answering(address)
        return ScannerEngines(
            off: false, ownSocket: false,
            engines: [FixtureData.engine(found: scannerFound, signaturesAt: scannerSignatures)],
            work: scannerWorkNow
        )
    }

    /// What the status says of the scanner: nothing before it is set up,
    /// then that it starts when a file needs it.
    var scannerInfo: ScannerInfo {
        scannerSignatures != nil
            ? ScannerInfo(name: "ClamAV", state: .idle, signaturesAt: scannerSignatures)
            : ScannerInfo(name: "", state: .absent, signaturesAt: nil)
    }

    /// Start fetching signatures, as the daemon does: the answer is that it
    /// started, and the end follows in the event stream.
    func scannerUpdate(engine: String, at address: String) async throws {
        try await answering(address)
        guard engine == "clamav" else {
            throw ClientError.Failed(message: "there is no scanner called \(engine)")
        }
        guard scannerFound else {
            throw ClientError.Failed(message: FixtureData.clamAVNotFound)
        }
        guard scannerWorkNow?.running != true else {
            throw ClientError.Failed(
                message: "dedupd is already fetching signatures; try again when that has finished"
            )
        }
        scannerWorkNow = EngineWork(engine: engine, running: true, failed: nil)
        changed()
        Task { await self.finishFetchingSignatures(engine: engine) }
    }

    /// The fetch in the background, ending with signatures.
    private func finishFetchingSignatures(engine: String) async {
        try? await Task.sleep(for: .milliseconds(250))
        scannerSignatures = FixtureData.signaturesAt
        scannerWorkNow = EngineWork(engine: engine, running: false, failed: nil)
        changed()
    }
}
