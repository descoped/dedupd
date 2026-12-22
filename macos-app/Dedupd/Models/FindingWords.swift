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
        case .bytesBetweenTensors:
            "\(file) has \(ByteFormat.string(amount)) between its tensors that belong to none of them."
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
        case .templateCommand:
            "The chat template in \(file) names a command to run."
        case .templateCodeAccess:
            "The chat template in \(file) reaches into the template engine's objects."
        case .templateInstruction:
            "The chat template in \(file) gives the model an order that is not about the conversation."
        case .templateUrl:
            "The chat template in \(file) holds a web address."
        case .templateEncoded:
            "The chat template in \(file) holds a long run of encoded data."
        case .templateNotRead:
            "The chat template in \(file) could not be read, so it was not checked."
        case .knownMalware:
            "The virus scanner on this Mac knows \(file) as malware (\(name))."
        case .scanSkipped:
            "\(file) was not scanned in full: it goes past a limit of the virus scanner."
        case .scanFailed:
            "\(file) was not scanned: the virus scanner gave no answer."
        case .hubMalware:
            "Hugging Face's own scan lists \(file) as holding a virus."
        case .hubUnsafe:
            "Hugging Face's own scan lists \(file) as unsafe."
        case .hubFlagged:
            "Hugging Face lists \(file) among its files with issues."
        }
    }
}

extension Finding {
    /// Who found it, as a fact: dedupd's own look at the file, Hugging Face's
    /// scan, or the virus scanner on this Mac (with the name it gave).
    var foundBy: String {
        switch kind {
        case .knownMalware:
            name.isEmpty ? "Found by the virus scanner on this Mac." : "Found by the virus scanner on this Mac, as \(name)."
        case .hubMalware, .hubUnsafe, .hubFlagged:
            "Reported by Hugging Face's own scan of this revision."
        default:
            "Found by dedupd's look at the file, before anything was run."
        }
    }

    /// What it could do to this Mac, in plain words: the danger of the kind
    /// of thing found, not a claim that this file does it.
    var risk: String {
        switch kind {
        case .knownMalware:
            "Malware is a program built to harm: steal files and passwords, encrypt your files, or give someone else control."
        case .hubMalware:
            "Hugging Face's scan found a virus in this file. Opening it could run it on this Mac."
        case .hubUnsafe:
            "Hugging Face marks this file unsafe: it may run code when a program loads it."
        case .hubFlagged:
            "Hugging Face lists an issue with this file. It has not said how serious it is."
        case .executableFile:
            "A program among the model's files can run as soon as something opens it, with your permissions."
        case .codeFile:
            "Code can run when a loader is told to trust the repository, and then acts as you."
        case .pickleWeights:
            "Pickle files run code while they are loaded, so loading one can do anything you can."
        case .archiveFile:
            "An archive can contain files that are not listed, and dedupd has not checked them."
        case .templateCommand, .templateCodeAccess:
            "A chat template that reaches the engine's internals or names a command is how an attack on the template engine is written."
        case .templateInstruction:
            "A template that gives the model orders can steer what it answers, to the people using it."
        case .templateUrl, .templateEncoded:
            "A template can send the model, and so you, to an address or hide an instruction in encoded data."
        case .templateNotRead:
            "A template can hold an order to the model, or an attack on the program that reads it. "
                + "This one was not looked at."
        case .bytesAfterTensors, .bytesBetweenTensors, .endsInsideTheTensors, .notTheFormatItIsNamedAs,
             .headerNotUnderstood, .unknownTensorType:
            "A model file that is not what its layout says may hide data after the weights, or may not load as a model."
        case .scanSkipped:
            "The virus scanner did not look at all of this file, because of its size or of what is packed in it."
        case .scanFailed:
            "The virus scanner has not looked at this file. dedupd tries again later."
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

/// Which of the two looks at a download's files a check was.
enum CheckStage {
    case before
    case after
}

extension SafetyCheck {
    /// What the look covered, in one sentence.
    func headline(_ stage: CheckStage) -> String {
        let when = stage == .before ? "Before the download" : "After the download"
        let count = files == 1 ? "1 file" : "\(files) files"
        let found = switch findings {
        case 0: "no findings"
        case 1: "1 finding"
        default: "\(findings) findings"
        }
        return "\(when): \(count) judged by name and header, \(found)."
    }

    /// What was asked of others, as facts. Nothing is said about a scanner
    /// that is not there, and "no issue" is always Hugging Face's word.
    func asked(_ stage: CheckStage) -> [String] {
        var lines: [String] = []
        switch hub {
        case .notAsked: break
        case .unavailable: lines.append("Hugging Face's scan result could not be read.")
        case .notScanned: lines.append("Hugging Face has not finished scanning this revision.")
        case .clean: lines.append("Hugging Face's own scan lists no issue with these files.")
        case .flagged: lines.append("Hugging Face's own scan lists issues with files of this download.")
        }
        switch scanner {
        case .off, .absent:
            break
        case .ready, .stale, .idle:
            let signatures = signaturesAt.map { " (signatures of \(TimeFormat.full(TimeFormat.date(epoch: $0))))" } ?? ""
            if scanFiles > 0 {
                let count = scanFiles == 1 ? "1 file that can hold code" : "\(scanFiles) files that can hold code"
                lines.append("The virus scanner on this Mac scanned \(count)\(signatures).")
            } else if scanMissed > 0 {
                // Said by the line below.
            } else if stage == .before {
                lines.append("Nothing was stored yet for the virus scanner on this Mac to look at.")
            } else {
                lines.append("No file of this download can hold code, so none went to the virus scanner on this Mac.")
            }
            if scanMissed > 0 {
                let count = scanMissed == 1 ? "1 file that can hold code was" : "\(scanMissed) files that can hold code were"
                lines.append("\(count) not scanned, or not in full.")
            }
            if scanner == .stale {
                lines.append("Its signatures are more than a week old.")
            }
        }
        return lines
    }
}
