import DedupdClient
import Foundation

/// What the details of a model with several editions say.
extension Edition: @retroactive Identifiable {
    public var id: String { spec }

    /// "GGUF Q4_K_M · 16.08 GB · Bionic".
    var summary: String {
        let kind = [FormatBadge.title(for: format.name), quant].compactMap { $0 }.joined(separator: " ")
        return [kind, ByteFormat.string(bytes), place].joined(separator: " · ")
    }

    /// Where it is.
    private var place: String {
        if archived {
            return "archived"
        }
        return placedIn.isEmpty ? "in no app" : placedIn.map(\.shortTitle).joined(separator: ", ")
    }
}

extension FamilyDetail {
    /// That one edition would do for every app, in sentences; nil when none
    /// would.
    var overlapWords: String? {
        guard let overlap else {
            return nil
        }
        let apps = ListFormatter.localizedString(byJoining: overlap.apps.map(\.title))
        let others = overlap.others.count == 1 ? "the other repository" : "the other \(overlap.others.count) repositories"
        var words = "\(apps) can use \(overlap.keep). "
        let missing = missingApps(for: overlap)
        if !missing.isEmpty {
            words += "Activate it in \(ListFormatter.localizedString(byJoining: missing.map(\.title))) first. "
        }
        return words + "Deleting \(others) frees about \(ByteFormat.string(overlap.bytes)). "
            + "Editions differ in quality: more bits per weight keep more of the original model."
    }

    /// The apps the edition to keep is not active in yet.
    private func missingApps(for overlap: Overlap) -> [ModelApp] {
        let has = editions.first { $0.spec == overlap.keep }?.placedIn ?? []
        return overlap.apps.filter { !has.contains($0) }
    }
}
