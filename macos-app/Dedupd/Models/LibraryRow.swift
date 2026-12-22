import DedupdClient
import Foundation

/// One row of the Library: a repository, or a model dedupd holds in several
/// editions, with a row for each of them under it.
struct LibraryRow: Identifiable, Equatable {
    /// The repository, or the edition of a model that says most about it on
    /// this Mac: the first that runs here.
    let lead: LibraryModel
    /// The repositories of the model, in the order of the list.
    let models: [LibraryModel]

    init(_ model: LibraryModel) {
        lead = model
        models = [model]
    }

    /// The editions of one model; nil when there are none.
    init?(editions: [LibraryModel]) {
        guard let lead = editions.first(where: \.fit.runs) ?? editions.first else {
            return nil
        }
        self.lead = lead
        models = editions
    }

    var isFamily: Bool { models.count > 1 }

    /// The rows under a model's own.
    var editions: [LibraryRow] { isFamily ? models.map(LibraryRow.init) : [] }

    var id: String { isFamily ? Self.familyID(lead) : lead.id }

    /// The id of the row for the model a repository is an edition of.
    static func familyID(_ model: LibraryModel) -> String { "family:\(model.familyKey)" }

    var name: String { isFamily ? lead.family.name : lead.name }

    var organisation: String { isFamily ? lead.family.organisation : lead.organisation }

    /// What the list is ordered by when it is ordered by name.
    var repo: String { isFamily ? "\(organisation)/\(name)" : lead.repo }

    var bytes: UInt64 { models.map(\.bytes).reduce(0, +) }

    var fetched: Date { models.map(\.fetched).max() ?? .distantPast }

    var fetchedAt: Int64? { models.compactMap(\.fetchedAt).max() }

    /// The apps that have one of the editions.
    var apps: [ModelApp] {
        ModelApp.allCases.filter { app in models.contains { $0.appNames.contains(app) } }
    }

    /// The formats of the editions, each once.
    var formats: [String] {
        var found: [String] = []
        for format in models.compactMap(\.meta.primaryFormat) where !found.contains(format) {
            found.append(format)
        }
        return found
    }

    /// The state the owner most needs to know of.
    var health: ModelHealth {
        let order: [ModelHealth] = [.different, .goneUpstream, .unconfirmed, .verified, .storedOnly]
        let states = models.map(\.health)
        return order.first(where: states.contains) ?? .archived
    }

    /// The repository that state is of.
    var healthRepo: String { (models.first { $0.health == health } ?? lead).repo }

    var isArchived: Bool { models.allSatisfy(\.isArchived) }

    /// The rows for these repositories: one each, or one for each model,
    /// where the model's first repository stands.
    static func rows(of models: [LibraryModel], grouped: Bool) -> [LibraryRow] {
        guard grouped else {
            return models.map(LibraryRow.init)
        }
        return Editions.grouped(models, by: \.familyKey).compactMap(LibraryRow.init(editions:))
    }
}

/// Putting the editions of one model together, in the Library and Discover.
enum Editions {
    /// The groups in the order their first member stands in the list.
    static func grouped<Item>(_ items: [Item], by key: (Item) -> String) -> [[Item]] {
        var place: [String: Int] = [:]
        var groups: [[Item]] = []
        for item in items {
            let key = key(item)
            if let index = place[key] {
                groups[index].append(item)
            } else {
                place[key] = groups.count
                groups.append([item])
            }
        }
        return groups
    }

    /// "2 editions".
    static func count(_ count: Int) -> String {
        "\(count) edition\(count == 1 ? "" : "s")"
    }
}

extension LibraryModel {
    /// The model it is an edition of. A daemon of an older build does not
    /// say, and then each repository stands for itself.
    var familyKey: String { family.key.isEmpty ? repo : family.key }
}

extension SearchHit {
    var familyKey: String { family.key.isEmpty ? id : family.key }
}

/// One model among the search results: the edition to look at first, and the
/// others that were found.
struct HitGroup: Identifiable, Equatable {
    let lead: SearchHit
    let others: [SearchHit]

    var id: String { lead.id }
    var count: Int { others.count + 1 }

    /// The groups in the order Hugging Face lists the models.
    static func groups(of hits: [SearchHit], grouped: Bool) -> [HitGroup] {
        guard grouped else {
            return hits.map { HitGroup(lead: $0, others: []) }
        }
        return Editions.grouped(hits, by: \.familyKey).compactMap { found in
            guard var lead = found.first else {
                return nil
            }
            for hit in found where hit.rank > lead.rank {
                lead = hit
            }
            return HitGroup(lead: lead, others: found.filter { $0.id != lead.id })
        }
    }
}

extension SearchHit {
    /// How good an edition is to begin with: one that is here already, then
    /// one that fits this Mac, then the one more of the apps run.
    fileprivate var rank: Int {
        (archived ? 100 : 0) + (fit.runs && fit.state == .fits ? 10 : 0) + fit.runsIn.count
    }
}
