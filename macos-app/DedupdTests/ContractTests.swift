import DedupdClient
import Foundation
import Testing

@testable import Dedupd

/// The whole path the app depends on: the daemon's answers, as the Rust
/// integration suite recorded them (`just fixtures`), read by the Rust client
/// linked into the app and handed to Swift.
///
/// A change to the control API that the app cannot read fails here.
@Suite("The app reads what the daemon sends")
struct ContractTests {
    /// A home that holds no token file, so a stand-in daemon is sent none.
    static let noHome = "/nonexistent/dedupd-home"

    private final class Marker {}

    private static func recorded(_ name: String) throws -> Data {
        let bundle = Bundle(for: Marker.self)
        let url = try #require(
            bundle.url(forResource: name, withExtension: "json", subdirectory: "control"),
            "the recorded answer \(name).json is not in the test bundle"
        )
        return try Data(contentsOf: url)
    }

    /// Run a blocking call of the Rust client off the test's own thread.
    private static func blocking<T: Sendable>(_ work: @escaping @Sendable () throws -> T) async throws -> T {
        try await withCheckedThrowingContinuation { continuation in
            DispatchQueue.global().async {
                continuation.resume(with: Result { try work() })
            }
        }
    }

    private static func daemon(_ routes: [String: FixtureServer.Answer]) async throws -> FixtureServer {
        let server = try FixtureServer(routes: routes)
        try await server.start()
        return server
    }

    @Test("Status")
    func status() async throws {
        let server = try await Self.daemon(["GET /dedupd/v1/status": .init(body: Self.recorded("status"))])
        defer { server.stop() }

        let status = try await LiveDaemonClient.withoutToken.status(at: server.address)

        #expect(status.version == "0.0.0")
        #expect(status.home == "/Users/example/home")
        #expect(status.endpoint == "https://huggingface.co")
        #expect(status.archivePath == nil)
        #expect(!status.archiveAttached)
        #expect(status.storeFiles == 4)
        #expect(status.storeBytes == 305_031)
        #expect(status.sharedBytes == 300_008)
        #expect(status.downloadingTotal == 0)
        #expect(status.apps == [AppUsage(app: .bionic, files: 2, bytes: 300_008)])
        let repo = try #require(status.repositories.first)
        #expect(repo.name == "org/Repo-GGUF")
        #expect(repo.provider == "hf")
        #expect(repo.commit == "0123456789abcdef0123456789abcdef01234567")
        #expect(repo.storedFiles == 4, "with the settings Ollama will need")
        #expect(repo.files == 2)
        #expect(repo.verified == 2)
        #expect(status.daemon.listen == "127.0.0.1:8642")
        #expect(status.daemon.maxConnections == 8)
    }

    @Test("Pull: the request the daemon receives and the outcome the app gets")
    func pull() async throws {
        let server = try await Self.daemon(["POST /dedupd/v1/pull": .init(body: Self.recorded("pull"))])
        defer { server.stop() }

        let request = PullRequest(model: "org/Repo-GGUF", apps: [.bionic], include: ["*.gguf"], offline: true)
        let daemon = Daemon(address: server.address, home: Self.noHome)
        let result = try await Self.blocking {
            try DedupdClient.pull(
                daemon: daemon, model: request.model, apps: request.apps, include: request.include, offline: request.offline,
                kind: .activation
            )
        }

        #expect(result.repo == "org/Repo-GGUF")
        #expect(result.files == 2)
        #expect(result.downloaded == 2)
        #expect(result.bytes == 300_008)
        #expect(!result.fromArchive)
        #expect(result.placed == [PlacedApp(app: .bionic, cloned: 2, present: 0, conflicts: [])])
        #expect(result.notes.isEmpty)

        let sent = try #require(server.requests.first)
        let body = try #require(try JSONSerialization.jsonObject(with: Data(sent.body.utf8)) as? [String: Any])
        #expect(body["model"] as? String == "org/Repo-GGUF")
        #expect(body["apps"] as? [String] == ["bionic"])
        #expect(body["include"] as? [String] == ["*.gguf"])
        #expect(body["offline"] as? Bool == true)
        #expect(body["kind"] as? String == "activation")
    }

    @Test("Activity: what happened to the models, newest first")
    func activity() async throws {
        let server = try await Self.daemon(["GET /dedupd/v1/activity": .init(body: Self.recorded("activity"))])
        defer { server.stop() }
        let address = server.address
        let entries = try await Self.blocking { try DedupdClient.activity(daemon: Daemon(address: address, home: Self.noHome)) }

        #expect(entries.map(\.action) == [.archive, .activate, .activate])
        #expect(entries.map(\.app) == [nil, .huggingFace, .bionic])
        #expect(entries.allSatisfy { $0.ok })
        #expect(entries[0].text == "Archived to trunk: 4 files, 305.03 KB freed on this Mac")
        #expect(entries[0].id > entries[1].id)
    }

    @Test("Favorites: a starred model, and no token for the likes")
    func favorites() async throws {
        let server = try await Self.daemon(["GET /dedupd/v1/favorites": .init(body: Self.recorded("favorites"))])
        defer { server.stop() }
        let address = server.address
        let list = try await Self.blocking { try DedupdClient.favorites(daemon: Daemon(address: address, home: Self.noHome)) }

        #expect(list.favorites.map(\.repo) == ["org/Repo-GGUF"])
        #expect(list.favorites.first?.source == .dedupd)
        #expect(list.likes.hasToken == false)
        #expect(list.likes.syncedAt == nil)
    }

    @Test("Agreeing to a refused download: the key, the request and the job that offers it")
    func override() async throws {
        let server = try await Self.daemon([
            "GET /dedupd/v1/override/key": .init(body: Self.recorded("override-key-none")),
            "PUT /dedupd/v1/override/key": .init(body: Self.recorded("override-key")),
            "POST /dedupd/v1/downloads/1/override/request": .init(body: Self.recorded("consent-request")),
            "POST /dedupd/v1/downloads/1/override": .init(body: Data(#"{"id":1}"#.utf8)),
        ])
        defer { server.stop() }
        let daemon = Daemon(address: server.address, home: Self.noHome)
        let none = try await Self.blocking { try DedupdClient.overrideKey(daemon: daemon) }
        #expect(!none.enrolled && none.publicKey.isEmpty)
        let enrolled = try await Self.blocking {
            try DedupdClient.enrollOverrideKey(daemon: daemon, key: EnrollKey(publicKey: "04", signature: nil))
        }
        #expect(enrolled.enrolled && enrolled.publicKey.count == 130)
        let request = try await Self.blocking { try DedupdClient.consentRequest(daemon: daemon, id: 1) }
        #expect(request.action == "download")
        #expect(request.findings.first?.kind == Kind.bytesAfterTensors)
        #expect(request.message.hasPrefix("dedupd-override-v1\n"))
        try await Self.blocking {
            try DedupdClient.consentGive(daemon: daemon, id: 1, given: ConsentGiven(id: request.id, signature: "00"))
        }
    }

    @Test("Scan")
    func scan() async throws {
        let server = try await Self.daemon(["POST /dedupd/v1/scan": .init(body: Self.recorded("scan"))])
        defer { server.stop() }

        let result = try await LiveDaemonClient.withoutToken.scan(at: server.address)

        #expect(result == ScanResult(
            forgotten: 0, adopted: 0, adoptedBytes: 0, recognised: 0, reclaimed: 0, reclaimedBytes: 0, archived: 0, errors: []
        ))
    }

    @Test("Archive and restore: the plans, and how a finished move is told")
    func archiveAndRestore() async throws {
        let server = try await Self.daemon([
            "POST /dedupd/v1/archive": .init(body: Self.recorded("archive")),
            "POST /dedupd/v1/restore": .init(body: Self.recorded("restore")),
            "GET /dedupd/v1/move": .init(body: Self.recorded("move")),
            "POST /dedupd/v1/delete": .init(body: Self.recorded("delete")),
        ])
        defer { server.stop() }
        let client = LiveDaemonClient.withoutToken

        let deletion = try await client.deletePlan("org/Repo-GGUF", at: server.address)
        #expect(deletion.deactivate.map(\.app) == [.bionic, .huggingFace])
        #expect((deletion.files, deletion.kept, deletion.blocked) == (4, 0, nil))
        #expect(deletion.archives.map(\.files) == [4])

        let plan = try await client.archivePlan("org/Repo-GGUF", at: server.address)
        #expect(plan.archive == "/Users/example/trunk/dedupd")
        #expect(plan.deactivate.map(\.app) == [.bionic, .huggingFace])
        #expect((plan.files, plan.bytes, plan.copyFiles) == (4, 305_031, 0))
        #expect(plan.keep.isEmpty)

        // Asked to do it, the daemon answers that it has started.
        let started = Data(#"{"started":true}"#.utf8)
        let doing = try await Self.daemon([
            "POST /dedupd/v1/archive": .init(body: started),
            "POST /dedupd/v1/restore": .init(body: started),
        ])
        defer { doing.stop() }
        try await client.archive("org/Repo-GGUF", at: doing.address)
        try await client.restore("org/Repo-GGUF", at: doing.address)
        // An answer of another shape is not taken for a start.
        await #expect(throws: ClientError.self) {
            try await client.archive("org/Repo-GGUF", at: server.address)
        }

        let daemon = Daemon(address: server.address, home: Self.noHome)
        let back = try await Self.blocking { try DedupdClient.restorePlan(daemon: daemon, repo: "org/Repo-GGUF", into: nil) }
        #expect(back == RestorePlan(
            repo: "org/Repo-GGUF", archive: "/Users/example/trunk/dedupd", archives: ["trunk"], store: "Internal",
            files: 4, bytes: 305_031, free: 400_000_000_000, missing: 0
        ))
        let move = try await Self.blocking { try DedupdClient.modelMove(daemon: daemon) }
        #expect(move == ModelMove(
            kind: .archive, repo: "org/Repo-GGUF", archive: "trunk", running: false, startedAt: 1_700_000_000,
            finishedAt: 1_700_000_000, bytesTotal: 305_031, bytesDone: 305_031, files: 4, kept: 0, error: nil
        ))
    }

    @Test("A model in its editions")
    func family() async throws {
        let server = try await Self.daemon(["GET /dedupd/v1/families/org/Repo-GGUF": .init(body: Self.recorded("family"))])
        defer { server.stop() }

        let detail = try await LiveDaemonClient.withoutToken.family(of: "org/Repo-GGUF", at: server.address)
        #expect(detail.family == Family(key: "org/repo", organisation: "org", name: "Repo"))
        let edition = try #require(detail.editions.first)
        #expect(edition.spec == "org/Repo-GGUF:model")
        #expect(edition.placedIn == [.bionic, .huggingFace])
        #expect(detail.overlap == nil)
    }

    @Test("A refusal carries the daemon's own words")
    func refusal() async throws {
        let server = try await Self.daemon(["POST /dedupd/v1/downloads": .init(status: 400, body: Self.recorded("error"))])
        defer { server.stop() }

        await #expect(throws: ClientError.Failed(
            message: "not a model is not a model name; use org/repo, org/repo:Q4_K_M or org/repo@revision"
        )) {
            _ = try await LiveDaemonClient.withoutToken.enqueue(PullRequest(model: "not a model", apps: []), at: server.address)
        }
    }

    @Test("An answer the client does not understand is a protocol error, not a crash")
    func garbage() async throws {
        let server = try await Self.daemon(["GET /dedupd/v1/status": .init(body: Data("{}".utf8))])
        defer { server.stop() }

        do {
            _ = try await LiveDaemonClient.withoutToken.status(at: server.address)
            Issue.record("an empty object was read as a status")
        } catch let ClientError.Protocol(message) {
            #expect(message.contains("missing field"))
        }
    }

    @Test("Nothing listening is reported as the daemon not running")
    func nothingListening() async throws {
        // Port 1 on the loopback interface refuses connections at once.
        await #expect(throws: ClientError.NotRunning(address: "127.0.0.1:1")) {
            try await LiveDaemonClient.withoutToken.status(at: "127.0.0.1:1")
        }
    }
}

extension LiveDaemonClient {
    /// A client for a stand-in daemon: no token file is read, so none is sent.
    static var withoutToken: LiveDaemonClient {
        LiveDaemonClient(home: ContractTests.noHome)
    }
}
