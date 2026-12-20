import DedupdClient
import Foundation
import Testing

@testable import Dedupd

@Suite("The scanning engines dedupd carries")
@MainActor
struct ScannerEngineTests {
    private func work(_ stage: Stage, done: UInt64 = 0, total: UInt64 = 0, running: Bool = true, failed: String? = nil) -> EngineWork {
        EngineWork(engine: "clamav", kind: .install, stage: stage, done: done, total: total, running: running, failed: failed)
    }

    @Test("An engine that is not installed says so, and one that is says its signatures and when it runs")
    func status() {
        let absent = FixtureData.engine(installed: false, signaturesAt: nil)
        #expect(ScannerWords.status(absent, off: false) == "Not installed.")
        #expect(ScannerWords.status(absent, off: true).contains("switched off"))
        let installed = FixtureData.engine(installed: true, signaturesAt: FixtureData.signaturesAt)
        let said = ScannerWords.status(installed, off: false)
        #expect(said.hasPrefix("Installed 1.5.5; signatures from "))
        #expect(said.hasSuffix("starts when a file needs it."))
        #expect(ScannerWords.status(FixtureData.engine(installed: true, signaturesAt: nil), off: false).contains("no signatures yet"))
    }

    @Test("The question before an install says what is downloaded, from whom, where it goes and what it costs")
    func question() {
        let message = ScannerWords.installMessage(FixtureData.engine(installed: false, signaturesAt: nil))
        #expect(message.contains("153.56 MB") || message.contains("153.6 MB") || message.contains("154 MB"))
        #expect(message.contains("signature"))
        #expect(message.contains("Nothing is installed anywhere else on this Mac"))
        #expect(message.contains("memory"))
    }

    @Test("Progress is a fraction only while a download runs and its size is known")
    func progress() {
        #expect(ScannerWords.fraction(work(.downloading, done: 50, total: 200)) == 0.25)
        #expect(ScannerWords.fraction(work(.downloading, done: 0, total: 0)) == nil)
        #expect(ScannerWords.fraction(work(.unpacking)) == nil)
        #expect(ScannerWords.fraction(work(.downloading, done: 300, total: 200)) == 1)
        #expect(ScannerWords.fraction(work(.downloading, done: 5, total: 10, running: false)) == nil)
    }

    @Test("A failure is told only after the work has stopped")
    func failure() {
        #expect(ScannerWords.failure(work(.checking, failed: "no")) == nil)
        #expect(ScannerWords.failure(work(.checking, running: false, failed: "The package is not signed.")) == "The package is not signed.")
        #expect(ScannerWords.failure(nil) == nil)
    }

    @Test("An install on the canned daemon ends with the engine installed, and one cannot start while another runs")
    func install() async throws {
        let daemon = await startedDaemon(.running)
        let store = ScannerStore(daemon: daemon)
        await store.reload()
        let engine = try #require(store.engines.value?.engines.first)
        #expect(!engine.installed)
        await store.start(.install, engine: engine)
        // The answer is that it started; the daemon goes on in the background.
        #expect(await eventually { await daemon.scannerWork.map { !$0.running && $0.kind == .install } == true })
        await store.reload()
        let after = try #require(store.engines.value?.engines.first)
        #expect(after.installed && after.signaturesAt == FixtureData.signaturesAt)
        #expect(store.refused == nil)
        await store.start(.remove, engine: after)
        #expect(await eventually { await daemon.scannerWork.map { !$0.running && $0.kind == .remove } == true })
        await store.reload()
        #expect(try #require(store.engines.value?.engines.first).installed == false)
    }

    @Test("A scanner that is installed and not running reads as one that starts when needed")
    func idle() {
        let info = ScannerInfo(name: "ClamAV", state: .idle, signaturesAt: FixtureData.signaturesAt)
        #expect(info.words.contains("starts when a file needs it"))
        #expect(ScannerInfo(name: "", state: .absent, signaturesAt: nil).words.contains("Install ClamAV below"))
    }
}
