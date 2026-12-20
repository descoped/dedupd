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

#[cfg(test)]
mod robust;
