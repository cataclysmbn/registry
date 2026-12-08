//! Checks manifest files and optionally rewrites valid ones in canonical YAML formatting.

use crate::manifest::{Checked, parse_yaml};
use std::{fs, path::Path};

/// Returns whether the file is a valid manifest and whether it was rewritten.
fn check(path: &Path, write: bool) -> Result<(bool, bool), String> {
    let content = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let value = parse_yaml(&content)?;
    let valid = serde_json::from_value::<Checked>(value.clone()).is_ok();
    let formatted = crate::yaml::stringify(&value);
    let rewrite = write && valid && formatted != content;
    if rewrite {
        fs::write(path, formatted).map_err(|e| e.to_string())?;
    }
    Ok((valid, rewrite))
}

/// Prints only the summary for a directory, like the TypeScript CLI, where `--quiet` was always on.
pub fn run(target: &Path, write: bool) -> Result<bool, String> {
    if !fs::metadata(target).map_err(|e| e.to_string())?.is_dir() {
        return check(target, write).map(|(valid, _)| valid);
    }
    let (mut total, mut valid, mut errors, mut skipped, mut written) = (0, 0, 0, 0, 0);
    for path in crate::manifest_files(target)? {
        if path.file_name().unwrap_or_default().to_string_lossy().starts_with(['_', '.']) {
            skipped += 1;
            continue;
        }
        total += 1;
        match check(&path, write) {
            Ok((true, rewritten)) => {
                (valid, written) = (valid + 1, written + usize::from(rewritten))
            }
            Ok((false, _)) => errors += 1,
            Err(error) => {
                eprintln!("Error processing {}: {error}", path.display());
                errors += 1;
            }
        }
    }
    println!("\nSummary:\n  Total: {total}\n  Valid: {valid}\n  Errors: {errors}");
    if skipped > 0 {
        println!("  Skipped: {skipped} (example files)");
    }
    if write && written > 0 {
        println!("  Reformatted: {written}");
    }
    Ok(errors == 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::tests::manifest;
    use serde_json::json;

    #[test]
    fn counts_and_rewrites() {
        let dir = tempfile::tempdir().unwrap();
        let yaml = crate::yaml::stringify(&manifest(json!({})));
        fs::write(dir.path().join("good.yaml"), &yaml).unwrap();
        fs::write(
            dir.path().join("messy.yml"),
            yaml.replace("author:\n  - Test Author", "author: [Test Author]"),
        )
        .unwrap();
        fs::write(dir.path().join("bad.yaml"), "schema_version: \"1.0\"\nid: x\n").unwrap();
        fs::write(dir.path().join("broken.json"), "a: [\n").unwrap();
        fs::write(dir.path().join("_example.yaml"), "x: 1\n").unwrap();
        fs::write(dir.path().join("README.md"), "ignored").unwrap();

        assert!(!run(dir.path(), true).unwrap());
        assert_eq!(fs::read_to_string(dir.path().join("messy.yml")).unwrap(), yaml);
        assert_eq!(
            fs::read_to_string(dir.path().join("bad.yaml")).unwrap(),
            "schema_version: \"1.0\"\nid: x\n"
        );
        assert!(run(&dir.path().join("good.yaml"), false).unwrap());
        assert!(!run(&dir.path().join("bad.yaml"), false).unwrap());
        assert!(run(&dir.path().join("broken.json"), false).is_err());
        assert!(run(&dir.path().join("missing.yaml"), false).is_err());
    }
}
