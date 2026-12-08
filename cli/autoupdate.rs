//! Checks GitHub tags or branch commits for new versions and updates manifests.

use crate::check_urls::check_url;
use crate::github::{GitHub, parse_repo, repo_url};
use crate::manifest::{
    AutoupdateType, Manifest, Release, SemVer, Sha, Source, Timestamp, parse_manifest, semver,
};
use crate::yaml::stringify;
use regex::Regex;
use serde::Deserialize;
use std::{cell::Cell, collections::HashSet, fs, path::Path, sync::LazyLock};

#[derive(Deserialize)]
struct ApiTag {
    name: String,
    commit: ApiCommit,
}

#[derive(Deserialize)]
struct ApiCommit {
    sha: String,
}

struct Tag {
    name: String,
    sha: String,
}

struct Latest {
    version: String,
    /// Replaces `$version` in autoupdate templates: the tag name, or the CalVer for commits.
    substitution: String,
    commit_sha: Option<String>,
}

/// Strips a `v` prefix and leading zeros: `v01.2.3-beta` becomes `1.2.3-beta`.
fn normalize(raw: &str) -> Option<String> {
    static VERSION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([^+-]+)([-+].*)?$").unwrap());
    let captures = VERSION.captures(raw.strip_prefix(['v', 'V']).unwrap_or(raw))?;
    let parts: Vec<&str> = captures[1].split('.').collect();
    if parts.len() != 3
        || !parts.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let main: Vec<&str> = parts
        .iter()
        .map(|p| p.trim_start_matches('0'))
        .map(|p| if p.is_empty() { "0" } else { p })
        .collect();
    Some(main.join(".") + captures.get(2).map_or("", |m| m.as_str()))
}

/// Tag-name order: semver precedence when both parse, else dot/dash/underscore parts compared as
/// numbers where both are numeric.
fn compare_tags(a: &str, b: &str) -> std::cmp::Ordering {
    let (a, b) = (a.strip_prefix(['v', 'V']).unwrap_or(a), b.strip_prefix(['v', 'V']).unwrap_or(b));
    if let (Some(x), Some(y)) = (semver(a), semver(b)) {
        return x.cmp_precedence(&y);
    }
    let int = |s: &str| -> Option<i128> {
        let s = s.trim_start();
        let digits = s.strip_prefix(['-', '+']).unwrap_or(s);
        let len = digits.bytes().take_while(u8::is_ascii_digit).count();
        let n: i128 = digits[..len].parse().ok()?;
        Some(if s.starts_with('-') { -n } else { n })
    };
    let split = |s: &str| s.split(['.', '-', '_']).map(String::from).collect::<Vec<_>>();
    let (pa, pb) = (split(a), split(b));
    (0..pa.len().max(pb.len()))
        .map(|i| {
            let (x, y) = (pa.get(i).map_or("", |s| s), pb.get(i).map_or("", |s| s));
            match (int(x), int(y)) {
                (Some(x), Some(y)) => x.cmp(&y),
                _ => x.cmp(y),
            }
        })
        .find(|o| o.is_ne())
        .unwrap_or(std::cmp::Ordering::Equal)
}

/// Sets the new version, records the old one in `previous_releases`, and fills `$version` into
/// the `url`, `icon_url` and `commit_sha` templates of `autoupdate`.
pub fn apply_version_update(manifest: &Manifest, version: SemVer, substitution: &str) -> Manifest {
    let mut updated =
        Manifest { version, last_updated: Some(Timestamp::now()), ..manifest.clone() };
    let mut releases = manifest.previous_releases.clone().unwrap_or_default();
    if !releases.iter().any(|r| r.version == manifest.version) {
        releases.push(Release {
            version: manifest.version.clone(),
            source: manifest.source.clone(),
            released_at: manifest.last_updated.clone(),
        });
    }
    updated.previous_releases = Some(releases);
    for (key, value) in manifest.autoupdate.iter().flat_map(|a| &a.extra) {
        let Some(value) = value.as_str().map(|v| v.replace("$version", substitution)) else {
            continue;
        };
        match key.as_str() {
            "url" => updated.source.url = value.try_into().unwrap_or(updated.source.url),
            "icon_url" => updated.icon_url = Some(value),
            "commit_sha" => updated.source.commit_sha = value.try_into().ok(),
            _ => {}
        }
    }
    updated
}

#[derive(Debug, Default, PartialEq)]
pub struct Outcome {
    pub new_version: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Totals {
    pub total: usize,
    pub updated: usize,
    pub errors: usize,
    pub skipped: usize,
}

pub struct Updater {
    pub github: GitHub,
    warned: Cell<bool>,
}

impl Updater {
    pub fn new(github: GitHub) -> Self {
        Self { github, warned: Cell::new(false) }
    }

    fn get<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T, String> {
        if self.github.token.is_none() && !self.warned.replace(true) {
            eprintln!(
                "GitHub token not found (set GITHUB_TOKEN or GH_TOKEN). Requests may be rate-limited."
            );
        }
        self.github.get(path)
    }

    /// Tags whose names match `regex`, newest first.
    fn tags(&self, (owner, repo): &(String, String), regex: Option<&str>) -> Option<Vec<Tag>> {
        let fetched = self
            .get::<Vec<ApiTag>>(&format!("/repos/{owner}/{repo}/tags?per_page=100"))
            .and_then(|tags| {
                let regex = regex.map(Regex::new).transpose().map_err(|e| e.to_string())?;
                let mut tags: Vec<_> = tags
                    .into_iter()
                    .filter(|t| regex.as_ref().is_none_or(|r| r.is_match(&t.name)))
                    .collect();
                tags.sort_by(|a, b| compare_tags(&b.name, &a.name));
                Ok(tags.into_iter().map(|t| Tag { name: t.name, sha: t.commit.sha }).collect())
            });
        fetched.map_err(|error| eprintln!("Error fetching tags: {error}")).ok()
    }

    /// Tags that normalize to SemVer, newest first, with their normalized versions.
    fn semver_tags(
        &self,
        manifest: &Manifest,
        repo: &(String, String),
    ) -> Option<Vec<(Tag, String)>> {
        let tags = self.tags(repo, manifest.autoupdate.as_ref()?.regex.as_deref())?;
        let mut tags: Vec<_> = tags
            .into_iter()
            .filter_map(|tag| {
                normalize(&tag.name).filter(|v| semver(v).is_some()).map(|v| (tag, v))
            })
            .collect();
        tags.sort_by(|(_, a), (_, b)| semver(b).unwrap().cmp_precedence(&semver(a).unwrap()));
        (!tags.is_empty()).then_some(tags)
    }

    fn latest(&self, manifest: &Manifest) -> Option<Latest> {
        let autoupdate = manifest.autoupdate.as_ref()?;
        let repo = update_repo(manifest)?;
        if autoupdate.kind == AutoupdateType::Tag {
            let (tag, version) = self.semver_tags(manifest, &repo)?.swap_remove(0);
            return Some(Latest { version, substitution: tag.name, commit_sha: Some(tag.sha) });
        }
        let (owner, repo) = repo;
        let branch = autoupdate.branch.as_deref().unwrap_or("main");
        let commit = self.get::<ApiCommit>(&format!("/repos/{owner}/{repo}/commits/{branch}"));
        let commit = commit.map_err(|error| eprintln!("Error fetching commit: {error}")).ok()?;
        // SemVer-compatible CalVer without leading zeros: YYYY.M.D-shortsha
        let version = format!(
            "{}-{}",
            chrono::Local::now().format("%Y.%-m.%-d"),
            &commit.sha[..7.min(commit.sha.len())]
        );
        Some(Latest { substitution: version.clone(), version, commit_sha: Some(commit.sha) })
    }

    /// For tag manifests: pins the newest tag and lists every older tag in `previous_releases`.
    pub fn history(&self, manifest: &Manifest) -> Option<Manifest> {
        if manifest.autoupdate.as_ref()?.kind != AutoupdateType::Tag {
            return None;
        }
        let repo = update_repo(manifest)?;
        let tags = self.semver_tags(manifest, &repo)?;
        let release = |(tag, version): &(Tag, String)| Release {
            version: SemVer::try_from(version.clone()).expect("normalized SemVer"),
            source: tag_source(manifest, &manifest.source, &repo, tag),
            released_at: None,
        };
        let latest = release(&tags[0]);
        Some(Manifest {
            version: latest.version,
            source: latest.source,
            last_updated: Some(Timestamp::now()),
            previous_releases: Some(tags[1..].iter().map(release).collect()),
            ..manifest.clone()
        })
    }

    pub fn update_file(&self, path: &Path) -> Outcome {
        self.try_update_file(path)
            .unwrap_or_else(|error| Outcome { error: Some(error), ..Outcome::default() })
    }

    fn try_update_file(&self, path: &Path) -> Result<Outcome, String> {
        let manifest = parse_manifest(&fs::read_to_string(path).map_err(|e| e.to_string())?)?;
        let Some(autoupdate) = &manifest.autoupdate else {
            return Ok(Outcome::default());
        };
        println!("Checking {}...", path.display());
        let latest = self.latest(&manifest).ok_or("Could not determine latest version")?;
        let version = SemVer::try_from(latest.version.clone())
            .map_err(|_| format!("Latest version is not valid semver: {}", latest.version))?;
        if normalize(&manifest.version).is_some_and(|current| normalize(&version) == Some(current))
        {
            println!("  Already up to date: {}", &*manifest.version);
            return Ok(Outcome::default());
        }
        if let (AutoupdateType::Commit, Some(sha)) = (autoupdate.kind, &latest.commit_sha)
            && manifest.source.commit_sha.as_deref() == Some(sha)
        {
            println!("  Already up to date: {sha}");
            return Ok(Outcome::default());
        }
        println!("  New version: {} -> {}", &*manifest.version, latest.version);
        let mut updated = apply_version_update(&manifest, version, &latest.substitution);
        if let Some(sha) = &latest.commit_sha {
            updated.source.commit_sha = Sha::try_from(sha.clone()).ok();
        }
        if let (AutoupdateType::Tag, Some(repo)) = (autoupdate.kind, update_repo(&manifest)) {
            let tag = Tag {
                name: latest.substitution.clone(),
                sha: latest.commit_sha.clone().unwrap_or_default(),
            };
            updated.source = tag_source(&manifest, &updated.source, &repo, &tag);
        }
        if manifest.same_ignoring_last_updated(&updated) {
            println!("  No manifest content changes");
            return Ok(Outcome::default());
        }
        for url in [Some(&*updated.source.url), updated.icon_url.as_deref()].into_iter().flatten() {
            if !check_url(url).ok {
                return Err(format!("Invalid URL after update: {url}"));
            }
        }
        let yaml = serde_json::to_value(&updated).map_err(|e| e.to_string())?;
        fs::write(path, stringify(&yaml) + "\n").map_err(|e| e.to_string())?;
        Ok(Outcome { new_version: Some(latest.version), error: None })
    }

    /// Updates every manifest in `dir`, skipping examples, dotfiles and `.manifestignore` entries.
    pub fn update_all(&self, dir: &Path, tag_only: bool) -> Result<Totals, String> {
        let ignored: HashSet<String> = fs::read_to_string(dir.join(".manifestignore"))
            .unwrap_or_default()
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(str::to_lowercase)
            .collect();
        if !ignored.is_empty() {
            println!("Loaded {} entries from .manifestignore\n", ignored.len());
        }
        let mut totals = Totals::default();
        for path in crate::manifest_files(dir)? {
            let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
            if name.starts_with(['_', '.']) {
                continue;
            }
            totals.total += 1;
            if let Ok(manifest) = fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|c| parse_manifest(&c))
            {
                let repo = manifest
                    .homepage
                    .as_deref()
                    .map(String::from)
                    .or_else(|| repo_url(&manifest.source.url));
                let pattern = repo.as_deref().and_then(parse_repo).map(|(owner, repo)| {
                    format!("github.com/{owner}/{repo}/{}", &*manifest.id).to_lowercase()
                });
                if pattern.is_some_and(|p| ignored.contains(&p)) {
                    println!("Skipping {name} (in .manifestignore)");
                    totals.skipped += 1;
                    continue;
                }
                if tag_only
                    && manifest.autoupdate.as_ref().is_none_or(|a| a.kind != AutoupdateType::Tag)
                {
                    totals.skipped += 1;
                    continue;
                }
            }
            match self.update_file(&path) {
                Outcome { new_version: Some(version), .. } => {
                    totals.updated += 1;
                    println!("  ✓ Updated to {version}");
                }
                Outcome { error: Some(error), .. } => {
                    totals.errors += 1;
                    eprintln!("  ✗ Error: {error}");
                }
                _ => {}
            }
        }
        Ok(totals)
    }

    /// Returns `Ok(Some(updated))` when the tag history changed `path`.
    fn update_history(&self, path: &Path) -> Result<Option<Manifest>, String> {
        let manifest = parse_manifest(&fs::read_to_string(path).map_err(|e| e.to_string())?)?;
        let Some(updated) =
            self.history(&manifest).filter(|u| !manifest.same_ignoring_last_updated(u))
        else {
            return Ok(None);
        };
        let yaml = serde_json::to_value(&updated).map_err(|e| e.to_string())?;
        fs::write(path, stringify(&yaml)).map_err(|e| e.to_string())?;
        Ok(Some(updated))
    }

    pub fn run(&self, target: &Path, history: bool, tag_only: bool) -> Result<bool, String> {
        let is_dir = fs::metadata(target).map_err(|e| e.to_string())?.is_dir();
        match (is_dir, history) {
            (true, true) => {
                println!("Updating tag history in {}/", target.display());
                let (mut total, mut updated, mut errors) = (0, 0, 0);
                for path in crate::manifest_files(target)? {
                    if path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .starts_with(['_', '.'])
                    {
                        continue;
                    }
                    total += 1;
                    match self.update_history(&path) {
                        Ok(changed) => updated += usize::from(changed.is_some()),
                        Err(error) => {
                            errors += 1;
                            eprintln!("Error: {}: {error}", path.display());
                        }
                    }
                }
                println!("\nDone: {updated}/{total} updated, {errors} errors");
            }
            (true, false) => {
                println!("Updating manifests in {}/", target.display());
                let t = self.update_all(target, tag_only)?;
                let skipped =
                    if t.skipped > 0 { format!(", {} skipped", t.skipped) } else { String::new() };
                println!("\nDone: {}/{} updated, {} errors{skipped}", t.updated, t.total, t.errors);
            }
            (false, true) => match self.update_history(target)? {
                None => println!("No tag history update available"),
                Some(m) => println!(
                    "Updated tag history: {} (previous: {})",
                    &*m.version,
                    m.previous_releases.map_or(0, |r| r.len())
                ),
            },
            (false, false) => match self.update_file(target) {
                Outcome { new_version: Some(version), .. } => println!("Updated to {version}"),
                Outcome { error: Some(error), .. } => {
                    eprintln!("Error: {error}");
                    return Ok(false);
                }
                _ => println!("No update needed"),
            },
        }
        Ok(true)
    }
}

/// The GitHub repository to check: `autoupdate.update_url`, else `homepage`, else the source URL.
fn update_repo(manifest: &Manifest) -> Option<(String, String)> {
    let url = manifest.autoupdate.as_ref()?.update_url.clone();
    let url = url
        .or_else(|| manifest.homepage.as_deref().map(String::from))
        .or_else(|| repo_url(&manifest.source.url))?;
    parse_repo(&url)
}

/// `base` pointed at a tag: the `autoupdate.url` template if any, else the GitHub tag archive.
fn tag_source(
    manifest: &Manifest,
    base: &Source,
    (owner, repo): &(String, String),
    tag: &Tag,
) -> Source {
    let template = manifest.autoupdate.as_ref().and_then(|a| a.extra.get("url")?.as_str());
    let url = template.map_or_else(
        || format!("https://github.com/{owner}/{repo}/archive/refs/tags/{}.zip", tag.name),
        |t| t.replace("$version", &tag.name),
    );
    Source {
        url: url.try_into().unwrap_or_else(|_| base.url.clone()),
        commit_sha: Sha::try_from(tag.sha.clone()).ok(),
        ..base.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::tests::manifest;
    use serde_json::{Value, json};

    fn parse(patch: Value) -> Manifest {
        serde_json::from_value(manifest(patch)).unwrap()
    }

    fn version(v: &str) -> SemVer {
        SemVer::try_from(v.to_string()).unwrap()
    }

    fn updater(server: &mockito::Server) -> Updater {
        Updater::new(GitHub {
            api: server.url(),
            ..GitHub::new(Some("t".into()), "BN-Mod-Registry/1.0", 0)
        })
    }

    fn write(dir: &Path, name: &str, patch: Value) -> std::path::PathBuf {
        let path = dir.join(name);
        fs::write(&path, stringify(&manifest(patch))).unwrap();
        path
    }

    fn tags_body(names: &[(&str, char)]) -> String {
        let tags: Vec<_> = names
            .iter()
            .map(|(name, sha)| json!({"name": name, "commit": {"sha": sha.to_string().repeat(40), "url": ""}}))
            .collect();
        Value::from(tags).to_string()
    }

    #[test]
    fn normalizes_tags() {
        assert_eq!(normalize("v01.02.003-beta").as_deref(), Some("1.2.3-beta"));
        assert_eq!(normalize("V1.0.0+build").as_deref(), Some("1.0.0+build"));
        assert_eq!(normalize("1.0"), None);
        assert_eq!(normalize("release-1"), None);
        assert_eq!(compare_tags("v1.10.0", "1.9.0"), std::cmp::Ordering::Greater);
        assert_eq!(compare_tags("build_10", "build_9"), std::cmp::Ordering::Greater);
    }

    #[test]
    fn apply_version_update_records_history() {
        let sha = "a".repeat(40);
        let tag_url = "https://github.com/test/test-mod/archive/refs/tags/v1.0.0.zip";
        let source = json!({"type": "github_archive", "url": tag_url, "commit_sha": sha});
        let m = parse(json!({"last_updated": "2025-01-01T00:00:00.000Z", "source": source}));
        let updated = apply_version_update(&m, version("1.1.0"), "1.1.0");
        assert_eq!(&*updated.version, "1.1.0");
        assert!(updated.last_updated.as_deref().unwrap().ends_with('Z'));
        let releases = updated.previous_releases.unwrap();
        assert_eq!(releases.len(), 1);
        assert_eq!(&*releases[0].version, "1.0.0");
        assert_eq!(releases[0].released_at.as_deref(), Some("2025-01-01T00:00:00.000Z"));
        assert_eq!(&*releases[0].source.url, tag_url);
        assert_eq!(releases[0].source.commit_sha.as_deref(), Some(sha.as_str()));
    }

    #[test]
    fn apply_version_update_accumulates_history_without_released_at() {
        let m = parse(json!({}));
        let updated = apply_version_update(
            &apply_version_update(&m, version("1.1.0"), "1.1.0"),
            version("1.2.0"),
            "1.2.0",
        );
        let releases = updated.previous_releases.unwrap();
        assert_eq!(releases.iter().map(|r| &*r.version).collect::<Vec<_>>(), ["1.0.0", "1.1.0"]);
        assert!(!stringify(&serde_json::to_value(&releases[0]).unwrap()).contains("released_at"));
        assert!(releases[1].released_at.is_some());
    }

    #[test]
    fn apply_version_update_substitutes_templates() {
        let m = parse(json!({
            "icon_url": "https://raw.githubusercontent.com/test/test-mod/v1.0.0/icon.png",
            "autoupdate": {
                "type": "tag",
                "url": "https://github.com/test/test-mod/archive/refs/tags/$version.zip",
                "icon_url": "https://raw.githubusercontent.com/test/test-mod/$version/icon.png",
            },
        }));
        let updated = apply_version_update(&m, version("2.0.0"), "v2.0.0");
        assert_eq!(
            &*updated.source.url,
            "https://github.com/test/test-mod/archive/refs/tags/v2.0.0.zip"
        );
        assert_eq!(
            updated.icon_url.as_deref(),
            Some("https://raw.githubusercontent.com/test/test-mod/v2.0.0/icon.png")
        );
    }

    #[test]
    fn history_pins_latest_tag() {
        let mut server = mockito::Server::new();
        let body =
            tags_body(&[("v0.0.3-alpha", '3'), ("v0.0.2-alpha", '2'), ("v0.0.1-alpha", '1')]);
        server
            .mock("GET", "/repos/graysonchao/CBN-Sky-Island/tags?per_page=100")
            .with_body(body)
            .create();
        let m = parse(json!({
            "id": "cbn_sky_island",
            "homepage": "https://github.com/graysonchao/CBN-Sky-Island",
            "version": "0.0.1-alpha",
            "source": {"type": "github_archive", "url": "https://github.com/graysonchao/CBN-Sky-Island/archive/refs/heads/main.zip"},
            "autoupdate": {"type": "tag"},
        }));
        let updated = updater(&server).history(&m).unwrap();
        assert_eq!(&*updated.version, "0.0.3-alpha");
        let tag_url = |v: &str| {
            format!("https://github.com/graysonchao/CBN-Sky-Island/archive/refs/tags/v{v}.zip")
        };
        assert_eq!(&*updated.source.url, tag_url("0.0.3-alpha"));
        assert_eq!(updated.source.commit_sha.as_deref(), Some("3".repeat(40).as_str()));
        let releases = updated.previous_releases.unwrap();
        assert_eq!(
            releases.iter().map(|r| &*r.version).collect::<Vec<_>>(),
            ["0.0.2-alpha", "0.0.1-alpha"]
        );
        assert_eq!(&*releases[0].source.url, tag_url("0.0.2-alpha"));
    }

    #[test]
    fn latest_tag_respects_regex_and_commit_uses_calver() {
        let mut server = mockito::Server::new();
        let body = tags_body(&[("v2.0.0", '2'), ("0.9.0", '9'), ("0.10.0", 'a'), ("nightly", 'b')]);
        server.mock("GET", "/repos/o/r/tags?per_page=100").with_body(body).create();
        server
            .mock("GET", "/repos/o/r/commits/dev")
            .with_body(json!({"sha": "c".repeat(40), "url": ""}).to_string())
            .create();
        let updater = updater(&server);
        let tag = |autoupdate: Value| {
            parse(json!({"homepage": "https://github.com/o/r", "autoupdate": autoupdate}))
        };
        assert_eq!(updater.latest(&tag(json!({"type": "tag"}))).unwrap().version, "2.0.0");
        let latest = updater.latest(&tag(json!({"type": "tag", "regex": "^0\\."}))).unwrap();
        assert_eq!((latest.version.as_str(), latest.substitution.as_str()), ("0.10.0", "0.10.0"));
        let commit = parse(
            json!({"homepage": "https://github.com/o/r", "autoupdate": {"type": "commit", "branch": "dev"}}),
        );
        let calver = Regex::new(r"^\d{4}\.\d{1,2}\.\d{1,2}-ccccccc$").unwrap();
        assert!(calver.is_match(&updater.latest(&commit).unwrap().version));
        assert!(updater.latest(&parse(json!({}))).is_none());
    }

    #[test]
    fn update_file_writes_new_tag_and_skips_current() {
        let mut server = mockito::Server::new();
        server
            .mock("GET", "/repos/o/r/tags?per_page=100")
            .with_body(tags_body(&[("v1.1.0", '1')]))
            .create();
        let archive = server.mock("HEAD", "/o/r/v1.1.0.zip").with_status(200).expect(1).create();
        let dir = tempfile::tempdir().unwrap();
        let url = format!("{}/o/r/$version.zip", server.url());
        let autoupdate = json!({"type": "tag", "update_url": "https://github.com/o/r", "url": url});
        let path = write(dir.path(), "tag.yaml", json!({"autoupdate": autoupdate}));
        let updater = updater(&server);
        assert_eq!(updater.update_file(&path).new_version.as_deref(), Some("1.1.0"));
        archive.assert();
        let written = fs::read_to_string(&path).unwrap();
        assert!(written.ends_with("\n\n"), "keeps the TypeScript trailing blank line");
        let m = parse_manifest(&written).unwrap();
        assert_eq!(&*m.source.url, url.replace("$version", "v1.1.0"));
        assert_eq!(m.source.commit_sha.as_deref(), Some("1".repeat(40).as_str()));
        assert_eq!(m.previous_releases.unwrap().len(), 1);
        assert_eq!(updater.update_file(&path), Outcome::default());
    }

    #[test]
    fn update_file_skips_unchanged_commit_and_missing_autoupdate() {
        let mut server = mockito::Server::new();
        let sha = "a".repeat(40);
        server
            .mock("GET", "/repos/test/commit-repo/commits/main")
            .with_body(json!({"sha": sha, "url": ""}).to_string())
            .create();
        let dir = tempfile::tempdir().unwrap();
        let source = json!({"type": "github_archive", "url": "https://github.com/test/commit-repo/archive/refs/heads/main.zip", "commit_sha": sha});
        let path = write(
            dir.path(),
            "commit.yaml",
            json!({
                "version": "2026.6.20-aaaaaaa",
                "homepage": "https://github.com/test/commit-repo",
                "source": source,
                "autoupdate": {"type": "commit", "branch": "main"},
            }),
        );
        let original = fs::read_to_string(&path).unwrap();
        let updater = updater(&server);
        assert_eq!(updater.update_file(&path), Outcome::default());
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        assert_eq!(
            updater.update_file(&write(dir.path(), "plain.yaml", json!({}))),
            Outcome::default()
        );
        let error = updater.update_file(&dir.path().join("missing.yaml")).error;
        assert!(error.is_some());
    }

    #[test]
    fn update_all_counts_skips() {
        let mut server = mockito::Server::new();
        server.mock("GET", "/repos/test/tag-repo/tags?per_page=100").with_body("[]").create();
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "mod1.yaml", json!({"id": "mod1"}));
        write(dir.path(), "_example.yaml", json!({"id": "example"}));
        let updater = updater(&server);
        assert_eq!(
            updater.update_all(dir.path(), false).unwrap(),
            Totals { total: 1, ..Totals::default() }
        );

        let repo = |name: &str| json!({"homepage": format!("https://github.com/test/{name}")});
        let commit = json!({"id": "commit_mod", "autoupdate": {"type": "commit", "branch": "main"}, "homepage": repo("commit-repo")["homepage"]});
        write(dir.path(), "commit.yaml", commit);
        write(
            dir.path(),
            "tag.yaml",
            json!({"id": "tag_mod", "autoupdate": {"type": "tag"}, "homepage": repo("tag-repo")["homepage"]}),
        );
        let totals = updater.update_all(dir.path(), true).unwrap();
        assert_eq!((totals.total, totals.skipped, totals.errors), (3, 2, 1));

        fs::write(
            dir.path().join(".manifestignore"),
            "# Comment line\ngithub.com/test/TAG-repo/tag_mod\n",
        )
        .unwrap();
        let totals = updater.update_all(dir.path(), true).unwrap();
        assert_eq!((totals.total, totals.skipped, totals.errors), (3, 3, 0));
    }
}
