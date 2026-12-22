import DedupdClient
import Foundation
import Testing

@testable import Dedupd

@Suite("What a look at the files says")
struct SafetyWordsTests {
    private func check(
        files: UInt32 = 4, findings: UInt32 = 0, scanFiles: UInt32 = 0, scanMissed: UInt32 = 0,
        scanner: ScannerState = .absent,
        hub: HubScan = .notAsked
    ) -> SafetyCheck {
        SafetyCheck(
            at: 1, files: files, findings: findings, scanFiles: scanFiles, scanMissed: scanMissed,
            scanner: scanner, signaturesAt: nil, hub: hub
        )
    }

    @Test("Each look names the stage, the files and the findings")
    func headline() {
        #expect(check().headline(.before) == "Before the download: 4 files judged by name and header, no findings.")
        #expect(check(files: 1, findings: 1).headline(.after) == "After the download: 1 file judged by name and header, 1 finding.")
        #expect(check(findings: 3).headline(.after).hasSuffix("3 findings."))
    }

    @Test("A file the scanner did not look at is said, and never that there was none to look at")
    func missed() {
        let none = check(scanMissed: 1, scanner: .ready).asked(.after)
        #expect(none == ["1 file that can hold code was not scanned, or not in full."])
        let some = check(scanFiles: 2, scanMissed: 3, scanner: .ready).asked(.after)
        #expect(some.count == 2 && some[1].hasPrefix("3 files that can hold code were not scanned"))
    }

    @Test("Nothing is said about a scanner that is not there, or about a Hub that was not asked")
    func silence() {
        #expect(check().asked(.before).isEmpty)
        #expect(check(scanner: .off).asked(.after).isEmpty)
    }

    @Test("What Hugging Face says is told as its word, and an unfinished scan as unscanned")
    func hub() {
        #expect(check(hub: .clean).asked(.after) == ["Hugging Face's own scan lists no issue with these files."])
        #expect(check(hub: .notScanned).asked(.after) == ["Hugging Face has not finished scanning this revision."])
        #expect(check(hub: .flagged).asked(.after).first?.contains("lists issues") == true)
        #expect(check(hub: .unavailable).asked(.after) == ["Hugging Face's scan result could not be read."])
    }

    @Test("The virus scanner's part depends on what was stored when it looked")
    func scanner() {
        let before = check(scanner: .ready).asked(.before)
        #expect(before == ["Nothing was stored yet for the virus scanner on this Mac to look at."])
        let none = check(scanner: .ready).asked(.after)
        #expect(none == ["No file of this download can hold code, so none went to the virus scanner on this Mac."])
        let some = check(scanFiles: 2, scanner: .stale).asked(.after)
        #expect(some.first == "The virus scanner on this Mac scanned 2 files that can hold code.")
        #expect(some.last == "Its signatures are more than a week old.")
    }

    @Test("The Hub's own findings are worded and the Hub's unsafe is forbidden")
    func hubFindings() {
        let unsafe = Finding(level: .forbidden, kind: .hubUnsafe, file: "m.gguf", amount: 0, name: "")
        #expect(unsafe.words == "Hugging Face's own scan lists m.gguf as unsafe.")
        #expect(unsafe.isForbidden)
        let failed = Finding(level: .caution, kind: .scanFailed, file: "m.bin", amount: 0, name: "")
        #expect(failed.words == "m.bin was not scanned: the virus scanner gave no answer.")
        let skipped = Finding(level: .caution, kind: .scanSkipped, file: "m.bin", amount: 0, name: "")
        #expect(skipped.words.contains("was not scanned in full"))
    }
}
