import DedupdClient
import Foundation
import Observation

/// The models on this Mac: the list, what the owner filters it by, and the
/// details of the one they selected.
@MainActor
@Observable
final class LibraryStore {
    private(set) var models: [LibraryModel] = []
    private(set) var hasLoaded = false
    private(set) var failure: String?

    /// Words the name must contain.
    var filterText = ""
    /// Only models of this format; empty for all.
    var filterFormat = ""
    /// Only models this app has; empty for all.
    var filterApp = ""
    var sortOrder = [KeyPathComparator(\LibraryRow.repo)]

    /// The models whose editions are shown under them, by the row's id.
    var expanded: Set<String> = []

    /// The selected row: a repository, or a model with several editions.
    var selection: LibraryRow.ID? {
        didSet {
            if selection != oldValue {
                family = .idle
                // A model seen before shows its last answer at once, so the
                // panel does not change shape; the fresh answer replaces it.
                detail = selection.flatMap { seen[$0] }.map(Loaded.ready) ?? .idle
                upstream = nil
            }
        }
    }

    private(set) var detail: Loaded<ModelDetail> = .idle
    /// The editions of the model selected as a whole.
    private(set) var family: Loaded<FamilyDetail> = .idle
    /// The answer to the last "check for a newer version".
    private(set) var upstream: UpstreamCheck?
    /// The models Hugging Face is being asked about.
    private var checking: Set<String> = []
    /// The selected model is being asked about.
    var isChecking: Bool { selected.map { checking.contains($0.repo) } ?? false }
    /// What removing the selected model from an app would delete; set while
    /// the owner is asked to confirm.
    var removal: UnplacePlan?
    /// What archiving the selected model would do; set while the owner is
    /// asked to confirm.
    var archiving: ArchivePlan?
    /// What deleting a model would remove; set while the owner is asked to
    /// confirm.
    var deleting: DeletePlan?
    /// An activation asked for in a menu that copies files between stores
    /// first, until the owner agrees.
    var copying: PendingCopy?

    @ObservationIgnored private let daemon: DaemonStore
    /// Count the reads of the list and of the details, so an answer that
    /// comes back after a later one is dropped.
    @ObservationIgnored private var listGeneration = 0
    @ObservationIgnored private var deleteGeneration = 0
    @ObservationIgnored private var detailGeneration = 0
    /// The last answer for each model looked at, by its id, until the
    /// library changes.
    @ObservationIgnored private var seen: [String: ModelDetail] = [:]
    /// A model another screen asked for by name before the list was read;
    /// it is selected when the list has it.
    @ObservationIgnored private var wanted: String?

    init(daemon: DaemonStore) {
        self.daemon = daemon
        daemon.whenAddressChanges { [weak self] in self?.forgetDaemon() }
    }

    /// The app turned to another daemon: nothing of the old one stays, and
    /// what it still answers is dropped.
    private func forgetDaemon() {
        listGeneration += 1
        detailGeneration += 1
        models = []
        hasLoaded = false
        failure = nil
        seen = [:]
        expanded = []
        wanted = nil
        selection = nil
        removal = nil
        archiving = nil
        deleting = nil
        copying = nil
        checking = []
    }

    // MARK: - The list

    /// The models after filtering, in the chosen order.
    var visible: [LibraryModel] {
        let words = filterText.trimmingCharacters(in: .whitespaces).lowercased()
        return models
            .filter { model in
                (words.isEmpty || model.repo.lowercased().contains(words))
                    && (filterFormat.isEmpty || model.meta.formats.contains(filterFormat))
                    && (filterApp.isEmpty || model.appNames.contains { $0.name == filterApp })
            }
            .map(LibraryRow.init)
            .sorted(using: sortOrder)
            .map(\.lead)
    }

    /// The formats that occur, for the filter.
    var formats: [String] {
        Array(Set(models.flatMap(\.meta.formats))).sorted()
    }

    var selected: LibraryModel? {
        models.first { $0.id == selection }
    }

    /// Select a model by its name, as another screen knows it. When the
    /// list has not been read yet, the model is selected once it has.
    func select(repo: String) {
        if let model = models.first(where: { $0.repo == repo }) {
            wanted = nil
            show(model)
        } else {
            wanted = repo
        }
    }

    /// Select a repository, with the row of its model opened to show it.
    func show(_ model: LibraryModel) {
        expanded.insert(LibraryRow.familyID(model))
        selection = model.id
    }

    /// Read the list again, and the selected model's details with it.
    func reload() async {
        // The library changed: the answers kept for other models may be out
        // of date. The selected one's stays on screen until its new answer.
        seen = [:]
        // A question about a delete that is open may have an older answer
        // (an archive disk attached or detached meanwhile). If the daemon
        // cannot be asked, the sheet keeps what it shows; the daemon makes a
        // fresh plan when the owner agrees.
        if let open = deleting, let fresh = try? await daemon.client.deletePlan(open.repo, at: daemon.address),
            deleting?.repo == open.repo {
            // Only while the question is still this one: the owner may have
            // cancelled it, or asked about another model, meanwhile.
            deleting = fresh
        }
        listGeneration += 1
        let mine = listGeneration
        let answer: Result<[LibraryModel], Error>
        do {
            answer = .success(try await daemon.client.models(at: daemon.address))
        } catch {
            answer = .failure(error)
        }
        // A later reload is out; its answer is the newer one.
        guard mine == listGeneration else {
            return
        }
        switch answer {
        case let .success(list):
            models = list
            failure = nil
        case let .failure(error):
            failure = describe(error)
        }
        hasLoaded = true
        if let wanted {
            self.wanted = nil
            if let model = models.first(where: { $0.repo == wanted }) {
                show(model)
            }
        }
        settleSelection()
        await loadDetail(quietly: true)
    }

    // MARK: - The selected model

    /// Read the selected model's details. Quietly keeps what is on screen
    /// until the new answer is there.
    func loadDetail(quietly: Bool = false) async {
        guard let model = selected else {
            detail = .idle
            await loadFamily()
            return
        }
        detailGeneration += 1
        let mine = detailGeneration
        if !quietly || detail.value == nil {
            detail = .loading
        }
        let answer: Loaded<ModelDetail>
        do {
            answer = .ready(try await daemon.client.model(model.repo, at: daemon.address))
        } catch {
            answer = .failed(describe(error))
        }
        // The owner may have selected another model, or a later read may
        // have answered, meanwhile.
        if mine == detailGeneration, selected?.repo == model.repo {
            detail = answer
            if let value = answer.value {
                seen[model.id] = value
            }
        }
    }

    /// Read the editions of the model selected as a whole.
    private func loadFamily() async {
        guard let selection, let repo = selectedFamily?.lead.repo else {
            family = .idle
            return
        }
        detailGeneration += 1
        let mine = detailGeneration
        if family.value == nil {
            family = .loading
        }
        let answer: Loaded<FamilyDetail>
        do {
            answer = .ready(try await daemon.client.family(of: repo, at: daemon.address))
        } catch {
            answer = .failed(describe(error))
        }
        if mine == detailGeneration, self.selection == selection {
            family = answer
        }
    }

    /// Ask Hugging Face whether the model changed or is gone.
    func checkUpstream() async {
        guard let model = selected, !checking.contains(model.repo) else {
            return
        }
        checking.insert(model.repo)
        let answer = await daemon.attempt { client, address in try await client.checkUpstream(model.repo, at: address) }
        checking.remove(model.repo)
        if selected?.repo == model.repo {
            upstream = answer
        }
        await reload()
    }

    /// Place a stored variant into an app. Nothing is downloaded when the
    /// store has every file; the daemon reports it as a download that is
    /// done at once.
    func place(_ variant: Variant, into app: ModelApp) async {
        await daemon.enqueue(PullRequest(model: variant.spec, apps: [app], kind: .activation))
    }

    /// Fetch the files of a variant that are not on this Mac, for the apps
    /// that already have it.
    func download(_ variant: Variant) async {
        await daemon.enqueue(PullRequest(model: variant.spec, apps: variant.placedIn))
    }

    /// Ask what removing the selected model from an app would delete.
    func planRemoval(from app: ModelApp) async {
        guard let model = selected else {
            return
        }
        let plan = await daemon.attempt { client, address in
            try await client.unplace(model.repo, app: app, paths: nil, apply: false, at: address)
        }
        // The owner may have gone on to another model meanwhile; a sheet
        // for this one is not put over that one.
        if selected?.repo == model.repo {
            removal = plan
        }
    }

    /// Remove what the plan lists, and nothing the owner was not shown. The
    /// stored copy stays.
    func applyRemoval() async {
        guard let plan = removal else {
            return
        }
        removal = nil
        let agreed = plan.remove.map(\.path)
        await daemon.attempt { client, address in
            try await client.unplace(plan.repo, app: plan.app, paths: agreed, apply: true, at: address)
        }
        await reload()
    }

    // MARK: - Archive and restore

    /// The archive or restore of the selected model: the one that is
    /// running, or the last one when it failed.
    var move: ModelMove? {
        guard let move = daemon.moving, move.repo == selected?.repo, move.running || move.error != nil else {
            return nil
        }
        return move
    }

    /// The daemon moves one model at a time.
    var isMoving: Bool { daemon.moving?.running == true }

    /// The archives a model can go to now: the attached ones, the backup
    /// archive first.
    var archiveChoices: [ArchiveSetting] { (daemon.status?.archives ?? []).filter(\.attached) }

    /// Ask what archiving the selected model would do, to the archive named
    /// `to` (nil: the backup archive, or else the first attached one).
    func planArchive(to name: String? = nil) async {
        guard let model = selected else {
            return
        }
        let target = name ?? archiveChoices.first(where: \.backup)?.name ?? archiveChoices.first?.name
        let plan = await daemon.attempt { client, address in
            try await client.archivePlan(model.repo, to: target, at: address)
        }
        if selected?.repo == model.repo, let plan {
            archiving = plan
        }
    }

    /// Archive the model the owner agreed to. The daemon does it in the
    /// background and its events tell how far it is.
    func applyArchive() async {
        guard let plan = archiving else {
            return
        }
        archiving = nil
        await daemon.attempt { client, address in
            try await client.archive(plan.repo, to: plan.archiveName, at: address)
        }
    }

    /// The stores a model can be restored into now: the attached ones, the
    /// one in dedupd's home first.
    var storeChoices: [StoreSetting] { (daemon.status?.stores ?? []).filter(\.attached) }

    /// Copy the selected model back into the store named `store` (nil: the
    /// one in dedupd's home).
    func restore(into store: String? = nil) async {
        guard let model = selected else {
            return
        }
        await daemon.attempt { client, address in try await client.restore(model.repo, into: store, at: address) }
    }

    // MARK: - Delete

    /// Ask what deleting a model for good would remove. Any screen asks by
    /// name; the question is shown over the window.
    func planDelete(_ repo: String) async {
        deleteGeneration += 1
        let mine = deleteGeneration
        let plan = await daemon.attempt { client, address in
            try await client.deletePlan(repo, at: address)
        }
        // Another model was asked about since: its question is the one to show.
        if let plan, mine == deleteGeneration {
            deleting = plan
        }
    }

    /// Delete the model the owner agreed to. The daemon does it in the
    /// background, as it does an archive.
    func applyDelete() async {
        guard let plan = deleting else {
            return
        }
        deleting = nil
        await daemon.attempt { client, address in
            try await client.delete(plan.repo, at: address)
        }
    }

    // MARK: - Asked for in a menu

    /// Activate the selected model in an app. With one way to do it, it is
    /// done (after the question about a copy, when there is one); with
    /// several, the answer is false and the details offer the choice.
    func activate(in app: ModelApp) async -> Bool {
        let asked = selected?.repo
        await loadDetail(quietly: true)
        // The details on screen may be another model's: a read for the one
        // asked about was overtaken, or another was selected meanwhile.
        guard let asked, detail.value?.model.repo == asked, selected?.repo == asked else {
            return false
        }
        let choices = detail.value?.variants.activatable(in: app) ?? []
        guard choices.count == 1, let variant = choices.first else {
            return false
        }
        if variant.copyBytes(for: app) > 0 {
            copying = PendingCopy(variant: variant, app: app)
        } else {
            await place(variant, into: app)
        }
        return true
    }
}

/// An activation that copies files into another store first.
struct PendingCopy: Equatable {
    let variant: Variant
    let app: ModelApp
}
