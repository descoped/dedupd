//! What a model's files say about whether it is safe to take in, judged
//! from the files alone: nothing is executed, unpickled or rendered, and
//! the weights themselves are never read.
//!
//! Each format has its own module. A check returns typed
//! [`Finding`]s (`dedupd_api::audit`); the app words them. The rule for the
//! levels: a [`Level::Forbidden`] finding is a fact no ordinary model has,
//! and a [`Level::Caution`] one is a doubt or something that could not be
//! checked.

pub mod gguf;
pub mod listing;
pub mod safetensors;
pub mod template;
pub mod words;

pub use dedupd_api::audit::{Finding, Kind, Level, worst};

/// What the tensors of a file cover, given where each one starts and ends:
/// the end of the farthest, and the bytes between them that belong to none,
/// beyond the padding that brings the next one to `alignment`.
fn covered(mut spans: Vec<[u64; 2]>, alignment: u64) -> (u64, u64) {
    spans.sort_unstable();
    let (mut end, mut between) = (0u64, 0u64);
    for [from, to] in spans {
        let next = end.checked_next_multiple_of(alignment).unwrap_or(end);
        between = between.saturating_add(from.saturating_sub(next));
        end = end.max(to);
    }
    (end, between)
}

#[cfg(test)]
mod robust;
