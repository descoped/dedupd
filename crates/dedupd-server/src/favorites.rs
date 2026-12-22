//! The favorites, and bringing in the likes on Hugging Face: read in the
//! background once they are older than an hour, and on request.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use dedupd_api::favorites::Favorites;
use dedupd_core::favorites::{self, Kept};

use crate::{Server, epoch, held};

/// What the daemon holds for the favorites between calls.
#[derive(Default)]
pub(crate) struct State {
    /// Held while the file is read and written, so two changes do not undo
    /// each other.
    file: Mutex<()>,
    /// Set while the likes are being read.
    reading: AtomicBool,
}

fn answer(server: &Server, kept: &Kept) -> Favorites {
    kept.answer(signed_in(server))
}

fn signed_in(server: &Server) -> bool {
    let account = server.engine.providers.account();
    account.is_some_and(|a| a.signed_in())
}

/// Read the Hugging Face token again: signing in or out with `hf auth`
/// takes effect without a restart. A new token's likes are read at once,
/// asking Hugging Face whose it is.
pub(crate) fn refresh_token(server: &Arc<Server>) {
    let account = server.engine.providers.account();
    if !account.is_some_and(|a| a.refresh()) {
        return;
    }
    let now_has = signed_in(server);
    eprintln!(
        "dedupd: the Hugging Face token {}",
        if now_has { "changed" } else { "was removed" }
    );
    server.touch();
    if now_has {
        let server = server.clone();
        tokio::spawn(async move {
            if let Err(e) = sync(&server, true).await {
                eprintln!("dedupd: favorites: {e:#}");
            }
        });
    }
}

/// The favorites as they are.
pub(crate) fn current(server: &Server) -> Favorites {
    let _held = held(&server.favorites.file);
    answer(server, &Kept::load(&server.home))
}

/// Mark a model as a favorite, or no longer.
pub(crate) fn set(server: &Server, repo: &str, favorite: bool) -> anyhow::Result<Favorites> {
    let kept = {
        let _held = held(&server.favorites.file);
        favorites::set(
            &server.home,
            &server.engine.sources(),
            repo,
            favorite,
            epoch(),
        )?
    };
    server.touch();
    Ok(answer(server, &kept))
}

/// Clears `reading` when the reading ends, however it ends.
struct Reading<'a>(&'a AtomicBool);

impl Drop for Reading<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// Read the likes now. `by_hand` also asks Hugging Face again whose token
/// it is. A reading that is already going is not started twice. The
/// reading runs on its own task, so a caller that goes away (a request cut
/// off) does not cut it off.
pub(crate) async fn sync(server: &Arc<Server>, by_hand: bool) -> anyhow::Result<Favorites> {
    let task = server.clone();
    tokio::spawn(async move { read_now(&task, by_hand).await }).await?
}

async fn read_now(server: &Arc<Server>, by_hand: bool) -> anyhow::Result<Favorites> {
    if server.favorites.reading.swap(true, Ordering::SeqCst) {
        return Ok(current(server));
    }
    let _reading = Reading(&server.favorites.reading);
    let known = {
        let _held = held(&server.favorites.file);
        Kept::load(&server.home).user
    };
    let read = match server.engine.providers.account() {
        Some(account) => favorites::read_likes(account, known, by_hand).await,
        None => None,
    };
    let kept = read.map(|likes| {
        let _held = held(&server.favorites.file);
        favorites::record_likes(&server.home, likes, epoch())
    });
    match kept {
        Some(kept) => {
            let kept = kept?;
            server.touch();
            Ok(answer(server, &kept))
        }
        None => Ok(current(server)),
    }
}

/// Read the likes in the background when they are due.
pub(crate) fn sync_if_due(server: &Arc<Server>) {
    let due = signed_in(server) && {
        let _held = held(&server.favorites.file);
        Kept::load(&server.home).likes_due(epoch())
    };
    if due {
        let server = server.clone();
        tokio::spawn(async move {
            if let Err(e) = sync(&server, false).await {
                eprintln!("dedupd: favorites: {e:#}");
            }
        });
    }
}
