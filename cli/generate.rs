//! Generates `mods.json`, `mods.md`, per-mod JSON, the JSON Schema and the OpenAPI spec.

use crate::manifest::{Manifest, Timestamp, parse_manifest};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

const DEFAULT_ICON: &str =
    "https://raw.githubusercontent.com/cataclysmbn/Cataclysm-BN/main/gfx/app_icon/app-icon.svg";
/// JSON Schema of the valibot `ModManifest` (`toJsonSchema`, input mode).
/// `src/schema/parity_test.ts` fails when it differs from `src/schema/manifest.ts`.
const SCHEMA: &str = include_str!("mod_manifest.schema.json");

fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("git").arg("-C").arg(dir).args(args).output().ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// Loads valid manifests. Sets a missing `last_updated` to the manifest's last commit time in the
/// registry-index Git history, or to the current time for uncommitted files.
pub fn load(manifest_dir: &Path) -> Result<Vec<Manifest>, String> {
    let root =
        manifest_dir.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    match git(root, &["rev-parse", "--is-shallow-repository"]).as_deref() {
        None => return Err(format!("Cannot check Git history for {}", root.display())),
        Some("true") => {
            return Err(format!(
                "Git history for {} is shallow; fetch the full history before generating timestamps",
                root.display()
            ));
        }
        Some(_) => {}
    }
    let mut manifests = vec![];
    for path in crate::manifest_files(manifest_dir)? {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if name.starts_with('_') {
            continue;
        }
        match fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|c| parse_manifest(&c))
        {
            Ok(mut manifest) => {
                if manifest.last_updated.is_none() {
                    let relative =
                        Path::new(manifest_dir.file_name().unwrap_or_default()).join(&*name);
                    let relative = relative.to_string_lossy();
                    let committed = git(root, &["log", "-1", "--format=%cI", "--", &relative]);
                    manifest.last_updated = Some(
                        committed.and_then(|t| t.try_into().ok()).unwrap_or_else(Timestamp::now),
                    );
                }
                manifests.push(manifest);
            }
            Err(error) => eprintln!("Error loading {}: {error}", path.display()),
        }
    }
    Ok(manifests)
}

fn pretty(value: &impl serde::Serialize) -> String {
    serde_json::to_string_pretty(value).expect("manifests serialize to JSON") + "\n"
}

/// Sorts by display name in UTF-16 code unit order, like `@std/collections` `sortBy`.
fn sorted(manifests: &[Manifest]) -> Vec<&Manifest> {
    let mut sorted: Vec<_> = manifests.iter().collect();
    sorted.sort_by(|a, b| a.display_name.encode_utf16().cmp(b.display_name.encode_utf16()));
    sorted
}

/// Omits `previous_releases` from the list to keep `mods.json` small.
pub fn json_index(manifests: &[Manifest]) -> String {
    let list: Vec<_> = sorted(manifests)
        .into_iter()
        .map(|m| Manifest { previous_releases: None, ..m.clone() })
        .collect();
    pretty(&list)
}

pub fn markdown_table(manifests: &[Manifest]) -> String {
    let mut buffer = "# Cataclysm: Bright Nights Mod Registry\n\n\
        This is an automatically generated list of mods in the registry.\n\n\
        | | Name | Author | Version | Description |\n\
        |-|------|--------|---------|-------------|\n"
        .to_string();
    for m in sorted(manifests) {
        let icon = m.icon_url.as_deref().unwrap_or(DEFAULT_ICON);
        let description = m.short_description.replace('|', "\\|");
        let description = crate::manifest::js_trim(&description);
        buffer += &format!(
            "| ![Icon]({icon}) | [{}]({}) | {} | {} | {description} |\n",
            m.display_name,
            &*m.source.url,
            m.author.join(","),
            &*m.version,
        );
    }
    buffer
}

pub fn openapi() -> Value {
    let schema: Value = serde_json::from_str(SCHEMA).expect("embedded schema is JSON");
    let mut index_schema = schema.clone();
    if let Some(properties) = index_schema["properties"].as_object_mut() {
        properties.shift_remove("previous_releases");
    }
    if let Some(required) = index_schema["required"].as_array_mut() {
        required.retain(|key| key != "previous_releases");
    }
    json!({
        "openapi": "3.0.3",
        "info": {
            "title": "BN Mod Registry API",
            "description": "API for accessing Cataclysm: Bright Nights mod metadata. This is a static JSON API - all data is served from pre-generated files.",
            "version": "1.0.0",
            "license": {"name": "MIT", "url": "https://opensource.org/licenses/MIT"},
        },
        "servers": [{"url": "https://cataclysmbn.github.io/registry", "description": "Production"}],
        "paths": {
            "/generated/mods.json": {
                "get": {
                    "summary": "Get all mods",
                    "description": "Returns an array of all mod manifests in the registry, sorted alphabetically by display name. Note: this list omits previous_releases to save bandwidth.",
                    "operationId": "getMods",
                    "tags": ["Mods"],
                    "responses": {
                        "200": {
                            "description": "Successful response",
                            "content": {"application/json": {"schema": {"type": "array", "items": index_schema}}},
                        },
                    },
                },
            },
            "/generated/mods/{mod_id}.json": {
                "get": {
                    "summary": "Get a single mod",
                    "description": "Returns the manifest for a specific mod by its ID.",
                    "operationId": "getMod",
                    "tags": ["Mods"],
                    "parameters": [{
                        "name": "mod_id",
                        "in": "path",
                        "required": true,
                        "description": "The unique identifier of the mod",
                        "schema": {"type": "string", "pattern": "^[a-z0-9][a-z0-9_-]*$"},
                    }],
                    "responses": {
                        "200": {
                            "description": "Successful response",
                            "content": {"application/json": {"schema": schema}},
                        },
                        "404": {"description": "Mod not found"},
                    },
                },
            },
        },
        "components": {"schemas": {"ModManifest": schema}},
    })
}

pub fn run(manifest_dir: &Path, output_dir: &Path) -> Result<(), String> {
    let write = |path: &Path, content: String| {
        fs::write(path, content).map_err(|e| format!("{}: {e}", path.display()))
    };
    fs::create_dir_all(output_dir.join("mods")).map_err(|e| e.to_string())?;
    println!("Loading manifests from {}/", manifest_dir.display());
    let manifests = load(manifest_dir)?;
    println!("Found {} manifests", manifests.len());
    println!("Generating individual mod JSON files...");
    for m in &manifests {
        write(&output_dir.join("mods").join(format!("{}.json", &*m.id)), pretty(m))?;
    }
    write(&output_dir.join("mods.json"), json_index(&manifests))?;
    write(&output_dir.join("mods.md"), markdown_table(&manifests))?;
    write(&output_dir.join("mod_manifest.schema.json"), SCHEMA.into())?;
    write(&output_dir.join("openapi.json"), pretty(&openapi()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::tests::manifest;

    fn parse(patch: Value) -> Manifest {
        serde_json::from_value(manifest(patch)).unwrap()
    }

    #[test]
    fn index_sorts_by_display_name_and_drops_history() {
        let release = json!([{"version": "0.9.0", "source": manifest(json!({}))["source"]}]);
        let manifests = [
            parse(json!({"id": "b", "display_name": "b", "previous_releases": release})),
            parse(json!({"id": "a", "display_name": "B"})),
        ];
        let index: Vec<Value> = serde_json::from_str(&json_index(&manifests)).unwrap();
        assert_eq!(index.iter().map(|m| m["id"].as_str().unwrap()).collect::<Vec<_>>(), ["a", "b"]);
        assert!(index[1].get("previous_releases").is_none());
    }

    #[test]
    fn markdown_escapes_pipes() {
        let m = parse(json!({"short_description": " a | b ", "author": ["X", "Y"]}));
        let table = markdown_table(&[m]);
        let row = table.lines().last().unwrap();
        assert_eq!(
            row,
            format!(
                "| ![Icon]({DEFAULT_ICON}) | [Test Mod](https://github.com/test/test-mod/archive/refs/heads/main.zip) | X,Y | 1.0.0 | a \\| b |"
            )
        );
    }

    #[test]
    fn openapi_index_omits_previous_releases() {
        let spec = openapi();
        let items = &spec["paths"]["/generated/mods.json"]["get"]["responses"]["200"]["content"]["application/json"]
            ["schema"]["items"];
        assert!(items["properties"].get("previous_releases").is_none());
        assert!(
            spec["components"]["schemas"]["ModManifest"]["properties"]
                .get("previous_releases")
                .is_some()
        );
    }

    fn git_ok(args: &[&str], date: Option<&str>) {
        let mut command = Command::new("git");
        command.args(args).env_clear().env("PATH", std::env::var_os("PATH").unwrap_or_default());
        if let Some(date) = date {
            command.env("GIT_AUTHOR_DATE", date).env("GIT_COMMITTER_DATE", date);
        }
        let output = command.output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    }

    #[test]
    fn load_uses_git_time_and_rejects_shallow_history() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("source");
        let source_str = source.to_str().unwrap();
        let commit = |message: &str, date: &str| {
            let identity = [
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.org",
                "-c",
                "commit.gpgsign=false",
            ];
            git_ok(
                &[&["-C", source_str], &identity[..], &["commit", "-qm", message]].concat(),
                Some(date),
            );
        };
        git_ok(&["init", "-q", source_str], None);
        fs::create_dir(source.join("manifests")).unwrap();
        fs::write(source.join("manifests/example_mod.json"), manifest(json!({})).to_string())
            .unwrap();
        fs::write(source.join("manifests/_example.yaml"), "invalid: true").unwrap();
        git_ok(&["-C", source_str, "add", "manifests"], None);
        commit("Add manifest", "2025-01-01T00:00:00Z");
        fs::write(source.join("README.md"), "Unrelated change\n").unwrap();
        git_ok(&["-C", source_str, "add", "README.md"], None);
        commit("Update README", "2025-01-02T00:00:00Z");

        let shallow = root.path().join("shallow");
        git_ok(
            &[
                "clone",
                "-q",
                "--depth=1",
                &format!("file://{source_str}"),
                shallow.to_str().unwrap(),
            ],
            None,
        );
        assert!(load(&shallow.join("manifests")).unwrap_err().contains("history for"));
        let manifests = load(&source.join("manifests")).unwrap();
        assert_eq!(manifests.len(), 1);
        assert_eq!(manifests[0].last_updated.as_deref(), Some("2025-01-01T00:00:00Z"));

        fs::write(
            source.join("manifests/new_mod.yaml"),
            crate::yaml::stringify(&manifest(json!({"id": "new_mod"}))),
        )
        .unwrap();
        let fresh = load(&source.join("manifests")).unwrap();
        let fresh = fresh.iter().find(|m| &*m.id == "new_mod").unwrap();
        assert!(fresh.last_updated.as_deref().unwrap().ends_with('Z'), "falls back to the clock");
        let kept = parse(json!({"last_updated": "2026-02-25T00:00:00.000Z"}));
        assert_eq!(kept.last_updated.as_deref(), Some("2026-02-25T00:00:00.000Z"));
    }
}
