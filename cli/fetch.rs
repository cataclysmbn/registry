//! Fetches `modinfo.json` files from a GitHub repository and writes manifests for them.

use crate::github::{GitHub, encode, parse_repo};
use crate::manifest::{ALL_RIGHTS_RESERVED, NonEmpty, parse_manifest, semver, some};
use base64::Engine;
use regex::Regex;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::{fs, path::PathBuf, process::Command, sync::LazyLock};

#[derive(clap::Args)]
pub struct Args {
    /// GitHub URL or owner/repo
    url: String,
    /// Output directory for manifests
    #[arg(short, long, default_value = "registry-index/manifests")]
    output: PathBuf,
    /// Generate manifests for all mods without prompting
    #[arg(short, long)]
    all: bool,
    /// Filter mods by path pattern (regex)
    #[arg(long)]
    filter: Option<Regex>,
    /// Exclude mods by path pattern (regex)
    #[arg(long)]
    exclude: Option<Regex>,
    /// Show what would be generated without writing files
    #[arg(long)]
    dry_run: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum Category {
    TotalConversion,
    Content,
    Items,
    Creatures,
    MiscAdditions,
    Buildings,
    Vehicles,
    Rebalance,
    Magical,
    ItemExclude,
    MonsterExclude,
    Graphical,
    Mutations,
    Misc,
    Core,
}

/// A `MOD_INFO` entry of the game's `modinfo.json`. Legacy entries use `ident` for `id`.
#[derive(Debug, Deserialize)]
struct ModInfo {
    #[serde(alias = "ident")]
    id: NonEmpty,
    name: NonEmpty,
    #[serde(default, deserialize_with = "some")]
    authors: Option<Vec<String>>,
    #[serde(default, deserialize_with = "some")]
    license: Option<String>,
    #[serde(default, deserialize_with = "some")]
    description: Option<String>,
    #[serde(default, deserialize_with = "some")]
    category: Option<Category>,
    #[serde(default, deserialize_with = "some")]
    dependencies: Option<Vec<String>>,
    #[serde(default, deserialize_with = "some")]
    version: Option<String>,
    #[serde(default, deserialize_with = "some")]
    lua_api_version: Option<i64>,
    #[serde(default, deserialize_with = "some", rename = "obsolete")]
    _obsolete: Option<bool>,
    #[serde(default, deserialize_with = "some", rename = "maintainers")]
    _maintainers: Option<Vec<String>>,
}

/// Valid `MOD_INFO` entries of a `modinfo.json` holding one object or an array of them.
fn parse_modinfo(content: &str) -> Result<Vec<ModInfo>, String> {
    let entries = match serde_json::from_str(content).map_err(|e| e.to_string())? {
        Value::Array(entries) => entries,
        entry => vec![entry],
    };
    let entries =
        entries.into_iter().filter(|e| e.get("type").and_then(Value::as_str) == Some("MOD_INFO"));
    Ok(entries
        .filter_map(|e| serde_json::from_value(e).map_err(|error| println!("{error}")).ok())
        .collect())
}

/// Converts the game's dependency list to registry constraints. `dda` becomes the base game `bn`.
fn convert_dependencies(deps: &[String]) -> Option<Map<String, Value>> {
    let constraint = |dep: &str| match dep {
        "bn" | "dda" => ("bn".into(), ">=0.9.1".into()),
        dep => (dep.into(), "*".into()),
    };
    (!deps.is_empty()).then(|| deps.iter().map(|dep| constraint(dep)).collect())
}

pub fn strip_color_codes(text: &str) -> String {
    static COLOR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"</?color[^>]*>").unwrap());
    crate::manifest::js_trim(&COLOR.replace_all(text, "")).to_string()
}

/// Lowercase ASCII alphanumerics joined by single underscores.
fn to_manifest_id(mod_id: &str) -> String {
    let id: String = mod_id
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    id.split('_').filter(|s| !s.is_empty()).collect::<Vec<_>>().join("_")
}

/// A dependency whose ID prefixes this mod's ID followed by a separator, e.g. `arcana` for
/// `arcana_patch`.
fn detect_parent<'a>(
    id: &str,
    dependencies: impl IntoIterator<Item = &'a String>,
) -> Option<&'a String> {
    let id = id.to_lowercase();
    dependencies.into_iter().find(|dep| {
        id.strip_prefix(dep.as_str())
            .and_then(|rest| rest.chars().next())
            .is_some_and(|c| " @_/|\\-".contains(c))
    })
}

struct Discovered {
    modinfo: ModInfo,
    /// Directory of `modinfo.json` in the repository. Empty at the root.
    path: String,
    modinfo_path: String,
}

#[derive(Deserialize)]
struct Tree {
    tree: Vec<TreeItem>,
}

#[derive(Deserialize)]
struct TreeItem {
    path: String,
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Deserialize)]
struct Content {
    content: Option<String>,
}

fn discover(
    github: &GitHub,
    (owner, repo): &(String, String),
    branch: &str,
) -> Result<Vec<Discovered>, String> {
    static MODINFO: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(^|/)modinfo\.json(?:\.json)?$").unwrap());
    let tree: Tree =
        github.get(&format!("/repos/{owner}/{repo}/git/trees/{}?recursive=1", encode(branch)))?;
    let mut mods = vec![];
    for item in tree.tree.into_iter().filter(|i| i.kind == "blob" && MODINFO.is_match(&i.path)) {
        let path: Vec<_> = item.path.split('/').map(encode).collect();
        let url =
            format!("/repos/{owner}/{repo}/contents/{}?ref={}", path.join("/"), encode(branch));
        let Ok(Content { content: Some(content) }) = github.get(&url) else {
            continue;
        };
        let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(content.replace('\n', ""))
        else {
            continue;
        };
        let Ok(modinfos) = parse_modinfo(&String::from_utf8_lossy(&bytes)) else {
            continue;
        };
        let dir = MODINFO.replace(&item.path, "").to_string();
        mods.extend(modinfos.into_iter().map(|modinfo| Discovered {
            modinfo,
            path: dir.clone(),
            modinfo_path: item.path.clone(),
        }));
    }
    Ok(mods)
}

struct Repo<'a> {
    owner: &'a str,
    repo: &'a str,
    branch: &'a str,
    commit_sha: &'a str,
}

/// A manifest for a discovered mod, with keys in the order the TypeScript CLI wrote them.
fn generate(m: &Discovered, r: &Repo) -> Value {
    let Repo { owner, repo, branch, commit_sha } = r;
    let info = &m.modinfo;
    let id = to_manifest_id(&info.id);
    let description: Vec<u16> =
        info.description.as_deref().unwrap_or_default().encode_utf16().take(200).collect();
    let homepage = match m.path.as_str() {
        "" | "." => format!("https://github.com/{owner}/{repo}"),
        path => format!("https://github.com/{owner}/{repo}/tree/{branch}/{path}"),
    };
    let reference = if commit_sha.is_empty() { branch } else { commit_sha };
    let raw_path: Vec<_> = m.modinfo_path.split('/').map(encode).collect();
    let mut source = json!({"type": "github_archive", "url": format!("https://github.com/{owner}/{repo}/archive/refs/heads/{branch}.zip")});
    if !commit_sha.is_empty() {
        source["commit_sha"] = json!(commit_sha);
    }
    if !m.path.is_empty() {
        source["extract_path"] = json!(m.path);
    }
    let version = info.version.as_deref().filter(|v| semver(v).is_some()).unwrap_or("0.0.0");
    let mut manifest = json!({
        "schema_version": "1.0",
        "id": id,
        "display_name": strip_color_codes(&info.name),
        "short_description": strip_color_codes(&String::from_utf16_lossy(&description)),
        "author": info.authors.clone().unwrap_or_else(|| vec!["Unknown".into()]),
        "license": info.license.as_deref().unwrap_or(ALL_RIGHTS_RESERVED),
        "homepage": homepage,
        "version": version,
        "source": source,
        "modinfo_url": format!("https://raw.githubusercontent.com/{owner}/{repo}/{}/{}", encode(reference), raw_path.join("/")),
        "uses_lua": info.lua_api_version.is_some(),
    });
    let fields = manifest.as_object_mut().expect("object");
    if let Some(version) = info.lua_api_version {
        fields.insert("lua_api_version".into(), json!(version));
    }
    if let Some(category) = info.category {
        fields.insert("categories".into(), json!([category]));
    }
    let dependencies =
        info.dependencies.as_deref().and_then(convert_dependencies).map(|deps| {
            deps.into_iter().map(|(k, v)| (k.to_lowercase(), v)).collect::<Map<_, _>>()
        });
    let parent = dependencies.as_ref().and_then(|deps| detect_parent(&id, deps.keys())).cloned();
    if let Some(dependencies) = dependencies {
        fields.insert("dependencies".into(), Value::Object(dependencies));
    }
    fields.insert("autoupdate".into(), json!({"type": "commit", "branch": branch}));
    fields.insert("last_updated".into(), json!(crate::manifest::Timestamp::now()));
    if let Some(parent) = parent {
        fields.insert("parent".into(), json!(parent));
    }
    manifest
}

/// `@std/collections` `deepMerge` with arrays replaced: `generated` wins, nested objects merge.
fn deep_merge(existing: Value, generated: Value) -> Value {
    match (existing, generated) {
        (Value::Object(mut existing), Value::Object(generated)) => {
            for (key, value) in generated {
                let merged = match existing.get_mut(&key).map(Value::take) {
                    Some(old) => deep_merge(old, value),
                    None => value,
                };
                existing.insert(key, merged);
            }
            Value::Object(existing)
        }
        (_, generated) => generated,
    }
}

/// Whether an existing manifest with `last_updated` matches `generated` apart from that field.
fn unchanged(existing: &Value, generated: &Value) -> bool {
    let strip = |v: &Value| {
        let mut v = v.clone();
        v.as_object_mut().and_then(|o| o.shift_remove("last_updated"));
        v
    };
    existing.get("last_updated").is_some() && strip(existing) == strip(generated)
}

pub fn run(args: Args) -> Result<bool, String> {
    if !Command::new("gh").arg("--version").output().is_ok_and(|o| o.status.success()) {
        eprintln!("Error: GitHub CLI (gh) is not installed or not authenticated.");
        eprintln!("Install it from: https://cli.github.com/");
        eprintln!("Then authenticate with: gh auth login");
        return Ok(false);
    }
    let Some(repo) = parse_repo(&args.url) else {
        eprintln!("Error: Invalid GitHub URL or owner/repo format");
        eprintln!("Examples:\n  https://github.com/owner/repo\n  owner/repo");
        return Ok(false);
    };
    let (owner, name) = &repo;
    println!("\n📦 Fetching mods from {owner}/{name}...\n");
    let token =
        Command::new("gh").args(["auth", "token"]).output().ok().filter(|o| o.status.success());
    let token = token
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|t| !t.is_empty());
    fetch(&GitHub::new(token, "cata-bn-registry/1.0", 0), &repo, &args)
}

fn fetch(github: &GitHub, repo: &(String, String), args: &Args) -> Result<bool, String> {
    let (owner, name) = repo;
    #[derive(Deserialize)]
    struct RepoInfo {
        default_branch: String,
    }
    #[derive(Deserialize)]
    struct Commit {
        sha: String,
    }
    let branch = github.get::<RepoInfo>(&format!("/repos/{owner}/{name}"))?.default_branch;
    let commit_sha = github
        .get::<Commit>(&format!("/repos/{owner}/{name}/commits/{}", encode(&branch)))
        .map_or(String::new(), |c| c.sha);
    println!("Using branch: {branch}");
    if !commit_sha.is_empty() {
        println!("Latest commit: {}", &commit_sha[..8.min(commit_sha.len())]);
    }
    println!();

    let discovered = discover(github, repo, &branch)?;
    if discovered.is_empty() {
        println!("No valid MOD_INFO entries found.");
        return Ok(true);
    }
    println!("\nFound {} mod(s)\n", discovered.len());
    let mut mods: Vec<_> = discovered.iter().collect();
    if let Some(filter) = &args.filter {
        mods.retain(|m| filter.is_match(&m.path));
        println!("Filtered to {} mod(s) matching pattern: {filter}\n", mods.len());
    }
    if let Some(exclude) = &args.exclude {
        mods.retain(|m| !exclude.is_match(&m.path));
        println!("Excluded mods matching pattern: {exclude}, {} mod(s) remain\n", mods.len());
    }
    if !args.all {
        let items: Vec<_> = mods
            .iter()
            .map(|m| {
                format!(
                    "{} ({}) - {}",
                    &*m.modinfo.name,
                    &*m.modinfo.id,
                    if m.path.is_empty() { "root" } else { &m.path }
                )
            })
            .collect();
        let selected = dialoguer::MultiSelect::new()
            .with_prompt("Select mods to generate manifests for:")
            .items(&items)
            .defaults(&vec![true; items.len()])
            .interact_opt()
            .ok()
            .flatten()
            .unwrap_or_default();
        if selected.is_empty() {
            println!("No mods selected.");
            return Ok(true);
        }
        mods = selected.into_iter().map(|i| mods[i]).collect();
    }

    let source = Repo { owner, repo: name, branch: &branch, commit_sha: &commit_sha };
    let (mut created, mut updated, mut skipped) = (0, 0, 0);
    for m in mods {
        let generated = generate(m, &source);
        let path =
            args.output.join(format!("{}.yaml", generated["id"].as_str().unwrap_or_default()));
        let existing = fs::read_to_string(&path)
            .ok()
            .and_then(|c| parse_manifest(&c).ok())
            .and_then(|m| serde_json::to_value(m).ok());
        if existing.as_ref().is_some_and(|e| unchanged(e, &generated)) {
            skipped += 1;
            continue;
        }
        let exists = existing.is_some();
        let yaml = crate::yaml::stringify(
            &existing.map_or(generated.clone(), |e| deep_merge(e, generated)),
        );
        if args.dry_run {
            println!(
                "\nWould {}: {}\n---\n{yaml}",
                if exists { "update" } else { "create" },
                path.display()
            );
        } else {
            fs::create_dir_all(&args.output)
                .and_then(|_| fs::write(&path, yaml))
                .map_err(|e| e.to_string())?;
        }
        if exists { updated += 1 } else { created += 1 }
    }
    let parts: Vec<_> = [(created, "created"), (updated, "updated"), (skipped, "unchanged")]
        .into_iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, label)| format!("{n} {label}"))
        .collect();
    println!("\n✓ {}", parts.join(", "));
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_modinfo_entries() {
        let single =
            parse_modinfo(r#"{"type": "MOD_INFO", "id": "test_mod", "name": "Test Mod"}"#).unwrap();
        assert_eq!((&*single[0].id, &*single[0].name), ("test_mod", "Test Mod"));
        let entries = r#"[
            {"type": "MOD_INFO", "id": "mod1", "name": "Mod 1"},
            {"type": "MOD_INFO", "id": "mod2", "name": "Mod 2", "authors": ["A"], "category": "mutations", "lua_api_version": 2},
            {"type": "MOD_INFO", "ident": "legacy", "name": "Legacy"},
            {"type": "MOD_INFO", "id": "", "name": "Empty"},
            {"type": "MOD_INFO", "id": "bad", "name": "Bad", "category": "nope"},
            {"type": "MOD_INFO", "id": "null", "name": "Null", "version": null},
            {"type": "ITEM", "id": "item"}
        ]"#;
        let ids: Vec<_> =
            parse_modinfo(entries).unwrap().iter().map(|m| m.id.to_string()).collect();
        assert_eq!(ids, ["mod1", "mod2", "legacy"]);
        assert!(parse_modinfo("{").is_err());
    }

    #[test]
    fn converts_dependencies() {
        assert_eq!(convert_dependencies(&[]), None);
        let deps = convert_dependencies(&["dda".into(), "bn".into(), "Arcana".into()]).unwrap();
        assert_eq!(Value::Object(deps), json!({"bn": ">=0.9.1", "Arcana": "*"}));
    }

    #[test]
    fn ids_and_parents() {
        assert_eq!(to_manifest_id("Arcana-BN (v1.0)"), "arcana_bn_v1_0");
        assert_eq!(to_manifest_id("_my___mod_"), "my_mod");
        assert_eq!(strip_color_codes(" <color_red>Red</color> text "), "Red text");
        let deps = ["bn".to_string(), "arcana".to_string()];
        assert_eq!(detect_parent("Arcana_Foo_Patch", &deps).map(String::as_str), Some("arcana"));
        assert_eq!(detect_parent("arcana-patch", &deps).map(String::as_str), Some("arcana"));
        for id in ["arcana", "arcanapatch", "other_mod"] {
            assert_eq!(detect_parent(id, &deps), None, "{id}");
        }
    }

    #[test]
    fn generates_manifest_in_cli_key_order() {
        let modinfo = r#"{"type": "MOD_INFO", "id": "Arcana_Patch", "name": "<color_cyan>Patch</color>",
            "description": "Desc", "dependencies": ["dda", "Arcana"], "category": "magical", "version": "1.2.3"}"#;
        let m = Discovered {
            modinfo: parse_modinfo(modinfo).unwrap().remove(0),
            path: "mods/Arcana Patch".into(),
            modinfo_path: "mods/Arcana Patch/modinfo.json".into(),
        };
        let repo = Repo { owner: "o", repo: "r", branch: "main", commit_sha: &"a".repeat(40) };
        let mut generated = generate(&m, &repo);
        assert!(generated.as_object_mut().unwrap().shift_remove("last_updated").is_some());
        let sha = "a".repeat(40);
        let expected = json!({
            "schema_version": "1.0",
            "id": "arcana_patch",
            "display_name": "Patch",
            "short_description": "Desc",
            "author": ["Unknown"],
            "license": "ALL-RIGHTS-RESERVED",
            "homepage": "https://github.com/o/r/tree/main/mods/Arcana Patch",
            "version": "1.2.3",
            "source": {"type": "github_archive", "url": "https://github.com/o/r/archive/refs/heads/main.zip", "commit_sha": sha, "extract_path": "mods/Arcana Patch"},
            "modinfo_url": format!("https://raw.githubusercontent.com/o/r/{sha}/mods/Arcana%20Patch/modinfo.json"),
            "uses_lua": false,
            "categories": ["magical"],
            "dependencies": {"bn": ">=0.9.1", "arcana": "*"},
            "autoupdate": {"type": "commit", "branch": "main"},
            "parent": "arcana",
        });
        assert_eq!(
            serde_json::to_string(&generated).unwrap(),
            serde_json::to_string(&expected).unwrap()
        );
    }

    #[test]
    fn merges_and_skips() {
        let existing = json!({"id": "a", "tags": ["x"], "source": {"url": "old", "extract_path": "p"}, "author": ["A", "B"], "last_updated": "t1"});
        let generated = json!({"id": "a", "source": {"url": "new"}, "author": ["C"], "parent": "p", "last_updated": "t2"});
        let merged = deep_merge(existing.clone(), generated.clone());
        let expected = json!({"id": "a", "tags": ["x"], "source": {"url": "new", "extract_path": "p"}, "author": ["C"], "last_updated": "t2", "parent": "p"});
        assert_eq!(
            serde_json::to_string(&merged).unwrap(),
            serde_json::to_string(&expected).unwrap()
        );
        assert!(!unchanged(&existing, &generated));
        assert!(unchanged(
            &json!({"id": "a", "last_updated": "t1"}),
            &json!({"last_updated": "t2", "id": "a"})
        ));
        assert!(!unchanged(&json!({"id": "a"}), &json!({"id": "a", "last_updated": "t2"})));
    }

    #[test]
    fn fetch_creates_skips_and_merges() {
        use base64::Engine;
        let mut server = mockito::Server::new();
        let sha = "b".repeat(40);
        let encode = |json: &str| base64::engine::general_purpose::STANDARD.encode(json);
        server.mock("GET", "/repos/o/r").with_body(r#"{"default_branch": "main"}"#).create();
        server
            .mock("GET", "/repos/o/r/commits/main")
            .with_body(json!({"sha": sha}).to_string())
            .create();
        let tree = json!({"tree": [
            {"path": "modinfo.json", "type": "blob"},
            {"path": "mods/patch/modinfo.json", "type": "blob"},
            {"path": "mods/readme.md", "type": "blob"},
        ]});
        server
            .mock("GET", "/repos/o/r/git/trees/main?recursive=1")
            .with_body(tree.to_string())
            .create();
        let root = r#"{"type": "MOD_INFO", "id": "base", "name": "Base", "version": "1.0.0"}"#;
        let patch = r#"[{"type": "MOD_INFO", "id": "base_patch", "name": "Patch", "dependencies": ["base"]}]"#;
        for (path, body) in [("modinfo.json", root), ("mods/patch/modinfo.json", patch)] {
            let content = json!({"content": encode(body)}).to_string();
            server
                .mock("GET", format!("/repos/o/r/contents/{path}?ref=main").as_str())
                .with_body(content)
                .create();
        }
        let github = GitHub { api: server.url(), ..GitHub::new(None, "ua", 0) };
        let dir = tempfile::tempdir().unwrap();
        let args = Args {
            url: "o/r".into(),
            output: dir.path().into(),
            all: true,
            filter: None,
            exclude: None,
            dry_run: false,
        };
        let repo = ("o".to_string(), "r".to_string());
        assert!(fetch(&github, &repo, &args).unwrap());
        let read = |name: &str| fs::read_to_string(dir.path().join(name)).unwrap();
        let patch = parse_manifest(&read("base_patch.yaml")).unwrap();
        assert_eq!(patch.parent.as_deref(), Some("base"));
        assert_eq!(patch.source.extract_path.as_deref(), Some("mods/patch"));
        let base = parse_manifest(&read("base.yaml")).unwrap();
        assert_eq!(
            (&*base.version, base.homepage.as_deref()),
            ("1.0.0", Some("https://github.com/o/r"))
        );
        assert!(base.source.extract_path.is_none());

        let before = read("base.yaml");
        assert!(fetch(&github, &repo, &args).unwrap());
        assert_eq!(read("base.yaml"), before, "unchanged manifests are not rewritten");

        fs::write(
            dir.path().join("base.yaml"),
            before.replace("version: 1.0.0", "version: 0.9.0\ntags:\n  - kept"),
        )
        .unwrap();
        let filtered = Args { filter: Some(Regex::new("^$").unwrap()), ..args };
        assert!(fetch(&github, &repo, &filtered).unwrap());
        let merged = parse_manifest(&read("base.yaml")).unwrap();
        assert_eq!((&*merged.version, merged.tags), ("1.0.0", Some(vec!["kept".to_string()])));
    }
}
