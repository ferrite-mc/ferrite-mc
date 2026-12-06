//! Runtime locator and first-launch bootstrapper for Mojang's `vanilla/<GAME_VERSION>/generated` data.
//!
//! Delegated to the standalone [`ferrite_fetch`] crate so both `cargo run -p ferrite-fetch`
//! (before `ferrite-data` compiles) and `ferrite-server` first-launch auto-extraction share one
//! single Rust implementation with zero Python dependency.

pub use ferrite_fetch::ensure_vanilla_generated;
