// SPDX-License-Identifier: GPL-3.0-only
//! The opt-in updater of the GitHub build: where to look, what version.json
//! says and whether it is newer. Downloading and installing is done by the
//! Java side (android/app/src/github). Only built with the feature
//! "self-update"; F-Droid and Play builds leave it out.

use serde::Deserialize;

use crate::tr;

const RELEASES: &str = "https://github.com/FionaPreroll/flexwormhole/releases";

/// At most one automatic check per day.
pub const CHECK_INTERVAL_SECS: u64 = 24 * 60 * 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channel {
    /// Tagged releases (vX.Y.Z).
    Stable,
    /// The automatic build of every push to main.
    Snapshot,
}

impl Channel {
    pub fn from_setting(s: &str) -> Self {
        if s == "snapshot" {
            Channel::Snapshot
        } else {
            Channel::Stable
        }
    }

    pub fn setting(self) -> &'static str {
        match self {
            Channel::Stable => "stable",
            Channel::Snapshot => "snapshot",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Channel::Stable => tr!("Stable versions"),
            Channel::Snapshot => tr!("Snapshots: every new state, untested"),
        }
    }

    /// Where the channel's version.json is.
    pub fn url(self) -> String {
        match self {
            // GitHub sends this to the newest release that is not a
            // pre-release.
            Channel::Stable => format!("{RELEASES}/latest/download/version.json"),
            Channel::Snapshot => format!("{RELEASES}/download/snapshot/version.json"),
        }
    }
}

/// version.json, published next to each APK by the release workflows.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    pub version_name: String,
    pub version_code: i64,
    pub apk: String,
    pub sha256: String,
    #[serde(default)]
    pub notes: String,
}

/// Parses version.json and checks that the APK comes from this project's
/// releases over https.
pub fn parse(json: &str) -> Result<Release, String> {
    let release: Release =
        serde_json::from_str(json).map_err(|e| tr!("version.json is invalid: {}", e))?;
    if !release.apk.starts_with(&format!("{RELEASES}/download/")) {
        return Err(tr!("version.json points to a foreign address.").into());
    }
    let hex = release.sha256.len() == 64 && release.sha256.chars().all(|c| c.is_ascii_hexdigit());
    if !hex {
        return Err(tr!("version.json has no valid checksum.").into());
    }
    Ok(release)
}

/// The release, if it is newer than the installed version.
pub fn newer(release: Release, installed_code: i64) -> Option<Release> {
    (release.version_code > installed_code).then_some(release)
}

/// Seconds since 1970, for the time of the last check.
pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const JSON: &str = r#"{
        "versionName": "0.2.0",
        "versionCode": 200000,
        "apk": "https://github.com/FionaPreroll/flexwormhole/releases/download/v0.2.0/flexwormhole-0.2.0.apk",
        "sha256": "8abdfd4f00000000000000000000000000000000000000000000000000698c70"
    }"#;

    #[test]
    fn parses_and_compares() {
        let r = parse(JSON).unwrap();
        assert_eq!(r.version_code, 200000);
        assert!(newer(r.clone(), 100013).is_some());
        assert!(newer(r, 200000).is_none());
    }

    #[test]
    fn rejects_other_hosts_and_bad_sums() {
        let evil = JSON.replace("https://github.com/FionaPreroll", "https://example.org/x");
        assert!(parse(&evil).is_err());
        let short = JSON.replace("698c70", "");
        assert!(parse(&short).is_err());
        assert!(parse("{}").is_err());
    }

    #[test]
    fn channels() {
        assert_eq!(Channel::from_setting("snapshot"), Channel::Snapshot);
        assert_eq!(Channel::from_setting(""), Channel::Stable);
        assert!(
            Channel::Stable
                .url()
                .ends_with("/latest/download/version.json")
        );
        assert!(Channel::Snapshot.url().contains("/download/snapshot/"));
    }
}
