import DedupdClient
import Foundation
import Testing

@testable import Dedupd

@Suite("What the app says about a job's safety check")
struct CheckingDisplayTests {
    @Test("A job that is being checked says what it looks at; a finished one says how the check came out")
    func checking() throws {
        var checking = job(1, .checking)
        checking.detail = "Checking the stored files: their layout and, with the virus scanner, the files that can hold code"
        #expect(checking.state.title == "Checking" && checking.state.isActive)
        #expect(checking.statusText == checking.detail, "the daemon's sentence is what the row says")
        #expect(jobActions(state: .checking) == [.pause, .cancel])

        let done = job(2, .done)
        #expect(done.checkSummary == "checked: no findings")
        var scanned = done
        scanned.checkedAfter?.scanFiles = 2
        #expect(scanned.checkSummary == "checked: no findings", "no scanner is there: nothing is said of one")
        scanned.checkedAfter?.scanner = .ready
        #expect(scanned.checkSummary == "checked with the virus scanner: no findings")
        var noted = done
        noted.findings = [try #require(FixtureData.refusedDownload.findings.first)]
        #expect(noted.checkSummary == "checked: 1 finding to read")
        var unrecorded = done
        unrecorded.checkedAfter = nil
        #expect(unrecorded.checkSummary == nil)
        #expect(unrecorded.statusText == "Activated in Bionic and Ollama")
    }
}
