//! Lightweight, non-blocking GitHub Release update checker for `syncro-gui`.

use std::process::{Command, Stdio};

/// Current application version compiled into `syncro-gui`.
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

const RELEASES_LATEST_API: &str =
    "https://api.github.com/repos/MarkOne-dev/SyncroInput/releases/latest";
const RELEASES_FALLBACK_URL: &str =
    "https://github.com/MarkOne-dev/SyncroInput/releases/latest";

/// Metadata describing an available newer SyncroInput release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateInfo {
    /// Release tag (e.g., `v0.5.0`).
    pub version: String,
    /// HTTPS URL pointing to the GitHub release page.
    pub release_url: String,
    /// `true` when installed under `/usr/bin` (likely managed by AUR/pacman/distro).
    pub managed_by_package_manager: bool,
}

/// Checks GitHub Releases for a newer version.
///
/// Designed to be called from a background thread; returns `None` quietly on
/// offline systems, missing `curl`, rate limits, or when already up to date.
pub fn check_for_update() -> Option<UpdateInfo> {
    let output = Command::new("curl")
        .args([
            "-fsSL",
            "--max-time",
            "6",
            "-H",
            "Accept: application/vnd.github+json",
            "-H",
            "User-Agent: SyncroInput",
            RELEASES_LATEST_API,
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;

    if !output.status.success() {
        return None;
    }

    let body: serde_json::Value = serde_json::from_slice(&output.stdout).ok()?;
    let tag_name = body.get("tag_name")?.as_str()?.trim();
    if !is_newer_version(tag_name, CURRENT_VERSION) {
        return None;
    }

    let release_url = body
        .get("html_url")
        .and_then(|v| v.as_str())
        .filter(|url| url.starts_with("https://"))
        .unwrap_or(RELEASES_FALLBACK_URL)
        .to_owned();

    Some(UpdateInfo {
        version: tag_name.to_owned(),
        release_url,
        managed_by_package_manager: is_package_manager_install(),
    })
}

/// Opens the given HTTPS release URL in the user's default browser.
pub fn open_release_url(url: &str) {
    if !url.starts_with("https://") {
        return;
    }
    let _ = Command::new("xdg-open")
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

/// Returns `true` when `latest_tag` represents a strictly newer SemVer triplet
/// than `current_version`.
pub fn is_newer_version(latest_tag: &str, current_version: &str) -> bool {
    match (parse_semver(latest_tag), parse_semver(current_version)) {
        (Some(latest), Some(current)) => latest > current,
        _ => false,
    }
}

fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim().strip_prefix('v').unwrap_or(raw.trim());
    let mut parts = trimmed.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch_raw = parts.next()?;
    let patch_digits = patch_raw.split('-').next()?;
    let patch = patch_digits.parse::<u64>().ok()?;
    Some((major, minor, patch))
}

fn is_package_manager_install() -> bool {
    std::env::current_exe()
        .ok()
        .is_some_and(|path| path.starts_with("/usr/bin"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_numerically() {
        assert!(is_newer_version("v0.10.0", "0.4.0"));
        assert!(is_newer_version("v0.4.1", "0.4.0"));
        assert!(is_newer_version("1.0.0", "v0.9.9"));
        assert!(!is_newer_version("v0.4.0", "0.4.0"));
        assert!(!is_newer_version("v0.3.9", "0.4.0"));
        assert!(!is_newer_version("invalid", "0.4.0"));
    }
}
