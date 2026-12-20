import DedupdClient
import Foundation
import Observation

/// The virus scanner: whether ClamAV is on this Mac, whether dedupd has set
/// it up, and fetching its signatures (the first time sets it up). What is
/// being done comes from the daemon's event stream
/// (`DaemonStore.scannerWork`), so it is the daemon's and survives the
/// window closing.
@MainActor
@Observable
final class ScannerStore {
    private(set) var engines: Loaded<ScannerEngines> = .idle
    /// A request the daemon refused, in a sentence; shown until the next one.
    private(set) var refused: String?

    @ObservationIgnored private let daemon: DaemonStore
    @ObservationIgnored private var generation = 0

    init(daemon: DaemonStore) {
        self.daemon = daemon
        daemon.whenAddressChanges { [weak self] in
            self?.generation += 1
            self?.engines = .idle
            self?.refused = nil
        }
    }

    /// What is being done to an engine, or was done last: the event
    /// stream's, else what the last answer said.
    var work: EngineWork? {
        daemon.scannerWork ?? engines.value?.work
    }

    func reload() async {
        guard daemon.isRunning else {
            engines = .idle
            return
        }
        generation += 1
        let mine = generation
        let found: Loaded<ScannerEngines>
        do {
            found = .ready(try await daemon.client.scannerEngines(at: daemon.address))
        } catch {
            found = .failed(describe(error))
        }
        // An answer to an older request does not replace a newer one.
        guard mine == generation else {
            return
        }
        engines = found
    }

    /// Fetch signatures with the owner's `freshclam`.
    func fetchSignatures(for engine: ScannerEngine) async {
        refused = nil
        do {
            try await daemon.client.scannerUpdate(engine: engine.id, at: daemon.address)
        } catch {
            refused = describe(error)
        }
        await reload()
    }
}
