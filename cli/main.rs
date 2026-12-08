//! Cataclysm: Bright Nights Mod Registry CLI.

mod autoupdate;
mod check_urls;
mod fetch;
mod generate;
mod github;
mod manifest;
mod validate;
mod yaml;

use clap::Parser;
use std::{fs, path::Path, path::PathBuf, process::ExitCode};

const MANIFESTS: &str = "registry-index/manifests";

#[derive(Parser)]
#[command(name = "registry", version, about)]
enum Cli {
    /// Generate JSON index and Markdown table from manifest files
    Generate {
        #[arg(default_value = MANIFESTS)]
        manifest_dir: PathBuf,
        #[arg(default_value = "registry-index/generated")]
        output_dir: PathBuf,
        /// Show verbose output
        #[arg(short, long)]
        verbose: bool,
    },
    /// Fetch modinfo.json files from a GitHub repository and generate manifests
    Fetch(fetch::Args),
    /// Check manifest files for structural and content validity
    Validate {
        #[arg(default_value = MANIFESTS)]
        target: PathBuf,
        /// Only show summary, not individual file results (always on)
        #[arg(short, long)]
        quiet: bool,
        /// Reformat valid manifests with sorted keys
        #[arg(short, long)]
        write: bool,
    },
    /// Check that manifest URLs (download, icon and modinfo) are reachable
    CheckUrls {
        #[arg(default_value = MANIFESTS)]
        target: PathBuf,
    },
    /// Check for new versions and update mod manifests
    Autoupdate {
        #[arg(default_value = MANIFESTS)]
        target: PathBuf,
        /// For tag-based manifests: populate previous_releases from all tags and pin current version/source to the latest tag
        #[arg(long)]
        history: bool,
        /// Only update manifests that use tag-based autoupdate
        #[arg(long)]
        tag_only: bool,
    },
}

/// Manifest candidates (`.yaml`, `.yml`, `.json`) directly inside `dir`, in directory order.
pub fn manifest_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok(entries
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| !t.is_dir()))
        .map(|e| e.path())
        .filter(|p| [".yaml", ".yml", ".json"].iter().any(|ext| p.to_string_lossy().ends_with(ext)))
        .collect())
}

fn main() -> ExitCode {
    let result = match Cli::parse() {
        Cli::Generate { manifest_dir, output_dir, verbose } => {
            if verbose {
                println!(
                    "Generating from {} to {}...",
                    manifest_dir.display(),
                    output_dir.display()
                );
            }
            generate::run(&manifest_dir, &output_dir).map(|()| {
                println!("\nDone!");
                true
            })
        }
        Cli::Fetch(args) => fetch::run(args),
        Cli::Validate { target, quiet: _, write } => validate::run(&target, write),
        Cli::CheckUrls { target } => check_urls::run(&target),
        Cli::Autoupdate { target, history, tag_only } => {
            let github = github::GitHub::new(github::token(), "BN-Mod-Registry/1.0", 4);
            autoupdate::Updater::new(github).run(&target, history, tag_only)
        }
    };
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("Error: {error}");
            ExitCode::FAILURE
        }
    }
}
