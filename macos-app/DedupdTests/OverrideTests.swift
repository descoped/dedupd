import DedupdClient
import Foundation
import Testing

@testable import Dedupd

@Suite("Agreeing to a model the safety check forbids")
@MainActor
struct OverrideTests {
    private let model = "example/Tiny-Chat-GGUF"

    @Test("The two sheets' buttons stay off until the box is ticked, the name typed and the wait is over")
    func rules() {
        #expect(!ConsentRules.canContinue(ticked: false, waited: true))
        #expect(!ConsentRules.canContinue(ticked: true, waited: false))
        #expect(ConsentRules.canContinue(ticked: true, waited: true))
        let said = ConsentRules.phrase
        #expect(!ConsentRules.canConfirm(typed: "", phrase: said, model: model, waited: true))
        #expect(!ConsentRules.canConfirm(typed: "example/tiny-chat-gguf", phrase: said, model: model, waited: true))
        #expect(!ConsentRules.canConfirm(typed: model, phrase: "", model: model, waited: true))
        #expect(!ConsentRules.canConfirm(typed: model, phrase: said.lowercased(), model: model, waited: true))
        #expect(!ConsentRules.canConfirm(typed: model, phrase: said, model: model, waited: false))
        #expect(ConsentRules.canConfirm(typed: " \(model)\n", phrase: said, model: model, waited: true))
        #expect(ConsentRules.wait == .seconds(5))
    }

    @Test("A download that was refused offers the way, and a clean one does not")
    func offered() {
        #expect(FixtureData.refusedDownload.overridable)
        #expect(FixtureData.refusedDownload.anywayTitle == "Download Anyway…")
        #expect(FixtureData.refusedDownload.consentEffect(FixtureData.sources).hasSuffix("a separate step with its own confirmation."))
        #expect(FixtureData.jobs.allSatisfy { !$0.overridable })
    }

    @Test("The key is enrolled the first time, and the owner's two steps lead to a stored model in no app")
    func agreed() async throws {
        let daemon = await startedDaemon(.refusedDownload)
        let store = OverrideStore(daemon: daemon, signer: FixtureSigner())
        let job = try #require(daemon.jobs.first)
        store.begin(job)
        #expect(await eventually { await store.flow?.stage == .review })
        #expect(store.flow?.request?.findings.first?.kind == .bytesAfterTensors)
        // Going on from the first sheet only moves to the second.
        store.goToName()
        #expect(store.flow?.stage == .typeName)
        await store.confirm()
        #expect(store.flow == nil)
        #expect(await eventually { await daemon.jobs.first?.overridden == true })
        let done = try #require(daemon.jobs.first)
        #expect(done.state == .done)
        #expect(done.apps.isEmpty)
        #expect(!done.overridable)
        let key = try await daemon.client.overrideKey(at: daemon.address)
        #expect(key.enrolled)
    }

    @Test("A refusal at the system's dialog agrees to nothing")
    func notAuthenticated() async throws {
        let daemon = await startedDaemon(.refusedDownload)
        var signer = FixtureSigner()
        signer.refuses = true
        let store = OverrideStore(daemon: daemon, signer: signer)
        store.begin(try #require(daemon.jobs.first))
        #expect(await eventually { await store.flow?.stage == .review })
        store.goToName()
        await store.confirm()
        #expect(store.flow?.stage == .failed(OverrideSignerError.notAuthenticated.message))
        #expect(daemon.jobs.first?.state == .needsAttention)
        #expect(daemon.jobs.first?.overridden == false)
    }

    @Test("Another key than the daemon's is told, and nothing goes on")
    func otherKey() async throws {
        let daemon = await startedDaemon(.refusedDownload)
        let first = OverrideStore(daemon: daemon, signer: FixtureSigner())
        let job = try #require(daemon.jobs.first)
        first.begin(job)
        #expect(await eventually { await first.flow?.stage == .review })
        first.cancel()
        let second = OverrideStore(daemon: daemon, signer: FixtureSigner())
        second.begin(job)
        #expect(await eventually {
            if case .failed = await second.flow?.stage { true } else { false }
        })
    }

    @Test("The canned daemon refuses a signature that is not the key's, as the real one does")
    func cannedDaemonChecks() async throws {
        let client = FixtureDaemonClient(scenario: .refusedDownload)
        let owner = FixtureSigner()
        let stranger = FixtureSigner()
        _ = try await client.enrollOverrideKey(EnrollKey(publicKey: try await owner.publicKey(), signature: nil), at: "a")
        let request = try await client.consentRequest(9, at: "a")
        let forged = try await stranger.sign(request.message, reason: "")
        await #expect(throws: ClientError.self) {
            try await client.consentGive(9, ConsentGiven(id: request.id, signature: forged), at: "a")
        }
        // The request is spent, and the job still waits.
        let again = try await client.consentRequest(9, at: "a")
        let right = try await owner.sign(again.message, reason: "")
        try await client.consentGive(9, ConsentGiven(id: again.id, signature: right), at: "a")
        #expect(await client.jobs.first?.state == .done)
        await #expect(throws: ClientError.self) {
            try await client.consentGive(9, ConsentGiven(id: again.id, signature: right), at: "a")
        }
    }

    @Test("An activation that has to download first is worded as the activation that is signed")
    func activationListedAsDownload() async throws {
        var job = FixtureData.refusedDownload
        job.kind = .download
        job.asked = .activation
        #expect(!job.isActivation)
        #expect(job.anywayTitle == "Activate Anyway…")
        let effect = job.consentEffect(FixtureData.sources)
        #expect(effect == "If you go on, dedupd downloads the files it does not have and puts this model into Ollama.")
        #expect(consentReason(for: job).hasPrefix("activate "))
    }

    @Test("Only a request for what the sheets show is signed")
    func requestForAnotherThing() async throws {
        let client = FixtureDaemonClient(scenario: .refusedDownload)
        let owner = FixtureSigner()
        _ = try await client.enrollOverrideKey(EnrollKey(publicKey: try await owner.publicKey(), signature: nil), at: "a")
        let job = FixtureData.refusedDownload
        let request = try await client.consentRequest(job.id, at: "a")
        #expect(job.isWhat(request))
        var asked = job
        asked.asked = .activation
        #expect(!asked.isWhat(request))
        var action = request
        action.message = request.message.replacingOccurrences(of: "\ndownload\n", with: "\nactivation\n")
        #expect(!job.isWhat(action))
        var repo = request
        repo.repo = "example/Other"
        #expect(!job.isWhat(repo))
    }

    @Test("What changed while the sheets were open is told, and nothing is signed")
    func changedMeanwhile() async throws {
        let daemon = await startedDaemon(.refusedDownload)
        let client = try #require(daemon.client as? FixtureDaemonClient)
        let store = OverrideStore(daemon: daemon, signer: FixtureSigner())
        store.begin(try #require(daemon.jobs.first))
        #expect(await eventually { await store.flow?.stage == .review })
        store.goToName()
        await client.moveJobs(to: String(repeating: "b", count: 40))
        await store.confirm()
        #expect(store.flow?.stage == .failed(consentMessage(ConsentProblem.changed)))
        #expect(daemon.jobs.first?.overridden == false)
        #expect(consentMessage(ConsentProblem.changed).hasPrefix("This has changed since you opened this"))
    }

    @Test("The button's help says what it does")
    func help() {
        var job = FixtureData.refusedDownload
        #expect(job.anywayHelp.hasPrefix("Download anyway: agree, with your login password"))
        job.asked = .activation
        #expect(job.anywayHelp.hasPrefix("Activate anyway:"))
    }
}
