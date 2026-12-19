import DedupdClient
import SwiftUI

/// How the audit's findings are shown. The daemon decides what is found and
/// how serious it is (`Level`); the app words it from the typed values and
/// never reads a reason out of a sentence.
extension Finding {
    /// The traffic sign: a forbidden finding is a "no entry" sign, a caution
    /// a warning triangle.
    var symbol: String {
        level == .forbidden ? "nosign" : "exclamationmark.triangle.fill"
    }

    var tint: Color {
        level == .forbidden ? .red : .orange
    }

    var isForbidden: Bool { level == .forbidden }

    /// One sentence, with the file it is about.
    var words: String {
        switch kind {
        case .bytesAfterTensors:
            "\(file) has \(ByteFormat.string(amount)) after its last tensor, which no loader reads."
        case .notTheFormatItIsNamedAs:
            "\(file) is not in the format its name says."
        case .unknownTensorType:
            "\(file) uses a tensor type this version does not know, so its layout was not checked."
        case .endsInsideTheTensors:
            "\(file) is \(ByteFormat.string(amount)) shorter than its tensors need."
        case .headerNotUnderstood:
            "\(file) has a header that could not be read to the end."
        case .executableFile:
            "\(file) is a program, which no model needs."
        case .codeFile:
            "\(file) is code that a loader may run."
        case .pickleWeights:
            "\(file) loads by running code (pickle)."
        case .archiveFile:
            "\(file) is an archive, with files nobody has listed."
        }
    }
}

extension [Finding] {
    /// The finding the sign is taken from: the worst one.
    var worst: Finding? {
        first { $0.isForbidden } ?? first
    }

    var hasForbidden: Bool { contains { $0.isForbidden } }
}
