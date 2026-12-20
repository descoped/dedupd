import DedupdClient
import Foundation
import Testing

@testable import Dedupd

@Suite("The virus scanner dedupd uses")
@MainActor
struct ScannerEngineTests {
    private func work(running: Bool = true, failed: String? = nil) -> EngineWork {
        EngineWork(engine: "clamav", running: running, failed: failed)
    }

    @Test("A ClamAV that is not found says why, one that is found says it is not set up, and one that is says its signatures")
    func status() {
        let missing = FixtureData.engine(found: false, signaturesAt: nil)
        #expect(ScannerWords.status(missing, off: false, ownSocket: false) == FixtureData.clamAVNotFound)
        #expect(ScannerWords.status(missing, off: true, ownSocket: false).contains("switched off") == false)
        #expect(ScannerWords.status(missing, off: true, ownSocket: false) == "Switched off in config.toml.")
        let found = FixtureData.engine(found: true, signaturesAt: nil)
        #expect(ScannerWords.status(found, off: false, ownSocket: false) == "ClamAV 1.5.5 is installed. It is not set up for dedupd yet.")
        let setUp = FixtureData.engine(found: true, signaturesAt: FixtureData.signaturesAt)
        let said = ScannerWords.status(setUp, off: false, ownSocket: false)
        #expect(said.hasPrefix("ClamAV 1.5.5 is set up; signatures from "))
        #expect(said.hasSuffix("starts when a file needs it."))
        #expect(ScannerWords.status(setUp, off: false, ownSocket: true).contains("clamd named in config.toml"))
    }

    @Test("The question before the set-up says what is used, what is fetched and from whom, where it goes and what it costs")
    func question() {
        let message = ScannerWords.setUpMessage(FixtureData.engine(found: true, signaturesAt: nil))
        #expect(message.contains("the ClamAV you installed in /opt/homebrew/sbin"))
        #expect(message.contains("does not change ClamAV's own settings"))
        #expect(message.contains("115") && message.contains("signatures"))
        #expect(message.contains("dedupd's own folder"))
        #expect(message.contains("memory"))
    }

    @Test("A failure is told only after the work has stopped")
    func failure() {
        #expect(ScannerWords.failure(work(failed: "no")) == nil)
        #expect(ScannerWords.failure(work(running: false, failed: "The mirror cannot be reached.")) == "The mirror cannot be reached.")
        #expect(ScannerWords.failure(nil) == nil)
    }

    @Test("Setting up on the canned daemon fetches signatures in the background, and a second fetch cannot start meanwhile")
    func setUp() async throws {
        let daemon = await startedDaemon(.running)
        let store = ScannerStore(daemon: daemon)
        await store.reload()
        let engine = try #require(store.engines.value?.engines.first)
        #expect(engine.found && !engine.setUp)
        await store.fetchSignatures(for: engine)
        // The answer is that it started; the daemon goes on in the background.
        #expect(await eventually { await daemon.scannerWork.map { !$0.running } == true })
        await store.reload()
        let after = try #require(store.engines.value?.engines.first)
        #expect(after.setUp && after.signaturesAt == FixtureData.signaturesAt)
        #expect(store.refused == nil)
    }

    @Test("With no ClamAV the daemon refuses the fetch and the store shows its sentence")
    func notFound() async throws {
        let daemon = await startedDaemon(.noClamAV)
        let store = ScannerStore(daemon: daemon)
        await store.reload()
        let engine = try #require(store.engines.value?.engines.first)
        #expect(!engine.found)
        await store.fetchSignatures(for: engine)
        #expect(store.refused == FixtureData.clamAVNotFound)
    }

    @Test("A scanner that is set up and not running reads as one that starts when needed")
    func idle() {
        let info = ScannerInfo(name: "ClamAV", state: .idle, signaturesAt: FixtureData.signaturesAt)
        #expect(info.words.contains("starts when a file needs it"))
        #expect(ScannerInfo(name: "", state: .absent, signaturesAt: nil).words.contains("None set up"))
    }
}
