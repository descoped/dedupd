import DedupdClient
import SwiftUI

// The right-click menus. Each offers what makes sense for the thing that was
// clicked, where it was clicked. The stores are handed in, because a menu is
// not given the window's environment.

/// Copy a model's name, and its page at its source.
struct NameItems: View {
    let repo: String
    let sources: ModelSources

    var body: some View {
        Button("Copy Name") {
            Pasteboard.copy(repo)
        }
        if let page = sources.page(repo) {
            Link("Show on \(sources.title(of: repo))", destination: page)
        }
    }
}

/// Star a model, or take the star off.
struct FavoriteItem: View {
    let repo: String
    let favorites: FavoritesStore

    var body: some View {
        let isFavorite = favorites.isFavorite(repo)
        Button(isFavorite ? "Remove from Favorites" : "Add to Favorites") {
            Task { await favorites.set(repo, favorite: !isFavorite) }
        }
    }
}

/// A model in the Library.
struct LibraryModelMenu: View {
    let model: LibraryModel
    let library: LibraryStore
    let daemon: DaemonStore
    let favorites: FavoritesStore
    let discover: DiscoverStore
    let navigation: Navigation
    /// Open the details, where an action shows its result or asks for more.
    let showDetails: () -> Void

    private var isMoving: Bool { daemon.moving?.running == true && daemon.moving?.repo == model.repo }

    /// The apps that can take the model and do not have it.
    private var absent: [ModelApp] {
        daemon.sources.apps(for: model.repo).filter { app in
            !model.apps.contains { $0.app == app } && (app.isCache || model.fit.runsIn.contains(app))
        }
    }

    var body: some View {
        ForEach(absent) { app in
            Button("Activate in \(daemon.sources.shortTitle(app))") {
                onModel {
                    if await !library.activate(in: app) {
                        showDetails()
                    }
                }
            }
            .disabled(isMoving)
        }
        ForEach(model.apps, id: \.app) { presence in
            Button("Deactivate from \(daemon.sources.shortTitle(presence.app))…") {
                onModel { await library.planRemoval(from: presence.app) }
            }
            .disabled(isMoving)
        }
        Divider()
        if model.isArchived {
            ForEach(library.storeChoices) { store in
                Button(library.storeChoices.count > 1 ? StoreWords.restoreChoice(store) : "Restore") {
                    onModel { await library.restore(into: library.storeChoices.count > 1 ? store.name : nil) }
                }
                .disabled(daemon.moving?.running == true || !ArchiveWords.canMove(daemon.status))
            }
        } else {
            Button("Archive…") {
                onModel { await library.planArchive() }
            }
            .disabled(daemon.moving?.running == true || !ArchiveWords.canMove(daemon.status))
        }
        Button("Check \(daemon.sources.title(of: model.repo))") {
            onModel {
                showDetails()
                await library.checkUpstream()
            }
        }
        Divider()
        FavoriteItem(repo: model.repo, favorites: favorites)
        Button("Show in Discover") {
            navigation.pane = .discover
            discover.open(model.repo)
        }
        NameItems(repo: model.repo, sources: daemon.sources)
        Divider()
        Button("Delete…", role: .destructive) {
            Task { await library.planDelete(model.repo) }
        }
        .disabled(daemon.moving?.running == true)
    }

    /// Select the model that was clicked, then act on it.
    private func onModel(_ work: @escaping () async -> Void) {
        library.selection = model.id
        Task { await work() }
    }
}

/// A model as Hugging Face lists it: a search result or a favorite.
struct HubModelMenu: View {
    let repo: String
    /// dedupd has it on this Mac or in an archive.
    let isKept: Bool
    let library: LibraryStore
    let discover: DiscoverStore
    let daemon: DaemonStore
    let favorites: FavoritesStore
    let settings: AppSettings
    let navigation: Navigation
    let showDetails: () -> Void

    var body: some View {
        if isKept {
            Button("Show in Library") {
                library.select(repo: repo)
                navigation.pane = .library
            }
        } else {
            Button("Download Recommended") {
                discover.selection = repo
                Task {
                    let queued = await discover.downloadRecommended(repo) { variant in
                        settings.apps(for: variant.format, usable: variant.usableApps, known: daemon.apps)
                    }
                    if !queued {
                        showDetails()
                    }
                }
            }
            .disabled(daemon.apps.isEmpty)
        }
        Divider()
        FavoriteItem(repo: repo, favorites: favorites)
        NameItems(repo: repo, sources: daemon.sources)
        if isKept {
            Divider()
            Button("Delete…", role: .destructive) {
                Task { await library.planDelete(repo) }
            }
            .disabled(daemon.moving?.running == true)
        }
    }
}

/// A download in the queue.
struct DownloadMenu: View {
    let job: Job
    let library: LibraryStore
    let discover: DiscoverStore
    let daemon: DaemonStore
    let navigation: Navigation
    let override: OverrideStore

    var body: some View {
        ForEach(job.actions, id: \.self) { action in
            Button(action.title, systemImage: action.symbol) {
                Task { await daemon.act(action, on: job) }
            }
        }
        if job.overridable {
            Button(job.anywayTitle, systemImage: "nosign") {
                navigation.pane = .downloads
                override.begin(job)
            }
        }
        Divider()
        if job.state == .done {
            Button("Show in Library") {
                library.select(repo: job.repo)
                navigation.pane = .library
            }
        }
        Button("Show in Discover") {
            navigation.pane = .discover
            discover.open(job.repo)
        }
        NameItems(repo: job.repo, sources: daemon.sources)
    }
}
