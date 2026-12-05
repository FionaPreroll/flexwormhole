// SPDX-License-Identifier: GPL-3.0-only
// Derived from wormhole-app/wormhole (rust/src/wormhole/helpers.rs at 9b6c328),
// Copyright (C) 2025 Lukas Heiligenbrunner, GPL-3.0-or-later.

use magic_wormhole::rendezvous::DEFAULT_RENDEZVOUS_SERVER;
use magic_wormhole::transfer::{APPID, AppVersion};
use magic_wormhole::{AppConfig, transit};
use std::borrow::Cow;

use crate::Error;

/// Servers that help two devices find each other and relay data if they
/// can't connect directly. Defaults to the public magic-wormhole servers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerConfig {
    pub rendezvous_url: String,
    pub transit_url: String,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            rendezvous_url: DEFAULT_RENDEZVOUS_SERVER.to_string(),
            transit_url: transit::DEFAULT_RELAY_SERVER.to_string(),
        }
    }
}

impl ServerConfig {
    pub(crate) fn relay_hints(&self) -> Result<Vec<transit::RelayHint>, Error> {
        let url = self
            .transit_url
            .parse()
            .map_err(|e| Error::Config(format!("transit URL: {e}")))?;
        let hint = transit::RelayHint::from_urls(None, [url])
            .map_err(|e| Error::Config(format!("transit URL: {e}")))?;
        Ok(vec![hint])
    }

    pub(crate) fn app_config(&self) -> AppConfig<AppVersion> {
        AppConfig {
            id: APPID,
            rendezvous_url: Cow::from(self.rendezvous_url.clone()),
            app_version: AppVersion::default(),
        }
    }
}
