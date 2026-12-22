import DedupdClient
import Foundation

/// The canned daemon's answer about a model in all its editions. Which
/// repositories are one model, and when one edition would do, are the real
/// daemon's own rules.
extension FixtureDaemonClient {
    func family(of repo: String, at address: String) async throws -> FamilyDetail {
        try await answering(address)
        let family = try held(repo).family
        let editions = models.filter { $0.family.key == family.key }.flatMap { model in
            FixtureData.detail(of: model, offloaded: offloaded).variants.map { FixtureData.edition($0, of: model) }
        }
        return FamilyDetail(family: family, editions: editions, overlap: familyOverlap(editions: editions))
    }
}

extension FixtureData {
    /// The family of one of the canned repositories.
    static func family(_ repo: String, base: String? = nil) -> Family {
        let format = repo.hasSuffix("GGUF") ? "gguf" : "mlx"
        return familyOf(name: FixtureData.sources.name(repo), meta: meta(repo, formats: [format], parameters: 0, base: base))
    }

    /// One edition the canned library holds. An archived repository is one
    /// edition as a whole.
    static func edition(_ variant: Variant, of model: LibraryModel) -> Edition {
        let whole = model.isArchived || variant.spec == model.repo
        return Edition(
            repo: model.repo, spec: model.isArchived ? model.repo : variant.spec, quant: whole ? nil : variant.name,
            format: variant.format, bytes: variant.bytes, placedIn: variant.placedIn, usableBy: variant.usableBy,
            fit: variant.fit, archived: model.isArchived,
            weightsStored: variant.weightsStored && !model.isArchived
        )
    }
}
