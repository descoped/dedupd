import DedupdClient
import Foundation

extension FixtureData {
    /// The date of the canned engine's signatures.
    static let signaturesAt: Int64 = 1_797_661_620

    /// ClamAV as the canned daemon offers it.
    static func engine(installed: Bool, signaturesAt: Int64?) -> ScannerEngine {
        ScannerEngine(
            id: "clamav", name: "ClamAV", version: "1.5.5",
            about: "An open source virus scanner. It looks at files that can hold code (scripts, pickled weights, archives, programs) "
                + "and never at GGUF or safetensors weights.",
            available: true, downloadBytes: 153_556_707, installed: installed,
            installedVersion: installed ? "1.5.5" : nil, running: false, signaturesAt: signaturesAt,
            memoryBytes: 1_700_000_000
        )
    }
}
