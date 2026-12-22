import CryptoKit
import DedupdClient
import Foundation

/// The canned daemon's side of agreeing to a forbidden model. It checks the
/// signature as the real daemon does, against the key it was given, so a
/// test that signs wrongly is refused here too.
extension FixtureDaemonClient {
    func overrideKey(at address: String) async throws -> OverrideKey {
        try await answering(address)
        return OverrideKey(enrolled: enrolledKey != nil, publicKey: enrolledKey ?? "", enrolledAt: enrolledKey == nil ? 0 : FixtureData.now)
    }

    func enrollOverrideKey(_ key: EnrollKey, at address: String) async throws -> OverrideKey {
        try await answering(address)
        guard enrolledKey == nil || enrolledKey == key.publicKey else {
            throw ClientError.Failed(message: "a key is enrolled already; replacing it needs the old key's signature")
        }
        guard (try? P256.Signing.PublicKey(x963Representation: Data(hex: key.publicKey))) != nil else {
            throw ClientError.Failed(message: "that is not a P-256 public key")
        }
        enrolledKey = key.publicKey
        return OverrideKey(enrolled: true, publicKey: key.publicKey, enrolledAt: FixtureData.now)
    }

    /// For a test: every job is now for another commit.
    func moveJobs(to commit: String) {
        for index in jobs.indices {
            jobs[index].commit = commit
        }
    }

    func consentRequest(_ id: Int64, at address: String) async throws -> ConsentRequest {
        try await answering(address)
        guard let job = jobs.first(where: { $0.id == id }) else {
            throw ClientError.Failed(message: "there is no download \(id)")
        }
        guard job.overridable, enrolledKey != nil else {
            throw ClientError.Failed(message: "this download is not waiting on the safety check, or no key is enrolled")
        }
        let nonce = UUID().uuidString
        let forbidden = job.findings.filter(\.isForbidden)
        let action = job.asked == .activation ? "activation" : "download"
        let request = ConsentRequest(
            id: nonce,
            message: "dedupd-override-v1\n\(action)\n\(job.id)\n\(job.repo)\n\(job.commit ?? "")\n\(forbidden.count)\n\(nonce)",
            action: action,
            repo: job.repo,
            commit: job.commit ?? "",
            findings: forbidden,
            expiresAt: FixtureData.now + 120
        )
        consents[nonce] = request
        return request
    }

    func consentGive(_ id: Int64, _ given: ConsentGiven, at address: String) async throws {
        try await answering(address)
        guard let request = consents.removeValue(forKey: given.id) else {
            throw ClientError.Failed(message: "that request is not open any more")
        }
        guard let key = enrolledKey,
              let publicKey = try? P256.Signing.PublicKey(x963Representation: Data(hex: key)),
              let signature = try? P256.Signing.ECDSASignature(derRepresentation: Data(hex: given.signature)),
              publicKey.isValidSignature(signature, for: Data(request.message.utf8))
        else {
            throw ClientError.Failed(message: "the signature is not the owner's")
        }
        guard let index = jobs.firstIndex(where: { $0.id == id }) else {
            throw ClientError.Failed(message: "there is no download \(id)")
        }
        // The real daemon queues the job again and it runs to its end; the
        // canned one goes straight there. A download is stored and put into
        // no app, whatever apps were asked for; an activation keeps its apps.
        jobs[index].checkedAfter = FixtureData.check(
            PullRequest(model: jobs[index].model, apps: jobs[index].apps, offline: jobs[index].offline),
            jobs[index].findings
        )
        jobs[index].overridable = false
        jobs[index].overridden = true
        jobs[index].state = .done
        if jobs[index].asked != .activation {
            jobs[index].apps = []
        }
        jobs[index].detail = nil
        jobs[index].actions = jobActions(state: .done)
        note(FixtureData.Happened(
            action: .override, repo: request.repo, app: nil, ok: true,
            text: "Agreed with the owner's key to \(request.action) despite the safety check."
        ))
        changed()
    }
}

extension Data {
    /// Bytes from hexadecimal text; empty when it is not.
    init(hex: String) {
        var bytes: [UInt8] = []
        var rest = Substring(hex)
        while rest.count >= 2 {
            guard let byte = UInt8(rest.prefix(2), radix: 16) else {
                self = Data()
                return
            }
            bytes.append(byte)
            rest = rest.dropFirst(2)
        }
        self = Data(bytes)
    }
}
