import Foundation
import Testing

@testable import Dedupd

@Suite("One app at a time")
@MainActor
struct SingleInstanceTests {
    @Test("A second app is refused while the first one runs, and let in after it")
    func oneAtATime() throws {
        let folder = FileManager.default.temporaryDirectory.appending(path: "dedupd-one-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: folder) }
        let file = folder.appending(path: "running.lock")
        var first: SingleInstance? = SingleInstance(file: file)
        let second = SingleInstance(file: file)
        #expect(first?.claim() == true)
        #expect(first?.claim() == true, "asking again changes nothing")
        #expect(!second.claim())
        #expect(second.holder == getpid(), "the second knows whom to hand over to")
        first = nil
        #expect(second.claim(), "a file left behind does not keep the app out")
    }

    @Test("An app that cannot make its lock file starts all the same")
    func noFile() {
        #expect(SingleInstance(file: URL(filePath: "/dev/null/running.lock")).claim())
    }

    @Test("Canned runs, trials and the tests' host may be beside the app that runs")
    func besideAnother() {
        #expect(!LaunchOptions(arguments: ["Dedupd", "-mainWindow", "YES"]).mayRunBesideAnother)
        #expect(LaunchOptions(arguments: ["Dedupd", "-uiTestFixture", "running"]).mayRunBesideAnother)
        #expect(LaunchOptions(arguments: ["Dedupd", "-daemonAddress", "127.0.0.1:9000"]).mayRunBesideAnother)
        #expect(LaunchOptions(environment: ["XCTestConfigurationFilePath": "x"]).mayRunBesideAnother)
    }
}
