//! GitHub REST API client and GitHub URL helpers.

use regex::Regex;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::{cell::RefCell, collections::HashMap, process::Command, sync::LazyLock, time::Duration};

pub const API: &str = "https://api.github.com";
const MAX_WAIT: Duration = Duration::from_secs(30);

/// Reads a token from `GITHUB_TOKEN`, `GH_TOKEN`, or `gh auth token`.
pub fn token() -> Option<String> {
    let env = ["GITHUB_TOKEN", "GH_TOKEN"].into_iter().filter_map(|key| std::env::var(key).ok());
    let gh =
        || Command::new("gh").args(["auth", "token"]).output().ok().filter(|o| o.status.success());
    env.map(|t| t.trim().to_string()).find(|t| !t.is_empty()).or_else(|| {
        Some(String::from_utf8_lossy(&gh()?.stdout).trim().to_string()).filter(|t| !t.is_empty())
    })
}

pub struct GitHub {
    pub api: String,
    pub token: Option<String>,
    pub user_agent: &'static str,
    /// Retries after any failure, with exponential backoff and rate-limit waits.
    pub max_retries: u32,
    pub cache: RefCell<HashMap<String, Value>>,
}

impl GitHub {
    pub fn new(token: Option<String>, user_agent: &'static str, max_retries: u32) -> Self {
        Self { api: API.into(), token, user_agent, max_retries, cache: RefCell::default() }
    }

    /// Fetches `{api}{path}` as JSON, caching raw responses by URL.
    pub fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, String> {
        let url = format!("{}{path}", self.api);
        if let Some(raw) = self.cache.borrow().get(&url) {
            return serde_json::from_value(raw.clone()).map_err(|e| e.to_string());
        }
        let mut last_error = String::new();
        for attempt in 0..=self.max_retries {
            let backoff = Duration::from_millis(250 << attempt).min(MAX_WAIT);
            let (delay, error) = match self.request(&url) {
                Ok(raw) => {
                    self.cache.borrow_mut().insert(url, raw.clone());
                    return serde_json::from_value(raw).map_err(|e| e.to_string());
                }
                Err((delay, error)) => (delay.unwrap_or(backoff), error),
            };
            last_error = error;
            if attempt < self.max_retries {
                std::thread::sleep(delay);
            }
        }
        Err(last_error)
    }

    /// Sends one request. On failure, returns the rate-limit wait (if any) and the error.
    fn request(&self, url: &str) -> Result<Value, (Option<Duration>, String)> {
        let mut request = ureq::get(url)
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", self.user_agent)
            .header("X-GitHub-Api-Version", "2022-11-28")
            .config()
            .http_status_as_error(false)
            .build();
        if let Some(token) = &self.token {
            request = request.header("Authorization", format!("Bearer {token}"));
        }
        let mut response = request.call().map_err(|e| (None, e.to_string()))?;
        let status = response.status();
        let body =
            response.body_mut().with_config().limit(1 << 30).read_to_string().unwrap_or_default();
        if status.is_success() {
            return serde_json::from_str(&body).map_err(|e| (None, e.to_string()));
        }
        let header = |name| response.headers().get(name).and_then(|v| v.to_str().ok());
        let rate_limited = [403, 429].contains(&status.as_u16());
        let retry_after =
            header("retry-after").and_then(|s| s.parse::<f64>().ok()).filter(|s| *s >= 0.0);
        let reset = (header("x-ratelimit-remaining") == Some("0"))
            .then(|| header("x-ratelimit-reset")?.parse::<f64>().ok())
            .flatten()
            .map(|reset| reset - chrono::Utc::now().timestamp_millis() as f64 / 1000.0)
            .filter(|wait| *wait > 0.0);
        let delay = retry_after
            .or(reset)
            .filter(|_| rate_limited)
            .map(|seconds| Duration::from_secs_f64(seconds).min(MAX_WAIT));
        let detail: String = body.chars().take(200).collect();
        let detail = if body.is_empty() { String::new() } else { format!(" ({detail})") };
        let reason = status.canonical_reason().unwrap_or_default();
        Err((delay, format!("GitHub API request failed: {} {reason}{detail}", status.as_u16())))
    }
}

/// Owner and repository from a GitHub URL or `owner/repo` shorthand.
pub fn parse_repo(url: &str) -> Option<(String, String)> {
    static PATTERNS: LazyLock<[Regex; 2]> = LazyLock::new(|| {
        [r"(?i)^https?://github\.com/([^/]+)/([^/]+?)(?:\.git)?(?:/|$)", r"^([^/]+)/([^/]+)$"]
            .map(|p| Regex::new(p).unwrap())
    });
    let captures = PATTERNS.iter().find_map(|p| p.captures(url))?;
    let repo = &captures[2];
    Some((captures[1].to_string(), repo.strip_suffix(".git").unwrap_or(repo).to_string()))
}

/// `https://github.com/{owner}/{repo}` of any URL that contains `github.com/{owner}/{repo}`.
pub fn repo_url(url: &str) -> Option<String> {
    static PATTERN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"github\.com/([^/]+)/([^/]+)").unwrap());
    let captures = PATTERN.captures(url)?;
    let repo = &captures[2];
    Some(format!(
        "https://github.com/{}/{}",
        &captures[1],
        repo.strip_suffix(".git").unwrap_or(repo)
    ))
}

/// `encodeURIComponent`.
pub fn encode(s: &str) -> String {
    use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
    const SET: &percent_encoding::AsciiSet = &NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'_')
        .remove(b'.')
        .remove(b'!')
        .remove(b'~')
        .remove(b'*')
        .remove(b'\'')
        .remove(b'(')
        .remove(b')');
    utf8_percent_encode(s, SET).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_repo_urls() {
        let repo = Some(("owner".to_string(), "repo".to_string()));
        for url in [
            "https://github.com/owner/repo",
            "https://github.com/owner/repo/",
            "https://github.com/owner/repo.git",
            "https://github.com/owner/repo/tree/main/path",
            "HTTP://GitHub.com/owner/repo",
            "owner/repo",
        ] {
            assert_eq!(parse_repo(url), repo, "{url}");
        }
        assert_eq!(parse_repo("not-a-url"), None);
        assert_eq!(parse_repo("https://gitlab.com/owner/repo"), None);
    }

    #[test]
    fn extracts_repo_url() {
        let archive = "https://github.com/o/r.git/archive/refs/heads/main.zip";
        assert_eq!(repo_url(archive).as_deref(), Some("https://github.com/o/r"));
        assert_eq!(repo_url("https://example.com/o/r"), None);
    }

    #[test]
    fn encodes_like_encode_uri_component() {
        assert_eq!(encode("feature/x y~'()*!"), "feature%2Fx%20y~'()*!");
        assert_eq!(encode("한"), "%ED%95%9C");
    }

    #[test]
    fn retries_then_reports_status() {
        let mut server = mockito::Server::new();
        let mock = server.mock("GET", "/x").with_status(404).with_body("nope").expect(2).create();
        let github = GitHub { api: server.url(), ..GitHub::new(Some("t".into()), "ua", 1) };
        let error = github.get::<Value>("/x").unwrap_err();
        assert_eq!(error, "GitHub API request failed: 404 Not Found (nope)");
        mock.assert();
    }

    #[test]
    fn sends_headers_and_caches() {
        let mut server = mockito::Server::new();
        let mock = server
            .mock("GET", "/repos/o/r")
            .match_header("authorization", "Bearer t")
            .match_header("user-agent", "ua")
            .match_header("x-github-api-version", "2022-11-28")
            .with_body(r#"{"default_branch":"main"}"#)
            .expect(1)
            .create();
        let github = GitHub { api: server.url(), ..GitHub::new(Some("t".into()), "ua", 0) };
        for _ in 0..2 {
            assert_eq!(github.get::<Value>("/repos/o/r").unwrap()["default_branch"], "main");
        }
        mock.assert();
    }
}
