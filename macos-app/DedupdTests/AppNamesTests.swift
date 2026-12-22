import DedupdClient
import Testing

@testable import Dedupd

@Suite("The apps there are, and what they are called")
struct AppNamesTests {
    private let here = "modelscope.cn/org/r"

    @Test("The cache of a source's tools is called what the source calls it")
    func names() {
        #expect(realSources.title(.sourceCache) == "ModelScope cache")
        #expect(realSources.inSentence(.sourceCache) == "the ModelScope cache")
        #expect(realSources.list([.bionic, .sourceCache]) == "Bionic and MS cache")
        #expect(realSources.badge(.sourceCache) == "MS" && realSources.badge(.huggingFace) == "HF")
        #expect(realSources.badge(.ollama) == "Ollama" && realSources.inSentence(.ollama) == "Ollama")
        #expect(realSources.detail(.sourceCache) == "modelscope, mlx_lm and vLLM")
    }

    @Test("A model is offered the cache of its own source and no other")
    func perModel() {
        #expect(realSources.apps(for: "org/r") == [.bionic, .ollama, .huggingFace])
        #expect(realSources.apps(for: here) == [.bionic, .ollama, .sourceCache])
        #expect(realSources.apps(for: "registry.ollama.ai/library/r") == [.bionic, .ollama])
    }

    @Test("Without a source that has a cache there is no such app")
    func leftOut() {
        let plain = ModelSources(all: [realSources.all[0]])
        #expect(realSources.apps == ModelApp.allCases)
        #expect(plain.apps == [.bionic, .ollama, .huggingFace])
        #expect(plain.apps(for: here) == [.bionic, .ollama])
        // Before the daemon has named its sources, a plain name is Hugging Face's.
        #expect(ModelSources().apps(for: "org/r") == [.bionic, .ollama, .huggingFace])
        #expect(ModelSources().apps(for: here) == [.bionic, .ollama])
    }

    @Test("The canned daemon refuses a cache the models of another source, as the real one does")
    func canned() throws {
        let judged = FixtureData.judged("org/r", formats: ["gguf"], stored: true)
        #expect(judged.usableBy == [.bionic, .ollama, .huggingFace])
        let there = FixtureData.judged("models.example/org/r", formats: ["gguf"], stored: true)
        #expect(there.usableBy == [.bionic, .ollama, .sourceCache])
        let refused = try #require(there.decisions.first { $0.app == .huggingFace })
        #expect(refused.reason.hasSuffix("goes into the Example cache"))
    }

    @Test("Downloads go to a cache only when no app runs the format")
    func defaults() {
        #expect(FixtureData.apps.defaultApps(for: .gguf) == [.bionic, .ollama])
        #expect(FixtureData.apps.defaultApps(for: .other) == [.huggingFace, .sourceCache])
    }
}
