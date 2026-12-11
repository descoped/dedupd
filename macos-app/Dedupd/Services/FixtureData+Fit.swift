import DedupdClient
import Foundation

/// The Mac the canned daemon runs on, and its verdicts, which say what the
/// real daemon says (`fit.rs`). A Mac of 128 GB, so the canned library has
/// a model that fits, one that is tight and one that is too large.
extension FixtureData {
    /// With the standard limits, by which the verdicts below are made.
    static let machine = Machine(
        chip: "Apple M4 Max", memory: 137_438_953_472, gpuMemory: 103_079_215_104,
        fitsUpTo: 103_079_215_104 / 100 * 80, tightUpTo: 103_079_215_104
    )

    /// Of the apps that can take a variant, those that run models.
    static func running(_ apps: [ModelApp]) -> [ModelApp] {
        apps.filter { $0 != .huggingFace }
    }

    /// The weights and a quarter again for the context (`memory_for`).
    static func memory(for weights: UInt64) -> UInt64 { weights + weights / 4 }

    static func fit(_ bytes: UInt64, about: String = "", runsIn: [ModelApp] = []) -> Fit {
        let limit = machine.gpuMemory
        let size = ByteFormat.string(bytes)
        let mayUse = ByteFormat.string(limit)
        if bytes > limit {
            return Fit(
                state: .tooLarge, runsIn: runsIn, need: bytes, memory: memory(for: bytes),
                reason: "\(about)\(size), more than the \(mayUse) this Mac's GPU may use"
            )
        }
        if bytes > machine.fitsUpTo {
            return Fit(
                state: .tight, runsIn: runsIn, need: bytes, memory: memory(for: bytes),
                reason: "\(about)\(size), which leaves little of the \(mayUse) this Mac's GPU may use for the context"
            )
        }
        return Fit(
            state: .fits, runsIn: runsIn, need: bytes, memory: memory(for: bytes),
            reason: "\(about)\(size) of the \(mayUse) this Mac's GPU may use"
        )
    }

    /// A search result's verdict, from its count of parameters.
    static func estimate(formats: [String], parameters: UInt64, runsIn: [ModelApp]) -> Fit {
        if formats.contains("gguf") {
            let (smallest, typical) = (parameters / 10 * 3, parameters / 10 * 6)
            let mayUse = ByteFormat.string(machine.gpuMemory)
            if smallest > machine.gpuMemory {
                let size = ByteFormat.string(smallest)
                return Fit(
                    state: .tooLarge, runsIn: runsIn, need: smallest, memory: memory(for: smallest),
                    reason: "About \(size) even in the smallest GGUF, more than the \(mayUse) this Mac's GPU may use"
                )
            }
            let size = ByteFormat.string(typical)
            if typical > machine.fitsUpTo {
                return Fit(
                    state: .tight, runsIn: runsIn, need: typical, memory: memory(for: typical),
                    reason: "About \(size) around Q4, so only a smaller quantization leaves room "
                        + "in the \(mayUse) this Mac's GPU may use"
                )
            }
            return Fit(
                state: .fits, runsIn: runsIn, need: typical, memory: memory(for: typical),
                reason: "About \(size) around Q4, of the \(mayUse) this Mac's GPU may use"
            )
        }
        let bytes = formats.contains("mlx") ? parameters / 20 * 11 : parameters * 2
        return fit(bytes, about: "About ", runsIn: runsIn)
    }
}
