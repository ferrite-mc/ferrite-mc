//! Development bootstrap: `ferrite-server` cannot be built before `vanilla/` exists, so the
//! extractor also builds on its own.
//!
//! Usage:
//!   `cargo run -p ferrite-fetch -- [version] [--force] [--root <dir>]`

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_target(false)
        .init();

    ferrite_fetch::cli::run(std::env::args().skip(1)).await
}
