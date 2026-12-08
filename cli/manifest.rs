//! Registry manifest types. Mirrors the valibot `ModManifest` schema in `src/schema/manifest.ts`,
//! which the site still uses. `src/schema/parity_test.ts` checks that both agree on every manifest.

use indexmap::IndexMap;
use regex::Regex;
use serde::{Deserialize, Deserializer, Serialize};
use std::sync::LazyLock;

/// Deserializes an optional field that must not be `null`, like `v.optional()`.
pub fn some<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

/// `String.prototype.trim()`: Rust whitespace minus U+0085, plus the BOM.
pub fn js_trim(s: &str) -> &str {
    s.trim_matches(|c: char| (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}')
}

/// Parses like `@std/semver` `tryParse`. Returns `None` where `canParse` is false.
pub fn semver(s: &str) -> Option<semver::Version> {
    let t = js_trim(s);
    let version = semver::Version::parse(t.strip_prefix('v').unwrap_or(t)).ok()?;
    let safe = |n: u64| n < 1 << 53;
    (s.encode_utf16().count() <= 256
        && safe(version.major)
        && safe(version.minor)
        && safe(version.patch))
    .then_some(version)
}

const NUMBER: &str = "0|[1-9][0-9]*";
const PRERELEASE_BUILD: &str = r"(?:-(?:0|[1-9][0-9]*|[0-9]*[a-zA-Z-][a-zA-Z0-9-]*)(?:\.(?:0|[1-9][0-9]*|[0-9]*[a-zA-Z-][a-zA-Z0-9-]*))*)?(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?";

/// Whether `@std/semver` `tryParseRange` accepts the range.
fn is_range(s: &str) -> bool {
    static PATTERNS: LazyLock<[Regex; 5]> = LazyLock::new(|| {
        let id = format!(r"{NUMBER}|x|X|\*");
        let xrange = format!(r"[v=\s]*(?:{id})(?:\.(?:{id})(?:\.(?:{id}){PRERELEASE_BUILD})?)?");
        let version = format!(r"v?(?:{NUMBER})\.(?:{NUMBER})\.(?:{NUMBER}){PRERELEASE_BUILD}");
        [
            r"([<>=~^])\s+".into(),
            r"\s*\|\|\s*".into(),
            format!(r"^{xrange}\s+-\s+{xrange}\s*$"),
            format!(r"^(?:~>?|\^|(?:<|>)?=?)\s*{xrange}$|^(?:<|>)?=?\s*{version}$|^$"),
            r"\s+".into(),
        ]
        .map(|p| Regex::new(&p).unwrap())
    });
    let [operator_space, or, hyphen, comparator, space] = &*PATTERNS;
    or.split(&operator_space.replace_all(s, "$1"))
        .all(|part| hyphen.is_match(part) || space.split(part).all(|c| comparator.is_match(c)))
}

/// `^(?=.*\S)[^/\\?#]+$` without control characters, as in `ModId`.
fn is_mod_id(s: &str) -> bool {
    let first_line = s.split(['\n', '\r', '\u{2028}', '\u{2029}']).next().unwrap_or_default();
    !first_line.trim().is_empty()
        && !s.contains(['/', '\\', '?', '#'])
        && !s.chars().any(char::is_control)
}

/// valibot `isoTimestamp`.
fn is_timestamp(s: &str) -> bool {
    static ISO: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^[0-9]{4}-(?:0[1-9]|1[0-2])-(?:[12][0-9]|0[1-9]|3[01])[T ](?:[01][0-9]|2[0-3])(?::[0-5][0-9]){2}(?:\.[0-9]{1,9})?(?:Z|[+-](?:[01][0-9]|2[0-3])(?::?[0-5][0-9])?)$").unwrap()
    });
    ISO.is_match(s)
}

macro_rules! checked_string {
    ($($(#[$doc:meta])* $name:ident: $message:literal = $check:expr;)*) => {$(
        $(#[$doc])*
        #[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[serde(try_from = "String", into = "String")]
        pub struct $name(String);
        impl TryFrom<String> for $name {
            type Error = &'static str;
            fn try_from(s: String) -> Result<Self, Self::Error> {
                if ($check)(s.as_str()) { Ok(Self(s)) } else { Err($message) }
            }
        }
        impl From<$name> for String {
            fn from(value: $name) -> Self { value.0 }
        }
        impl std::ops::Deref for $name {
            type Target = str;
            fn deref(&self) -> &str { &self.0 }
        }
    )*};
}

checked_string! {
    /// Game mod ID used for `id`, `parent`, and dependency keys.
    ModId: "Mod ID cannot be empty or contain /, \\, ?, #, or control characters" = is_mod_id;
    SemVer: "Invalid SemVer format. Use MAJOR.MINOR.PATCH (e.g., 1.0.0)" = |s| semver(s).is_some();
    SemVerRange: "Invalid SemVer range format. Use npm-style constraints (e.g., >=1.0.0, ^1.0.0, ~1.2.0, 1.x, *)" =
        |s: &str| !s.is_empty() && is_range(s);
    Url: "Invalid URL format" = |s| url::Url::parse(s).is_ok();
    Sha: "Invalid SHA format (must be 40 hex characters)" =
        |s: &str| s.len() == 40 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    Timestamp: "Invalid ISO 8601 timestamp format" = is_timestamp;
    ShortDescription: "Short description must be 200 characters or less" =
        |s: &str| s.encode_utf16().count() <= 200;
    NonEmpty: "Value cannot be empty" = |s: &str| !s.is_empty();
}

impl Timestamp {
    /// The current UTC time like `Date.prototype.toISOString()`.
    pub fn now() -> Self {
        Self(chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string())
    }
}

pub type Dependencies = IndexMap<ModId, SemVerRange>;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum SchemaVersion {
    #[serde(rename = "1.0")]
    V1,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PackageType {
    Mod,
    Soundpack,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceType {
    GithubArchive,
    GitlabArchive,
    DirectUrl,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoupdateType {
    Tag,
    Commit,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Source {
    #[serde(rename = "type")]
    pub kind: SourceType,
    pub url: Url,
    #[serde(default, deserialize_with = "some", skip_serializing_if = "Option::is_none")]
    pub commit_sha: Option<Sha>,
    #[serde(default, deserialize_with = "some", skip_serializing_if = "Option::is_none")]
    pub extract_path: Option<String>,
}

/// Autoupdate settings. Keeps other keys (such as `url` or `icon_url` templates) after the known ones.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Autoupdate {
    #[serde(rename = "type")]
    pub kind: AutoupdateType,
    #[serde(default, deserialize_with = "some", skip_serializing_if = "Option::is_none")]
    pub update_url: Option<String>,
    #[serde(default, deserialize_with = "some", skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, deserialize_with = "some", skip_serializing_if = "Option::is_none")]
    pub regex: Option<String>,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Release {
    pub version: SemVer,
    pub source: Source,
    #[serde(default, deserialize_with = "some", skip_serializing_if = "Option::is_none")]
    pub released_at: Option<Timestamp>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Yanked {
    pub reason: NonEmpty,
}

pub const ALL_RIGHTS_RESERVED: &str = "ALL-RIGHTS-RESERVED";

/// `v.fallback(License, "ALL-RIGHTS-RESERVED")`: anything but a string becomes the fallback.
fn license<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(match serde_json::Value::deserialize(d)? {
        serde_json::Value::String(s) => s,
        _ => ALL_RIGHTS_RESERVED.into(),
    })
}

fn all_rights_reserved() -> String {
    ALL_RIGHTS_RESERVED.into()
}

/// Manifest fields in schema order, which is also the JSON and YAML output order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub schema_version: SchemaVersion,
    #[serde(default, deserialize_with = "some", skip_serializing_if = "Option::is_none")]
    pub package_type: Option<PackageType>,
    pub id: ModId,
    pub display_name: String,
    pub short_description: ShortDescription,
    #[serde(default, deserialize_with = "some", skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub author: Vec<String>,
    #[serde(default = "all_rights_reserved", deserialize_with = "license")]
    pub license: String,
    #[serde(default, deserialize_with = "some", skip_serializing_if = "Option::is_none")]
    pub homepage: Option<Url>,
    pub version: SemVer,
    #[serde(default, deserialize_with = "some", skip_serializing_if = "Option::is_none")]
    pub previous_releases: Option<Vec<Release>>,
    #[serde(default, deserialize_with = "some", skip_serializing_if = "Option::is_none")]
    pub yanked: Option<Yanked>,
    #[serde(default, deserialize_with = "some", skip_serializing_if = "Option::is_none")]
    pub dependencies: Option<Dependencies>,
    #[serde(default, deserialize_with = "some", skip_serializing_if = "Option::is_none")]
    pub conflicts: Option<Dependencies>,
    pub source: Source,
    #[serde(default, deserialize_with = "some", skip_serializing_if = "Option::is_none")]
    pub categories: Option<Vec<String>>,
    #[serde(default, deserialize_with = "some", skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    #[serde(default, deserialize_with = "some", skip_serializing_if = "Option::is_none")]
    pub icon_url: Option<String>,
    #[serde(default, deserialize_with = "some", skip_serializing_if = "Option::is_none")]
    pub modinfo_url: Option<Url>,
    #[serde(default, deserialize_with = "some", skip_serializing_if = "Option::is_none")]
    pub uses_lua: Option<bool>,
    #[serde(default, deserialize_with = "some", skip_serializing_if = "Option::is_none")]
    pub lua_api_version: Option<i64>,
    #[serde(default, deserialize_with = "some", skip_serializing_if = "Option::is_none")]
    pub autoupdate: Option<Autoupdate>,
    #[serde(default, deserialize_with = "some", skip_serializing_if = "Option::is_none")]
    pub parent: Option<ModId>,
    #[serde(default, deserialize_with = "some", skip_serializing_if = "Option::is_none")]
    pub last_updated: Option<Timestamp>,
}

impl Manifest {
    /// Whether two manifests differ only in `last_updated`.
    pub fn same_ignoring_last_updated(&self, other: &Self) -> bool {
        let strip = |m: &Self| Self { last_updated: None, ..m.clone() };
        strip(self) == strip(other)
    }
}

/// A manifest that also passed the cross-field checks of the valibot `ModManifest` pipe.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(try_from = "Manifest")]
pub struct Checked(pub Manifest);

impl TryFrom<Manifest> for Checked {
    type Error = &'static str;
    fn try_from(m: Manifest) -> Result<Self, Self::Error> {
        let versions: Vec<&str> =
            m.previous_releases.iter().flatten().map(|r| &*r.version).collect();
        let unique: std::collections::HashSet<_> = versions.iter().collect();
        if versions.contains(&&*m.version) || unique.len() != versions.len() {
            return Err(
                "previous_releases must not include the current version and must not contain duplicates",
            );
        }
        if m.parent.as_ref().is_some_and(|p| p.to_lowercase() == m.id.to_lowercase()) {
            return Err("Mod cannot be its own parent");
        }
        let lower = |deps: &Option<Dependencies>| -> Vec<String> {
            deps.iter().flat_map(|d| d.keys().map(|k| k.to_lowercase())).collect()
        };
        let depends = lower(&m.dependencies);
        if lower(&m.conflicts).iter().any(|c| depends.contains(c)) {
            return Err("Mod cannot both depend on and conflict with the same mod");
        }
        Ok(Self(m))
    }
}

/// Parses YAML into a JSON value that keeps the document's key order.
pub fn parse_yaml(content: &str) -> Result<serde_json::Value, String> {
    serde_saphyr::from_str(content).map_err(|e| e.to_string())
}

/// Parses a manifest file's YAML content.
pub fn parse_manifest(content: &str) -> Result<Manifest, String> {
    serde_json::from_value::<Checked>(parse_yaml(content)?).map(|c| c.0).map_err(|e| e.to_string())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use serde_json::{Value, json};

    pub fn manifest(patch: Value) -> Value {
        let mut value = json!({
            "schema_version": "1.0",
            "id": "test_mod",
            "display_name": "Test Mod",
            "short_description": "A test mod",
            "author": ["Test Author"],
            "license": "MIT",
            "version": "1.0.0",
            "source": {
                "type": "github_archive",
                "url": "https://github.com/test/test-mod/archive/refs/heads/main.zip",
            },
        });
        for (k, v) in patch.as_object().unwrap() {
            value[k] = v.clone();
        }
        value
    }

    fn check(patch: Value) -> Result<Manifest, String> {
        serde_json::from_value::<Checked>(manifest(patch)).map(|c| c.0).map_err(|e| e.to_string())
    }

    #[test]
    fn semver_ranges() {
        let valid = [
            "1.0.0",
            "0.9.1",
            ">=1.0.0",
            ">1.0.0",
            "<=2.0.0",
            "<2.0.0",
            "=1.0.0",
            "^1.0.0",
            "^0.2.3",
            "^1.2.x",
            "~1.2.3",
            "~1.2",
            "~1",
            "*",
            "1.x",
            "1.2.x",
            "1.X",
            "1.*",
            "1.0.0 - 2.0.0",
            "1.2 - 2.3.4",
            ">=1.0.0 <2.0.0",
            ">=1.2.3 <1.2.4",
            "1.2.7 || >=1.2.9 <2.0.0",
            ">=1.0.0 <2.0.0 || >=3.0.0",
            ">=1.2.3-alpha.0",
            "~1.2.3-beta.2",
            ">= 0.9.1",
            " >=1",
        ];
        for range in valid {
            assert!(is_range(range), "{range}");
        }
        for range in ["", "not-a-version", "abc", ">=1.0.0 foo", "1.2.3.4"] {
            assert!(SemVerRange::try_from(range.to_string()).is_err(), "{range}");
        }
    }

    #[test]
    fn mod_ids() {
        for id in ["arcana_patch", "arcana-patch", "3x_healing", "123mod", "Arcana", "Test Mod"] {
            assert!(is_mod_id(id), "{id}");
        }
        for id in ["", " ", "mod#1", "mod?1", "mod/sub", "mod\\sub", "mod\nsub", "mod\u{7}"] {
            assert!(!is_mod_id(id), "{id:?}");
        }
    }

    #[test]
    fn semver_matches_std_semver() {
        for version in ["v1.2.3", " 1.2.3-alpha.1+build ", "2026.6.20-aaaaaaa"] {
            assert!(semver(version).is_some(), "{version}");
        }
        for version in ["1.2", "01.2.3", "1.2.3-01", "V1.2.3", "9007199254740992.0.0"] {
            assert!(semver(version).is_none(), "{version}");
        }
    }

    #[test]
    fn accepts_game_ids_with_uppercase_and_spaces() {
        let m = check(json!({"id": "XE038 Patch", "dependencies": {"Sudo Requiem": ">=1.0.0"}}))
            .unwrap();
        assert_eq!(&*m.id, "XE038 Patch");
    }

    #[test]
    fn license_falls_back() {
        let mut value = manifest(json!({}));
        value.as_object_mut().unwrap().shift_remove("license");
        assert_eq!(serde_json::from_value::<Manifest>(value).unwrap().license, ALL_RIGHTS_RESERVED);
        assert_eq!(check(json!({"license": null})).unwrap().license, ALL_RIGHTS_RESERVED);
    }

    #[test]
    fn rejects_invalid_fields() {
        let cases = [
            json!({"schema_version": "2.0"}),
            json!({"description": null}),
            json!({"short_description": "x".repeat(201)}),
            json!({"version": "1.0"}),
            json!({"author": "x"}),
            json!({"source": {"type": "github_archive", "url": "not a url"}}),
            json!({"source": {"type": "zip", "url": "https://example.com/a.zip"}}),
            json!({"yanked": {"reason": ""}}),
            json!({"last_updated": "2025-01-01"}),
            json!({"lua_api_version": 1.5}),
            json!({"package_type": "tileset"}),
        ];
        for case in cases {
            assert!(check(case.clone()).is_err(), "{case}");
        }
        let ok = json!({
            "yanked": {"reason": "broken"},
            "last_updated": "2025-01-01T00:00:00.000Z",
            "package_type": "soundpack",
            "modinfo_url": "https://raw.githubusercontent.com/example/test/main/modinfo.json",
            "uses_lua": true,
            "lua_api_version": 2,
        });
        assert!(check(ok).is_ok());
        let mut missing = manifest(json!({}));
        missing.as_object_mut().unwrap().shift_remove("source");
        assert!(serde_json::from_value::<Checked>(missing).is_err());
    }

    #[test]
    fn cross_field_checks() {
        let release = |v: &str| json!({"version": v, "source": manifest(json!({}))["source"]});
        assert!(check(json!({"previous_releases": [release("0.9.0")]})).is_ok());
        let current = check(json!({"previous_releases": [release("1.0.0")]})).unwrap_err();
        assert!(current.contains("previous_releases"), "{current}");
        assert!(check(json!({"previous_releases": [release("0.9.0"), release("0.9.0")]})).is_err());
        assert!(check(json!({"parent": "arcana"})).is_ok());
        assert!(check(json!({"parent": "arcana", "dependencies": {"arcana": "*"}})).is_ok());
        assert_eq!(
            check(json!({"parent": "Test_Mod"})).unwrap_err(),
            "Mod cannot be its own parent"
        );
        let both = json!({"dependencies": {"Arcana": "*"}, "conflicts": {"arcana": "*"}});
        assert_eq!(
            check(both).unwrap_err(),
            "Mod cannot both depend on and conflict with the same mod"
        );
    }

    #[test]
    fn keeps_unknown_autoupdate_keys_after_known_ones() {
        let m = check(json!({"autoupdate": {"url": "u/$version", "type": "tag", "icon_url": "i"}}))
            .unwrap();
        let out = serde_json::to_string(&m.autoupdate).unwrap();
        assert_eq!(out, r#"{"type":"tag","url":"u/$version","icon_url":"i"}"#);
    }
}
