// SPDX-License-Identifier: GPL-3.0-only
//! User settings, stored as JSON in the app's private config folder.

use std::path::{Path, PathBuf};

use flexwormhole_core::ServerConfig;
use serde::{Deserialize, Serialize};

use crate::tr_noop;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// "system", or a language code such as "en" or "de".
    pub language: String,
    /// Where received files go; None means the Download folder.
    pub receive_dir: Option<PathBuf>,
    /// Copy received text to the clipboard right away.
    pub copy_text: bool,
    /// Use the servers below instead of the public magic-wormhole ones.
    pub custom_server: bool,
    pub rendezvous_url: String,
    pub transit_url: String,
    /// GitHub build: look for updates (opt-in), "stable" or "snapshot",
    /// and when it last looked (seconds since 1970).
    pub update_enabled: bool,
    pub update_channel: String,
    pub update_checked: u64,
}

impl Default for Settings {
    fn default() -> Self {
        let server = ServerConfig::default();
        Self {
            language: "system".into(),
            receive_dir: None,
            copy_text: true,
            custom_server: false,
            rendezvous_url: server.rendezvous_url,
            transit_url: server.transit_url,
            update_enabled: false,
            update_channel: "stable".into(),
            update_checked: 0,
        }
    }
}

impl Settings {
    /// Reads the settings; a missing or broken file gives the defaults.
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let json = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        // Write and rename, so that a crash never leaves half a file.
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, path)
    }

    /// The servers to use, from the settings alone.
    pub fn server(&self) -> ServerConfig {
        if self.custom_server {
            ServerConfig {
                rendezvous_url: self.rendezvous_url.clone(),
                transit_url: self.transit_url.clone(),
            }
        } else {
            ServerConfig::default()
        }
    }
}

/// Checks a rendezvous (mailbox) server address; returns a message for the
/// user if it is not usable (English, to translate with `i18n::tr`).
pub fn check_rendezvous(url: &str) -> Result<(), &'static str> {
    let rest = url
        .strip_prefix("wss://")
        .or_else(|| url.strip_prefix("ws://"))
        .ok_or(tr_noop!("The address must start with ws:// or wss://."))?;
    check_host(rest.split('/').next().unwrap_or(""), false)
}

/// Checks a transit relay address (tcp://host:port).
pub fn check_transit(url: &str) -> Result<(), &'static str> {
    let rest = url.strip_prefix("tcp://").ok_or(tr_noop!(
        "The address must start with tcp://, e.g. tcp://relay.example.org:4001."
    ))?;
    check_host(rest.trim_end_matches('/'), true)
}

fn check_host(host_port: &str, need_port: bool) -> Result<(), &'static str> {
    let (host, port) = match host_port.rsplit_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (host_port, None),
    };
    let host_ok = !host.is_empty()
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '[' | ']' | ':'));
    if !host_ok {
        return Err(tr_noop!(
            "The server name is missing or has invalid characters."
        ));
    }
    match port {
        Some(p) if p.parse::<u16>().is_ok_and(|p| p > 0) => Ok(()),
        Some(_) => Err(tr_noop!("The port must be a number from 1 to 65535.")),
        None if need_port => Err(tr_noop!("The port is missing, e.g. :4001 at the end.")),
        None => Ok(()),
    }
}

/// Checks that new files can be created in `dir`.
pub fn is_writable(dir: &Path) -> bool {
    let probe = dir.join(".flexwormhole-probe");
    let ok = std::fs::write(&probe, b"").is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub/settings.json");
        assert_eq!(Settings::load(&path), Settings::default());
        let s = Settings {
            receive_dir: Some("/tmp/x".into()),
            copy_text: false,
            custom_server: true,
            rendezvous_url: "ws://a:4000/v1".into(),
            transit_url: "tcp://a:4001".into(),
            ..Settings::default()
        };
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path), s);
        assert_eq!(s.server().transit_url, "tcp://a:4001");
        // Unknown and missing fields are fine.
        std::fs::write(&path, r#"{"copy_text":false,"later":1}"#).unwrap();
        let s = Settings::load(&path);
        assert!(!s.copy_text && !s.custom_server);
        assert!(is_writable(dir.path()));
    }

    #[test]
    fn checks_addresses() {
        assert!(check_rendezvous("ws://relay.magic-wormhole.io:4000/v1").is_ok());
        assert!(check_rendezvous("wss://example.org/v1").is_ok());
        assert!(check_rendezvous("http://example.org").is_err());
        assert!(check_rendezvous("ws://:4000").is_err());
        assert!(check_rendezvous("ws://host:99999/v1").is_err());
        assert!(check_transit("tcp://transit.magic-wormhole.io:4001").is_ok());
        assert!(check_transit("tcp://transit.magic-wormhole.io").is_err());
        assert!(check_transit("ws://x:1").is_err());
    }
}
