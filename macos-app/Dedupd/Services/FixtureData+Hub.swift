import DedupdClient
import Foundation

/// The canned daemon's view of Hugging Face and its download queue.
extension FixtureData {
    // MARK: - Search

    private static func hit(
        _ repo: String,
        formats: [String],
        parameters: UInt64,
        downloads: UInt64,
        likes: UInt64,
        license: String = "apache-2.0",
        base: String? = nil
    ) -> SearchHit {
        let local = models.first { $0.repo == repo }
        let meta = meta(
            repo, formats: formats, parameters: parameters, license: license, downloads: downloads, likes: likes, base: base
        )
        return SearchHit(
            id: repo,
            family: familyOf(name: sources.name(repo), meta: meta),
            meta: meta,
            archived: local != nil,
            apps: local?.appNames ?? [],
            downloading: false,
            fit: estimate(
                formats: formats, parameters: parameters,
                runsIn: running(judged(repo, formats: formats, stored: false).usableBy)
            )
        )
    }

    static let hits: [SearchHit] = [
        hit(smolGGUF, formats: ["gguf"], parameters: 134_515_008, downloads: 104_300, likes: 61, base: smolBase),
        hit(
            "unsloth/Qwen3.8-9B-Instruct-GGUF", formats: ["gguf"], parameters: 9_100_000_000, downloads: 912_000,
            likes: 540, base: "Qwen/Qwen3.8-9B-Instruct"
        ),
        hit(
            "mlx-community/Qwen3.8-9B-Instruct-4bit", formats: ["mlx", "safetensors"], parameters: 9_100_000_000,
            downloads: 71_400, likes: 96, base: "Qwen/Qwen3.8-9B-Instruct"
        ),
        hit(deepSeek, formats: ["gguf"], parameters: 284_000_000_000, downloads: 48_200, likes: 310, license: "mit"),
        hit(
            "bartowski/Gemma-4-12B-it-GGUF", formats: ["gguf"], parameters: 12_200_000_000, downloads: 388_000,
            likes: 271, license: "gemma"
        ),
        hit(
            smolMLX, formats: ["mlx", "safetensors"], parameters: 134_515_008, downloads: 9100, likes: 12, base: smolBase
        ),
        hit(
            smolBase, formats: ["safetensors", "onnx"], parameters: 134_515_008,
            downloads: 2_410_000, likes: 302
        ),
    ]

    /// The canned daemon's sources: Hugging Face as the real one gives it,
    /// and a made-up second one.
    static let sources = ModelSources(all: [
        ModelSource(
            id: "huggingface", title: "Hugging Face", host: "",
            webHosts: ["huggingface.co", "www.huggingface.co", "hf.co", "www.hf.co"], modelsUnder: "",
            sorts: [.trending, .downloads, .likes, .modified, .created], ownOrder: "Trending", unsupported: [], cache: nil
        ),
        ModelSource(
            id: "example", title: "Example Hub", host: "models.example",
            webHosts: ["models.example", "www.models.example"], modelsUnder: "models",
            sorts: [.trending, .downloads, .likes, .modified], ownOrder: "Default order",
            unsupported: [UnsupportedSite(host: "old.models.example", title: "Example Hub's old site")],
            cache: ToolCache(title: "Example cache", shortTitle: "EX cache", tools: "Example Hub's own tools")
        ),
    ])

    /// What the canned sources other than Hugging Face have: one model each.
    static let otherHits: [SearchHit] = sources.all.filter { !$0.host.isEmpty }.map { source in
        hit(
            source.named("unsloth/Qwen3.8-9B-Instruct-GGUF"), formats: ["gguf"], parameters: 9_100_000_000,
            downloads: 365_000, likes: 237, base: "Qwen/Qwen3.8-9B-Instruct"
        )
    }

    static let moreHits: [SearchHit] = [
        hit(
            "bartowski/Phi-5-mini-instruct-GGUF", formats: ["gguf"], parameters: 3_800_000_000, downloads: 204_000,
            likes: 133, license: "mit", base: "microsoft/Phi-5-mini-instruct"
        ),
        hit(
            "mlx-community/Phi-5-mini-instruct-8bit", formats: ["mlx", "safetensors"], parameters: 3_800_000_000,
            downloads: 18_300, likes: 22, license: "mit", base: "microsoft/Phi-5-mini-instruct"
        ),
    ]

    // MARK: - One model

    private static let quants: [(String, UInt64)] = [
        ("Q2_K", 88_200_000), ("Q3_K_M", 93_500_000), ("Q4_K_M", 105_450_000), ("Q5_K_M", 112_100_000),
        ("Q6_K", 138_400_000), ("Q8_0", 144_800_000),
    ]

    /// The bits a weight takes in each quantization of a large model.
    private static let bitsPerWeight = [
        "Q2_K": 2.6, "Q3_K_M": 3.9, "Q4_K_M": 4.9, "Q5_K_M": 5.7, "Q6_K": 6.6, "Q8_0": 8.5,
    ]

    /// A GGUF repository's quantizations and their sizes. The listed sizes
    /// are those of the 135M model; a larger one's follow its parameters.
    static func sizes(parameters: UInt64) -> [(String, UInt64)] {
        guard parameters >= 1_000_000_000 else { return quants }
        return quants.map { quant, bytes in
            (quant, bitsPerWeight[quant].map { UInt64(Double(parameters) * $0 / 8) } ?? bytes)
        }
    }

    /// The repositories made from the same base model: the other editions of
    /// this one, and a training of it that is a model of its own.
    private static func related(to repo: String, meta: ModelMeta) -> [SearchHit] {
        let family = familyOf(name: sources.name(repo), meta: meta)
        let editions = (hits + moreHits).filter { $0.id != repo && $0.family.key == family.key }
        let tuned = hit(
            "example-lab/\(family.name)-Coder-GGUF", formats: ["gguf"], parameters: meta.parameters ?? 134_515_008,
            downloads: 5200, likes: 18, base: "\(family.organisation)/\(family.name)"
        )
        return editions + [tuned]
    }

    /// Whether the canned provider or the canned library has the repository.
    static func isKnown(_ repo: String) -> Bool {
        (hits + moreHits + otherHits).contains { $0.id == repo } || models.contains { $0.repo == repo }
    }

    /// A repository as the provider has it, with what this Mac has of it
    /// from the library the daemon holds now.
    static func hubModel(
        _ repo: String, downloading: Bool = false, library: [LibraryModel] = models, offloaded: Bool = false
    ) -> HubModel {
        let hit = (hits + moreHits + otherHits).first { $0.id == repo }
        let local = library.first { $0.repo == repo }
        // In the store, not only on the archive disk.
        let inStore = local.map { !$0.isArchived } ?? false
        // Its weights too: a clean-up may have moved those off this Mac.
        let weights = inStore && !(local.map { weightsAway($0, offloaded: offloaded) } ?? false)
        let meta = local?.meta ?? hit?.meta ?? self.meta(repo, formats: ["gguf"], parameters: 134_515_008)
        let name = repo.split(separator: "/").last.map(String.init) ?? repo
        let isGGUF = meta.formats.contains("gguf")
        let variants: [Variant]
        let files: [HubFile]
        if isGGUF {
            let stem = name.replacingOccurrences(of: "-GGUF", with: "")
            let listed = sizes(parameters: meta.parameters ?? 0).map { quant, bytes in
                // The one this Mac holds has the size the library says.
                let held = inStore && quant == "Q4_K_M" && (meta.parameters ?? 0) >= 1_000_000_000
                return (quant, held ? local?.storedBytes ?? bytes : bytes)
            }
            variants = listed.map { quant, bytes in
                let here = inStore && quant == "Q4_K_M"
                let judged = judged(repo, formats: meta.formats, stored: here)
                return Variant(
                    kind: .gguf, format: judged.format, name: quant, spec: "\(repo):\(quant)", files: 4,
                    bytes: bytes, storedBytes: here ? bytes : 0, weightsStored: here, usableBy: judged.usableBy,
                    placedIn: here ? local?.appNames ?? [] : [], decisions: judged.decisions, copies: copies,
                    fit: fit(bytes, runsIn: running(judged.usableBy)),
                    recommended: quant == "Q4_K_M" && fit(bytes).state == .fits && !judged.usableBy.isEmpty,
                    shortOfDisk: 0
                )
            }
            files = listed.map { quant, bytes in
                HubFile(
                    path: "\(stem)-\(quant).gguf", size: bytes, sha256: sha(quant), lfs: true,
                    stored: inStore && quant == "Q4_K_M"
                )
            } + [
                HubFile(path: "README.md", size: 6120, sha256: nil, lfs: false, stored: inStore),
                HubFile(path: "config.json", size: 720, sha256: nil, lfs: false, stored: inStore),
            ]
        } else {
            let bytes: UInt64 = local?.storedBytes ?? 5_420_000_000
            let judged = judged(repo, formats: meta.formats, stored: inStore)
            variants = [
                Variant(
                    kind: .files, format: judged.format, name: "all files", spec: repo, files: 8, bytes: bytes,
                    storedBytes: weights ? bytes : (inStore ? bytes - offloadBytes : 0), weightsStored: weights,
                    usableBy: judged.usableBy,
                    placedIn: local?.appNames ?? [], decisions: judged.decisions, copies: copies,
                    fit: fit(bytes, runsIn: running(judged.usableBy)), recommended: false, shortOfDisk: 0
                ),
            ]
            files = [
                HubFile(
                    path: "model.safetensors", size: bytes - 4_000_000, sha256: sha("model.safetensors"), lfs: true,
                    stored: weights
                ),
                HubFile(path: "tokenizer.json", size: 3_990_000, sha256: nil, lfs: false, stored: inStore),
                HubFile(path: "config.json", size: 1200, sha256: nil, lfs: false, stored: inStore),
            ]
        }
        var detailed = meta
        detailed.usedStorage = files.map(\.size).reduce(0, +)
        return HubModel(
            id: repo,
            family: familyOf(name: sources.name(repo), meta: detailed),
            commit: local?.commit ?? revision(of: repo),
            fromArchive: false,
            meta: detailed,
            files: files,
            variants: variants,
            related: related(to: repo, meta: detailed),
            readme: readme,
            archived: local != nil,
            apps: local?.apps ?? [],
            downloading: downloading,
            infoJson: #"{"id":"\#(repo)","pipeline_tag":"text-generation","private":false,"gated":false,"#
                + #""downloads":\#(meta.downloads ?? 0)}"#
        )
    }

    // MARK: - Downloads

    static func job(
        id: Int64,
        request: PullRequest,
        state: JobState,
        total: UInt64 = 144_800_000,
        done: UInt64 = 0,
        speed: UInt64 = 0,
        detail: String? = nil,
        notTakenBy: [ModelApp: String] = [:],
        findings: [Finding] = []
    ) -> Job {
        let named = request.model.split(separator: "@", maxSplits: 1).map(String.init)
        let parts = (named.first ?? request.model).split(separator: ":", maxSplits: 1).map(String.init)
        let finished = state == .done
        return Job(
            id: id,
            model: request.model,
            repo: parts.first ?? request.model,
            revision: named.count > 1 ? named[1] : "main",
            quant: parts.count > 1 ? parts[1] : nil,
            include: request.include,
            apps: request.apps,
            offline: request.offline,
            kind: request.kind,
            asked: request.kind,
            state: state,
            detail: detail,
            waitUntil: nil,
            commit: "09816acd5d99c8a1c1b2f6d0d0a1b2c3d4e5f607",
            bytesTotal: total,
            bytesDone: finished ? total : done,
            speed: speed,
            filesTotal: 4,
            filesDone: finished ? 4 : (done > 0 ? 3 : 0),
            activated: finished ? request.apps.filter { notTakenBy[$0] == nil } : [],
            notActivated: finished
                ? notTakenBy.sorted { $0.key.name < $1.key.name }.map { NotActivated(app: $0.key, reason: $0.value, temporary: false) }
                : [],
            notes: [],
            findings: findings,
            checkedBefore: state == .queued ? nil : check(request, findings),
            checkedAfter: state == .done ? check(request, findings) : nil,
            overridable: state == .needsAttention && findings.hasForbidden,
            overridden: false,
            // The daemon offers no Try Again for a job the audit refused.
            actions: jobActions(state: state).filter { !($0 == .retry && findings.hasForbidden) },
            createdAt: 1_794_003_000 + id,
            updatedAt: 1_794_003_600 + id,
            finishedAt: finished ? 1_794_003_600 + id : nil
        )
    }

    /// What one look at the files of a canned download covered: its four
    /// files by name and header, and what Hugging Face said (it is not asked
    /// when the request is offline). No virus scanner is there.
    static func check(_ request: PullRequest, _ findings: [Finding]) -> SafetyCheck {
        SafetyCheck(
            at: 1_794_003_000, files: 4, findings: UInt32(findings.count), scanFiles: 0, scanMissed: 0, scanner: .absent,
            signaturesAt: nil, hub: request.offline ? .notAsked : .clean
        )
    }

    /// The queue of the daemon that is in the middle of a download.
    static let jobs: [Job] = [
        job(
            id: 7,
            request: PullRequest(model: "\(smolGGUF):Q8_0", apps: [.bionic, .ollama]),
            state: .downloading,
            total: 106_070_000,
            done: 41_940_000,
            speed: 11_800_000
        ),
        job(
            id: 6,
            request: PullRequest(model: "unsloth/Qwen3.8-9B-Instruct-GGUF:Q4_K_M", apps: [.ollama]),
            state: .queued,
            total: 5_630_000_000
        ),
        job(
            id: 5,
            request: PullRequest(model: "meta-llama/Llama-5-8B-Instruct", apps: [.huggingFace]),
            state: .needsAttention,
            total: 0,
            detail: "Hugging Face asks you to accept the model's terms first (gated repository)."
        ),
        job(
            id: 4,
            // A download that finished: its model is in the library, in the
            // app it was activated in.
            request: PullRequest(model: qwen, apps: [.bionic]),
            state: .done,
            total: 16_080_000_000
        ),
    ]

    /// An activation of a stored model that stopped: asked with `dedupd
    /// activate`, which uses only what is kept, and a small file is not.
    static let stoppedActivation = job(
        id: 8,
        request: PullRequest(model: qwen, apps: [.ollama], offline: true, kind: .activation),
        state: .needsAttention,
        total: 0,
        detail: "1 files are not in the store, and it was asked to use only what is kept (first: README.md)"
    )

    /// A download the audit refused before it fetched any weights: bytes
    /// after the last tensor of the file.
    static let refusedDownload = job(
        id: 9,
        request: PullRequest(model: "example/Tiny-Chat-GGUF:Q4_K_M", apps: [.ollama]),
        state: .needsAttention,
        total: 0,
        detail: "Not downloaded: Tiny-Chat-Q4_K_M.gguf has 4096 bytes after its last tensor, which no loader reads. "
            + "dedupd does not download a model with a problem like this unless you choose to, in the app.",
        findings: [
            Finding(level: .forbidden, kind: .bytesAfterTensors, file: "Tiny-Chat-Q4_K_M.gguf", amount: 4096, name: ""),
        ]
    )

    static func jobDetail(_ job: Job) -> JobDetail {
        let weights = job.bytesTotal > 10_000 ? job.bytesTotal - 10_000 : job.bytesTotal
        let stage: FileStage = switch job.state {
        case .done: .stored
        case .downloading: .downloading
        default: .waiting
        }
        let name = job.repo.split(separator: "/").last.map(String.init) ?? job.repo
        return JobDetail(
            job: job,
            files: [
                JobFile(
                    path: job.quant.map { "\(name)-\($0).gguf" } ?? "model.safetensors",
                    size: weights,
                    done: min(weights, job.bytesDone),
                    stage: stage,
                    sha256: sha(job.model),
                    gitOid: String(sha(job.model).prefix(40))
                ),
                JobFile(
                    path: "README.md", size: 6120, done: job.bytesDone > 0 ? 6120 : 0,
                    stage: job.bytesDone > 0 ? .stored : .waiting, sha256: nil, gitOid: String(sha("README.md").prefix(40))
                ),
                JobFile(
                    path: "config.json", size: 720, done: job.bytesDone > 0 ? 720 : 0,
                    stage: job.bytesDone > 0 ? .stored : .waiting, sha256: nil, gitOid: String(sha("config.json").prefix(40))
                ),
            ],
            events: [
                JobEvent(at: job.createdAt, text: "Queued"),
                JobEvent(at: job.createdAt + 2, text: "Found 4 files at revision 09816acd5d99"),
                JobEvent(at: job.updatedAt, text: job.detail ?? job.state.title),
            ]
        )
    }
}

extension FixtureData {
    /// One thing that happened, before it gets an id and a time.
    struct Happened {
        var action: ActivityAction
        var repo: String
        var app: ModelApp?
        var ok: Bool
        var text: String
    }

    /// What happened to the canned models lately, newest first, in the
    /// daemon's own sentences. It agrees with the library: what was
    /// activated is in that app, what was restored is in no app.
    static let activity: [ActivityEntry] = {
        let happened: [Happened] = [
            Happened(action: .activate, repo: nemotron, app: .ollama, ok: false,
                     text: "Ollama 0.40.16 can't run this model: it doesn't run 6-bit MLX layers."),
            Happened(action: .activate, repo: nemotron, app: .bionic, ok: true, text: "Activated in Bionic"),
            Happened(action: .restore, repo: smolMLX, app: nil, ok: true,
                     text: "Restored: 8 files, 79.22 MB"),
            Happened(action: .archive, repo: smolMLX, app: nil, ok: true,
                     text: "Archived to Archive: 8 files, 79.22 MB freed on this Mac"),
            Happened(action: .deactivate, repo: smolGGUF, app: .huggingFace, ok: true,
                     text: "Deactivated in the Hugging Face cache"),
            Happened(action: .activate, repo: smolGGUF, app: .ollama, ok: true, text: "Activated in Ollama"),
        ]
        return happened.enumerated().map { index, entry in
            ActivityEntry(
                id: Int64(100 - index),
                at: 1_794_003_600 - Int64(index) * 5_400,
                action: entry.action,
                repo: entry.repo,
                app: entry.app,
                ok: entry.ok,
                text: entry.text
            )
        }
    }()
}

extension FixtureData {
    /// An app's name inside one of the daemon's sentences ("Activated in
    /// the Hugging Face cache"), as `App::title` gives it.
    static func inSentence(_ app: ModelApp) -> String {
        sources.inSentence(app)
    }

    /// A job's state in a sentence. Case by case, as `JobState::as_str`
    /// names them, with its `_` as a space: a renamed case then fails to
    /// build instead of reading wrong.
    static func stateWords(_ state: JobState) -> String {
        switch state {
        case .queued: "queued"
        case .resolving: "resolving"
        case .checking: "checking"
        case .downloading: "downloading"
        case .verifying: "verifying"
        case .placing: "placing"
        case .done: "done"
        case .paused: "paused"
        case .waitingServer: "waiting server"
        case .waitingNetwork: "waiting network"
        case .needsAttention: "needs attention"
        case .cancelled: "cancelled"
        }
    }

    /// The queue's refusal of an action a job's state does not allow, in
    /// the daemon's words (`not_now` in the core's queue).
    static func notNow(_ id: Int64, _ state: JobState, _ action: JobAction) -> String {
        let named = stateWords(state)
        let done = switch action {
        case .pause: "paused"
        case .resume, .retry: "continued"
        case .start: "started ahead of the queue"
        case .cancel: "cancelled"
        case .remove: "removed"
        }
        return "download \(id) is \(named); it cannot be \(done) now"
    }

    /// The refusal of an archive or restore while the model has a job that
    /// is not finished (`archive::busy` in the core).
    static func busy(_ repo: String) -> String {
        "\(repo) has a download or activation that is not finished (also when it is paused or "
            + "needs attention); let it finish or cancel it first"
    }

    /// "1 file", "8 files": how the daemon counts in a sentence.
    static func counted(_ files: UInt64) -> String {
        files == 1 ? "1 file" : "\(files) files"
    }

    /// The canned daemon's clock, in seconds since 1970.
    static let now: Int64 = 1_794_003_600

    /// Two models starred in dedupd and one liked on Hugging Face, by an
    /// account with no personal name.
    static let favorites = Favorites(
        favorites: [
            Favorite(repo: "unsloth/Qwen3.8-9B-Instruct-GGUF", addedAt: now - 600, source: .huggingFace),
            Favorite(repo: smolGGUF, addedAt: now - 7_200, source: .dedupd),
            Favorite(repo: "bartowski/Gemma-4-12B-it-GGUF", addedAt: now - 86_400, source: .dedupd),
        ],
        likes: LikesSync(hasToken: true, user: "example", syncedAt: now - 600, problem: nil)
    )
}
