//! Checks that manifest download, icon and modinfo URLs are reachable.

use crate::manifest::{Manifest, parse_manifest};
use std::{fs, path::Path, time::Duration};

const RETRIES: u32 = 3;
const RETRY_DELAY: Duration = if cfg!(test) { Duration::ZERO } else { Duration::from_secs(5) };

pub struct UrlCheck {
    pub url: String,
    pub ok: bool,
    /// HTTP status, or the request error when there was no response.
    pub detail: String,
}

/// HEAD request that follows redirects and retries server errors and network failures.
pub fn check_url(url: &str) -> UrlCheck {
    let mut attempt = 1;
    loop {
        let response = ureq::head(url)
            .config()
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(30)))
            .build()
            .call();
        let (retry, detail) = match &response {
            Ok(r) if r.status().is_success() => (false, r.status().as_u16().to_string()),
            Ok(r) => (r.status().is_server_error(), r.status().as_u16().to_string()),
            Err(e) => (true, e.to_string()),
        };
        if !retry || attempt == RETRIES {
            let ok = response.is_ok_and(|r| r.status().is_success());
            return UrlCheck { url: url.into(), ok, detail };
        }
        let reason = if response.is_ok() { detail.as_str() } else { "error" };
        println!("  RETRY\t{reason}\t{url}");
        std::thread::sleep(RETRY_DELAY);
        attempt += 1;
    }
}

pub fn manifest_urls(m: &Manifest) -> Vec<String> {
    [Some(&*m.source.url), m.icon_url.as_deref(), m.modinfo_url.as_deref()]
        .into_iter()
        .flatten()
        .map(Into::into)
        .collect()
}

/// Checks a manifest's URLs in parallel and prints each result as it arrives.
fn check_file(path: &Path) -> Result<Vec<UrlCheck>, String> {
    let manifest = parse_manifest(&fs::read_to_string(path).map_err(|e| e.to_string())?)?;
    println!("Checking {}", path.display());
    Ok(std::thread::scope(|scope| {
        let threads: Vec<_> = manifest_urls(&manifest)
            .into_iter()
            .map(|url| {
                scope.spawn(move || {
                    let result = check_url(&url);
                    println!(
                        "  {}\t{}\t{url}",
                        if result.ok { "OK" } else { "ERROR" },
                        result.detail
                    );
                    result
                })
            })
            .collect();
        threads.into_iter().map(|t| t.join().expect("URL check thread panicked")).collect()
    }))
}

pub fn run(target: &Path) -> Result<bool, String> {
    if !fs::metadata(target).map_err(|e| e.to_string())?.is_dir() {
        let failed: Vec<_> = check_file(target)?.into_iter().filter(|r| !r.ok).collect();
        if !failed.is_empty() {
            println!("\nFailed URLs:");
            failed.iter().for_each(|r| println!("  {}\t{}", r.detail, r.url));
        }
        return Ok(failed.is_empty());
    }
    println!("Checking URLs in {}/\n", target.display());
    let (mut total, mut failed) = (0, vec![]);
    for path in crate::manifest_files(target)? {
        if path.file_name().unwrap_or_default().to_string_lossy().starts_with('_') {
            continue;
        }
        match check_file(&path) {
            Ok(results) => {
                total += results.len();
                failed.extend(
                    results
                        .into_iter()
                        .filter(|r| !r.ok)
                        .map(|r| format!("  {}\t{}", r.detail, r.url)),
                );
            }
            Err(error) => eprintln!("Error processing {}: {error}", path.display()),
        }
    }
    println!("\nChecked {total} URLs");
    if failed.is_empty() {
        println!("All URLs OK!");
    } else {
        println!("\nFailed URLs ({}):", failed.len());
        failed.iter().for_each(|line| println!("{line}"));
    }
    Ok(failed.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::tests::manifest;
    use serde_json::json;

    #[test]
    fn extracts_present_urls_in_order() {
        let parse = |patch| serde_json::from_value::<Manifest>(manifest(patch)).unwrap();
        let source = "https://github.com/test/test-mod/archive/refs/heads/main.zip";
        assert_eq!(manifest_urls(&parse(json!({}))), [source]);
        let all = parse(json!({
            "icon_url": "https://example.com/icon.png",
            "modinfo_url": "https://example.com/modinfo.json",
            "homepage": "https://example.com",
        }));
        assert_eq!(
            manifest_urls(&all),
            [source, "https://example.com/icon.png", "https://example.com/modinfo.json"]
        );
    }

    #[test]
    fn retries_server_errors_only() {
        let mut server = mockito::Server::new();
        let ok = server.mock("HEAD", "/ok").with_status(200).expect(2).create();
        let missing = server.mock("HEAD", "/missing").with_status(404).expect(1).create();
        let flaky = server.mock("HEAD", "/flaky").with_status(503).expect(3).create();
        let moved =
            server.mock("HEAD", "/moved").with_status(301).with_header("location", "/ok").create();
        let check = |path: &str| check_url(&format!("{}{path}", server.url()));
        assert!(check("/ok").ok);
        let result = check("/missing");
        assert_eq!((result.ok, result.detail.as_str()), (false, "404"));
        assert_eq!(check("/flaky").detail, "503");
        assert!(check("/moved").ok);
        let unreachable = check_url("http://127.0.0.1:9/");
        assert!(!unreachable.ok && !unreachable.detail.is_empty());
        for mock in [ok, missing, flaky, moved] {
            mock.assert();
        }
    }

    #[test]
    fn run_reports_failures() {
        let mut server = mockito::Server::new();
        server.mock("HEAD", "/a.zip").with_status(200).create();
        server.mock("HEAD", "/icon.png").with_status(404).create();
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, patch| {
            let value = manifest(patch);
            fs::write(dir.path().join(name), crate::yaml::stringify(&value)).unwrap();
        };
        let source = json!({"type": "direct_url", "url": format!("{}/a.zip", server.url())});
        write("good.yaml", json!({"source": source}));
        assert!(run(dir.path()).unwrap());
        write(
            "bad.yaml",
            json!({"source": source, "icon_url": format!("{}/icon.png", server.url())}),
        );
        fs::write(dir.path().join("invalid.yaml"), "id: x\n").unwrap();
        assert!(!run(dir.path()).unwrap());
        assert!(!run(&dir.path().join("bad.yaml")).unwrap());
        assert!(run(&dir.path().join("invalid.yaml")).is_err());
    }
}
