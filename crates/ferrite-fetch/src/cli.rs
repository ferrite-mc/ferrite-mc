//! Command line of the vanilla data extractor, shared by `ferrite-fetch` and
//! `ferrite-server fetch`.

use std::path::PathBuf;

use anyhow::bail;
use ferrite_protocol::GAME_VERSION;

use crate::{FetchOptions, fetch_vanilla};

fn print_usage() {
    eprintln!(
        "Usage: ferrite-server fetch [version] [--force] [--root <dir>]\n\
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

/// Parses `args` (without the program name) and extracts the vanilla data.
pub async fn run(mut args: impl Iterator<Item = String>) -> anyhow::Result<()> {
    let mut opts = FetchOptions::default();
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
