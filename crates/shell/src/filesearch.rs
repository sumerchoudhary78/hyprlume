//! File search for the launcher's `/` prefix: recently used files plus
//! `plocate`/`fd` hits, gathered off the UI thread with a hard timeout.
//!
//! Parsing and merging are pure and unit-tested; only [`search_files`] shells
//! out, and callers must run it on a background executor.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How long an external search tool may run before it is killed.
pub const SEARCH_TIMEOUT: Duration = Duration::from_secs(1);
/// Result rows the launcher keeps from one file search.
pub const SEARCH_LIMIT: usize = 24;

/// `~/.local/share/recently-used.xbel` (honouring `XDG_DATA_HOME`).
pub fn recent_used_path() -> PathBuf {
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."))
                .join(".local")
                .join("share")
        });
    data.join("recently-used.xbel")
}

/// Percent-decode a URI path component (`%20` -> space), UTF-8 lossily.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = if bytes[i] == b'%' && i + 2 < bytes.len() {
            match (
                (bytes[i + 1] as char).to_digit(16),
                (bytes[i + 2] as char).to_digit(16),
            ) {
                (Some(hi), Some(lo)) => Some((hi * 16 + lo) as u8),
                _ => None,
            }
        } else {
            None
        };
        if let Some(byte) = hex {
            out.push(byte);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Extract `file://` bookmark hrefs from an XBEL document, in document
/// order (most recently used first), de-duplicated.
pub fn parse_recently_used(text: &str) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("href=\"") {
        let after = &rest[at + 6..];
        let Some(end) = after.find('"') else { break };
        let href = &after[..end];
        rest = &after[end..];
        let Some(path) = href.strip_prefix("file://") else {
            continue;
        };
        let path = PathBuf::from(percent_decode(path));
        if !path.as_os_str().is_empty() && !out.contains(&path) {
            out.push(path);
        }
    }
    out
}

/// Recent files that still exist, most recent first. Empty when unreadable.
pub fn load_recent_files() -> Vec<PathBuf> {
    let Ok(text) = std::fs::read_to_string(recent_used_path()) else {
        return Vec::new();
    };
    parse_recently_used(&text)
        .into_iter()
        .filter(|p| p.exists())
        .collect()
}

/// Recently used files whose path contains `query` (all of them for an
/// empty query), most recent first.
pub fn recent_matches<'a>(query: &str, recent: &'a [PathBuf]) -> Vec<&'a Path> {
    let q = query.trim().to_ascii_lowercase();
    recent
        .iter()
        .filter(|p| q.is_empty() || p.to_string_lossy().to_ascii_lowercase().contains(&q))
        .map(PathBuf::as_path)
        .collect()
}

/// Merge recent matches ahead of external hits, de-duplicated, capped.
pub fn merge_results(recent: &[PathBuf], external: &[PathBuf], limit: usize) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for path in recent.iter().chain(external) {
        if !out.contains(path) {
            out.push(path.clone());
        }
        if out.len() >= limit {
            break;
        }
    }
    out
}

fn is_executable_file(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.metadata()
            .map(|m| m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn find_on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|candidate| is_executable_file(candidate))
}

/// Run `program args..`, returning stdout, or empty on spawn failure,
/// non-zero exit, invalid capture, or when `timeout` expires (the child is
/// killed so a stuck index search never outlives the launcher query).
pub fn run_capture_timeout(program: &str, args: &[&str], timeout: Duration) -> String {
    use std::io::Read;
    use std::process::{Command, Stdio};
    let mut child = match Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(_) => return String::new(),
    };
    // Drain stdout on a thread so a chatty tool cannot deadlock against a
    // full pipe while we poll for exit.
    let reader = child.stdout.take().map(|mut out| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = out.read_to_end(&mut buf);
            String::from_utf8_lossy(&buf).into_owned()
        })
    });
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(_status)) => {
                return reader.and_then(|h| h.join().ok()).unwrap_or_default();
            }
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(10));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = reader.map(|h| h.join());
                return String::new();
            }
        }
    }
}

/// External hits for `query` via `plocate` when installed, else `fd`;
/// empty when neither exists or the query is empty.
pub fn external_search(query: &str, limit: usize) -> Vec<PathBuf> {
    let query = query.trim();
    if query.is_empty() || query.starts_with('-') {
        return Vec::new();
    }
    if let Some(plocate) = find_on_path("plocate") {
        // Bounded and case-insensitive: an unbounded common word (231k hits for
        // "hyprlume" with build trees indexed) outlasts the timeout and
        // returns nothing at all.
        let cap = (limit * 4).to_string();
        let out = run_capture_timeout(
            &plocate.to_string_lossy(),
            &["-i", "-l", &cap, "--", query],
            SEARCH_TIMEOUT,
        );
        return out
            .lines()
            .map(|l| PathBuf::from(l.trim()))
            .filter(|p| !p.as_os_str().is_empty())
            .take(limit)
            .collect();
    }
    if let Some(fd) = find_on_path("fd") {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let limit_text = limit.to_string();
        let out = run_capture_timeout(
            &fd.to_string_lossy(),
            &[
                "--type",
                "f",
                "--max-results",
                &limit_text,
                "--",
                query,
                &home.to_string_lossy(),
            ],
            SEARCH_TIMEOUT,
        );
        return out
            .lines()
            .map(|l| PathBuf::from(l.trim()))
            .filter(|p| !p.as_os_str().is_empty())
            .take(limit)
            .collect();
    }
    Vec::new()
}

/// Full search: recent matches first, then external hits. `external` is
/// injectable for deterministic tests.
pub fn search_with(
    query: &str,
    recent: &[PathBuf],
    limit: usize,
    external: &dyn Fn(&str, usize) -> Vec<PathBuf>,
) -> Vec<PathBuf> {
    let recents: Vec<PathBuf> = recent_matches(query, recent)
        .into_iter()
        .map(Path::to_path_buf)
        .collect();
    let hits = if query.trim().is_empty() {
        Vec::new()
    } else {
        external(query, limit)
    };
    merge_results(&recents, &hits, limit)
}

/// Search with whichever external tool is installed. Blocking: call off
/// the UI thread.
pub fn search_files(query: &str, recent: &[PathBuf], limit: usize) -> Vec<PathBuf> {
    search_with(query, recent, limit, &external_search)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_xbel_hrefs_in_order_and_dedupes() {
        let xbel = r#"<xbel>
          <bookmark href="file:///home/u/My%20Report.pdf" modified="2026-01-01"><info><metadata owner="http://freedesktop.org"><mime type="application/pdf"/></metadata></info></bookmark>
          <bookmark href="https://example.com/page" modified="2026-01-01"></bookmark>
          <bookmark href="file:///home/u/notes.txt" modified="2026-01-01"></bookmark>
          <bookmark href="file:///home/u/My%20Report.pdf" modified="2026-01-02"></bookmark>
          <bookmark href="file:///home/u/caf%C3%A9.md" modified="2026-01-03"></bookmark>
        </xbel>"#;
        assert_eq!(
            parse_recently_used(xbel),
            [
                PathBuf::from("/home/u/My Report.pdf"),
                PathBuf::from("/home/u/notes.txt"),
                PathBuf::from("/home/u/café.md"),
            ]
        );
        assert!(parse_recently_used("").is_empty());
        assert!(parse_recently_used("<xbel></xbel>").is_empty());
    }

    #[test]
    fn percent_decoding_handles_bad_sequences() {
        assert_eq!(percent_decode("a%20b%zz%2"), "a b%zz%2");
        assert_eq!(percent_decode("%41%42"), "AB");
    }

    #[test]
    fn recent_matches_filter_case_insensitively_and_keep_recency() {
        let recent = vec![
            PathBuf::from("/home/u/Documents/Report.PDF"),
            PathBuf::from("/home/u/notes.txt"),
            PathBuf::from("/tmp/report-draft.md"),
        ];
        let hits = recent_matches("report", &recent);
        assert_eq!(
            hits,
            [
                Path::new("/home/u/Documents/Report.PDF"),
                Path::new("/tmp/report-draft.md"),
            ]
        );
        assert_eq!(recent_matches("", &recent).len(), 3);
        assert!(recent_matches("zzz", &recent).is_empty());
    }

    #[test]
    fn merge_puts_recents_first_dedupes_and_caps() {
        let recent = vec![PathBuf::from("/a/one"), PathBuf::from("/a/two")];
        let external = vec![
            PathBuf::from("/a/two"),
            PathBuf::from("/a/three"),
            PathBuf::from("/a/four"),
        ];
        assert_eq!(
            merge_results(&recent, &external, 3),
            [
                PathBuf::from("/a/one"),
                PathBuf::from("/a/two"),
                PathBuf::from("/a/three")
            ]
        );
    }

    #[test]
    fn search_with_injected_tool_merges_and_skips_tool_for_empty_query() {
        let recent = vec![
            PathBuf::from("/home/u/report.pdf"),
            PathBuf::from("/home/u/other.txt"),
        ];
        let hits = search_with("report", &recent, SEARCH_LIMIT, &|_, _| {
            vec![
                PathBuf::from("/home/u/report.pdf"),
                PathBuf::from("/var/report.log"),
            ]
        });
        assert_eq!(
            hits,
            [
                PathBuf::from("/home/u/report.pdf"),
                PathBuf::from("/var/report.log")
            ]
        );
        // Empty query: recents only, tool never consulted.
        let hits = search_with("", &recent, SEARCH_LIMIT, &|_, _| panic!("no tool call"));
        assert_eq!(hits.len(), 2);
    }

    #[test]
    fn capture_times_out_and_kills_slow_children() {
        let started = Instant::now();
        let out = run_capture_timeout("sleep", &["5"], Duration::from_millis(100));
        assert!(out.is_empty());
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "timeout must bound the wait: {:?}",
            started.elapsed()
        );
        assert_eq!(run_capture_timeout("true", &[], Duration::from_secs(1)), "");
        assert_eq!(
            run_capture_timeout("hyprlume-no-such-program", &[], Duration::from_secs(1)),
            ""
        );
    }
}
