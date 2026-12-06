//! CLI entrypoint for extracting official Minecraft vanilla data into `vanilla/<version>/generated`.
//!
//! Usage:
//!   `cargo run -p ferrite-fetch -- [version] [--force] [--root <dir>]`

use std::path::PathBuf;

use anyhow::bail;
use ferrite_fetch::{FetchOptions, fetch_vanilla};
use ferrite_protocol::GAME_VERSION;

fn print_usage() {
    eprintln!(
        "Usage: ferrite-fetch [version] [--force] [--root <dir>]\n\
         \n\
         Downloads the official Minecraft server jar (default: {GAME_VERSION}) and runs\n\
         Mojang's data generator + Ferrite's local Java extractors using an installed\n\
         Java 25+ JDK.\n\
         \n\
         Options:\n\
           --force         Re-extract even if vanilla/<version>/generated/.complete exists\n\
           --root <dir>    Output workspace root (default: current directory)\n\
           -h, --help      Show this help"
    );
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_target(false)
        .init();

    let mut opts = FetchOptions::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                print_usage();
                return Ok(());
            }
            "--force" => opts.force = true,
            "--root" => {
                let Some(dir) = args.next() else {
                    bail!("--root requires a directory argument");
                };
                opts.root_dir = PathBuf::from(dir);
            }
            other if other.starts_with('-') => {
                print_usage();
                bail!("unknown option: {other}");
            }
            version => opts.version = version.to_string(),
        }
    }

    let gen_dir = fetch_vanilla(&opts, None).await?;
    println!("ok: {}", gen_dir.display());
    Ok(())
}
