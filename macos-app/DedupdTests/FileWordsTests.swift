import DedupdClient
import Foundation
import Testing

@testable import Dedupd

@Suite("What the file lists say about where a file is")
struct FileWordsTests {
    private func file(stored: Bool, archived: Bool, apps: [ModelApp] = []) -> RevisionFile {
        RevisionFile(
            path: "model.gguf", size: 10, sha256: nil, gitOid: "", lfs: true, stored: stored, archived: archived,
            apps: apps
        )
    }

    @Test("A file of the repository is stored, large or small")
    func repositoryNotes() {
        #expect(FileWords.repositoryNote(stored: true, lfs: true) == "stored on this Mac")
        #expect(FileWords.repositoryNote(stored: true, lfs: false) == "stored on this Mac")
        #expect(FileWords.repositoryNote(stored: false, lfs: true) == "large file")
        #expect(FileWords.repositoryNote(stored: false, lfs: false) == "small file")
    }

    @Test("The symbol names this Mac before an archive disk and an archive disk before the provider")
    func symbols() {
        #expect(FileWords.symbol(stored: true, archived: true) == "internaldrive")
        #expect(FileWords.symbol(stored: false, archived: true) == "externaldrive")
        #expect(FileWords.symbol(stored: false, archived: false) == "icloud")
    }

    @Test("The check mark says what is stored when no app is chosen, and that every chosen app has it otherwise")
    func storedHelp() {
        #expect(FileWords.storedHelp(noneChosen: true, variantStored: true) == "Stored on this Mac")
        #expect(FileWords.storedHelp(noneChosen: true, variantStored: false) == "Its weights are stored on this Mac")
        #expect(FileWords.storedHelp(noneChosen: false, variantStored: true) == "On this Mac, in every app chosen above")
    }

    @Test("A file's note says where it is and which apps have it")
    func revisionNotes() {
        #expect(file(stored: true, archived: true).note(FixtureData.sources) == "stored")
        #expect(file(stored: false, archived: true).note(FixtureData.sources) == "in an archive only")
        #expect(file(stored: false, archived: false).note(FixtureData.sources) == "not downloaded")
        #expect(file(stored: true, archived: false, apps: [.ollama]).note(FixtureData.sources) == "stored · in Ollama")
    }

    @Test("The time of the last update check is worded as such")
    func lastChecked() {
        #expect(UpdateWords.lastChecked(Date(timeIntervalSinceNow: -3600)).hasPrefix("Last checked "))
    }
}
