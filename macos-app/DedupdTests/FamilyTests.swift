import DedupdClient
import Foundation
import Testing

@testable import Dedupd

@Suite("A model in several editions")
@MainActor
struct FamilyTests {
    private static let family = "family:huggingfacetb/smollm2-135m-instruct"

    private func loaded() async -> LibraryStore {
        let library = LibraryStore(daemon: await startedDaemon())
        await library.reload()
        return library
    }

    @Test("The library has one row for each model, with its editions under it")
    func grouped() async throws {
        let library = await loaded()
        let rows = library.rows(grouped: true, onlyRunnable: false)
        #expect(rows.count == 4)
        let row = try #require(rows.first { $0.isFamily })
        #expect(row.id == Self.family)
        #expect(row.name == "SmolLM2-135M-Instruct")
        #expect(row.organisation == "HuggingFaceTB")
        #expect(row.editions.map(\.repo) == [FixtureData.smolGGUF, FixtureData.smolMLX])
        #expect(row.apps == [.bionic, .ollama])
        #expect(row.health == .verified)
        #expect(row.bytes == row.models.map(\.bytes).reduce(0, +))
        #expect(library.countText(grouped: true) == "4 models · 270.80 GB")

        #expect(library.rows(grouped: false, onlyRunnable: false).allSatisfy { !$0.isFamily })
    }

    @Test("A filter that leaves one edition shows it as itself")
    func filtered() async {
        let library = await loaded()
        library.filterFormat = "gguf"
        let rows = library.rows(grouped: true, onlyRunnable: false)
        #expect(rows.allSatisfy { !$0.isFamily })
        #expect(rows.contains { $0.repo == FixtureData.smolGGUF })
        #expect(library.countText(grouped: true).hasPrefix("2 of 4 models"))
    }

    @Test("The rows are ordered by the column the owner chose, models and editions alike")
    func ordered() async throws {
        let library = await loaded()
        library.sortOrder = [KeyPathComparator(\LibraryRow.bytes)]
        let rows = library.rows(grouped: true, onlyRunnable: false)
        #expect(rows.first?.id == Self.family)
        #expect(rows.first?.editions.first?.repo == FixtureData.smolMLX)
    }

    @Test("A model selected as a whole shows its editions and that one would do")
    func overlap() async throws {
        let library = await loaded()
        library.selection = Self.family
        await library.loadDetail(quietly: true)
        #expect(library.selected == nil)
        let detail = try #require(library.family.value)
        #expect(detail.editions.map(\.repo) == [FixtureData.smolGGUF, FixtureData.smolMLX])
        let overlap = try #require(detail.overlap)
        #expect(overlap.keep == "\(FixtureData.smolGGUF):Q4_K_M")
        #expect(overlap.others == [FixtureData.smolMLX])
        let words = try #require(detail.overlapWords)
        #expect(words.contains("Deleting the other repository frees about 79.22 MB."))
        #expect(!words.contains("first."), "both apps have it already")

        // A reading of the list keeps the selection.
        await library.reload()
        #expect(library.selection == Self.family)
        #expect(library.family.value != nil)
    }

    @Test("When one edition is left, it is the one selected")
    func oneLeft() async throws {
        let library = await loaded()
        library.selection = Self.family
        await library.planDelete(FixtureData.smolMLX)
        await library.applyDelete()
        for _ in 0..<200 where library.models.count == 5 {
            try await Task.sleep(for: .milliseconds(20))
            await library.reload()
        }
        #expect(library.selected?.repo == FixtureData.smolGGUF)
    }

    @Test("An edition another screen asks for is shown under its model")
    func opened() async throws {
        let library = await loaded()
        library.select(repo: FixtureData.smolMLX)
        #expect(library.expanded.contains(Self.family))
        library.leaveFamily()
        #expect(library.selected?.repo == FixtureData.smolMLX, "an edition stays selected in the flat list")
    }

    @Test("The arrow keys open and close the selected model, and nothing else")
    func arrowKeys() async {
        let library = await loaded()
        library.selection = Self.family
        #expect(!library.openSelected(false), "it is closed already")
        #expect(library.openSelected(true))
        #expect(library.expanded == [Self.family])
        #expect(library.openSelected(false))
        library.select(repo: FixtureData.deepSeek)
        #expect(!library.openSelected(true))
    }

    @Test("Discover has one result for each model, led by the edition to begin with")
    func discover() async throws {
        let store = DiscoverStore(daemon: await startedDaemon())
        await store.search()
        let groups = HitGroup.groups(of: store.hits, grouped: true)
        let smol = try #require(groups.first { $0.id == FixtureData.smolGGUF })
        #expect(smol.others.map(\.id) == [FixtureData.smolMLX, FixtureData.smolBase])
        #expect(groups.contains { $0.id == "unsloth/Qwen3.8-9B-Instruct-GGUF" && $0.count == 2 })
        #expect(groups.map(\.count).reduce(0, +) == store.hits.count)
        #expect(HitGroup.groups(of: store.hits, grouped: false).count == store.hits.count)
    }

    @Test("A model's details keep its other editions apart from other models")
    func related() {
        let model = FixtureData.hubModel(FixtureData.smolBase)
        #expect(model.otherEditions.map(\.id) == [FixtureData.smolGGUF, FixtureData.smolMLX])
        #expect(model.otherModels.map(\.id) == ["example-lab/SmolLM2-135M-Instruct-Coder-GGUF"])
    }

    @Test("Repositories of a daemon that names no family are not one model")
    func olderDaemon() {
        let models = FixtureData.models.map { model in
            var model = model
            model.family = Family(key: "", organisation: "", name: "")
            return model
        }
        #expect(LibraryRow.rows(of: models, grouped: true).allSatisfy { !$0.isFamily })
    }
}
