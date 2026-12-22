import DedupdClient
import Foundation
import Observation

/// Agreeing to a model the safety check forbids: the sheets' state and the
/// steps behind them. The daemon asks for the owner's signature, which the
/// key in the Secure Enclave gives after Touch ID or the password; nothing
/// goes on without it. Two sheets come first, so that one stray key press
/// cannot reach the system's dialog (`ConsentRules`).
@MainActor
@Observable
final class OverrideStore {
    enum Stage: Equatable {
        /// The key is checked and the daemon is asked what to sign.
        case preparing
        /// The findings, and a box to tick.
        case review
        /// The model's name, to type.
        case typeName
        /// Waiting for the system's dialog and the daemon.
        case signing
        case failed(String)
    }

    struct Flow: Identifiable, Equatable {
        var job: Job
        var request: ConsentRequest?
        var stage: Stage
        var id: Int64 { job.id }
    }

    private(set) var flow: Flow?

    @ObservationIgnored private let daemon: DaemonStore
    @ObservationIgnored private let signer: any OverrideSigner

    init(daemon: DaemonStore, signer: any OverrideSigner) {
        self.daemon = daemon
        self.signer = signer
    }

    /// Hand the daemon this app's public key if it holds none. The first key
    /// is trusted when it comes, so it is given as soon as the daemon is
    /// there, not when the owner first asks to agree to something: until
    /// then another program that can call the control API could enroll its
    /// own. Making the key and reading its public half asks for nothing.
    /// A Mac with no Secure Enclave, or a daemon that does not answer, is
    /// left alone here and told when the owner asks to agree.
    func enrollIfNone() async {
        guard let ours = try? await signer.publicKey(),
              let held = try? await daemon.client.overrideKey(at: daemon.address),
              !held.enrolled
        else {
            return
        }
        _ = try? await daemon.client.enrollOverrideKey(
            EnrollKey(publicKey: ours, signature: nil), at: daemon.address
        )
    }

    /// Start agreeing to `job`, which the safety check stopped.
    func begin(_ job: Job) {
        guard flow == nil, job.overridable else {
            return
        }
        flow = Flow(job: job, request: nil, stage: .preparing)
        Task { await prepare(job) }
    }

    /// The first sheet is done: ask for the model's name.
    func goToName() {
        guard flow?.stage == .review else {
            return
        }
        flow?.stage = .typeName
    }

    /// The second sheet is done: sign, which asks for Touch ID or the
    /// password, and hand the signature to the daemon.
    func confirm() async {
        guard let current = flow, current.stage == .typeName, let shown = current.request else {
            return
        }
        flow?.stage = .signing
        do {
            // A request is good for two minutes, which reading the sheets can
            // take: a new one is signed, when it is for what they showed.
            let request = try await daemon.client.consentRequest(current.job.id, at: daemon.address)
            guard current.job.isWhat(request), request.findings == shown.findings else {
                throw ConsentProblem.changed
            }
            guard flow?.id == current.id else {
                return
            }
            let signature = try await signer.sign(request.message, reason: consentReason(for: current.job))
            guard flow?.id == current.id else {
                return
            }
            try await daemon.client.consentGive(
                current.job.id, ConsentGiven(id: request.id, signature: signature), at: daemon.address
            )
            // The daemon's event stream tells the screens the job moved on.
            flow = nil
        } catch {
            fail(error, for: current.id)
        }
    }

    func cancel() {
        flow = nil
    }

    private func prepare(_ job: Job) async {
        do {
            let ours = try await signer.publicKey()
            let held = try await daemon.client.overrideKey(at: daemon.address)
            if !held.enrolled {
                _ = try await daemon.client.enrollOverrideKey(
                    EnrollKey(publicKey: ours, signature: nil), at: daemon.address
                )
            } else if held.publicKey != ours {
                throw ConsentProblem.otherKey
            }
            let request = try await daemon.client.consentRequest(job.id, at: daemon.address)
            guard flow?.id == job.id else {
                return
            }
            guard job.isWhat(request) else {
                throw ConsentProblem.changed
            }
            flow?.request = request
            flow?.stage = .review
        } catch {
            fail(error, for: job.id)
        }
    }

    private func fail(_ error: any Error, for id: Int64) {
        guard flow?.id == id else {
            return
        }
        flow?.stage = .failed(consentMessage(error))
    }
}

enum ConsentProblem: Error {
    /// The daemon holds a key that is not this app's.
    case otherKey
    /// What the daemon asks to have signed is not what the sheets show.
    case changed
}

/// What to tell the owner when agreeing did not work.
func consentMessage(_ error: any Error) -> String {
    if let error = error as? OverrideSignerError {
        return error.message
    }
    if case ConsentProblem.otherKey = error {
        return "The daemon holds another key for this, and it is not this app's. Nothing was agreed to. "
            + "The daemon's record is the file override-key.json in its home folder; remove it there and ask again "
            + "to enroll this app's key."
    }
    if case ConsentProblem.changed = error {
        return "The download has changed since you opened this, so nothing was agreed to. Close this and look at it again."
    }
    return describe(error)
}
