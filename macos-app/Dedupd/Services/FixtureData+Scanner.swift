import DedupdClient
import Foundation

extension FixtureData {
    /// The date of the canned scanner's signatures.
    static let signaturesAt: Int64 = 1_797_661_620

    /// The daemon's sentence when it finds no ClamAV.
    static let clamAVNotFound = "ClamAV is not installed on this Mac (brew install clamav installs it), "
        + "or its programs clamd and freshclam are not in a usual place (clamav_dir in config.toml names the folder)"

    /// ClamAV as the canned daemon shows it: on this Mac or not, and set up
    /// once signatures were fetched.
    static func engine(found: Bool, signaturesAt: Int64?) -> ScannerEngine {
        ScannerEngine(
            id: "clamav", name: "ClamAV",
            about: "An open source virus scanner that you install yourself. It looks at files that can hold code "
                + "(scripts, pickled weights, archives, programs) and never at GGUF or safetensors weights.",
            found: found, version: found ? "1.5.5" : nil, location: found ? "/opt/homebrew/sbin" : nil,
            problem: found ? nil : clamAVNotFound, setUp: signaturesAt != nil, signaturesBytes: 115_000_000,
            running: false, signaturesAt: signaturesAt, memoryBytes: 1_700_000_000
        )
    }
}
