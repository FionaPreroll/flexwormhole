// SPDX-License-Identifier: GPL-3.0-only
//! Transfer logic for Flexwormhole: sending and receiving files, folders and
//! text with magic-wormhole. Parts are derived from wormhole-app/wormhole
//! (GPL-3.0-or-later); each such file says so at the top.

use std::path::PathBuf;

// Only here for their features: TLS (wss://) for magic-wormhole's websocket.
use async_tungstenite as _;
use rustls as _;

mod cancel;
mod code;
mod config;
mod names;
mod transfer;
mod zip;

pub use cancel::CancelToken;
pub use code::{CODE_WORDS, CodeInput, complete_code, parse_code, transfer_uri};
pub use config::ServerConfig;
pub use names::{free_path, sanitize_filename};
pub use transfer::{Connection, Event, EventSink, Outcome, SendOptions, receive, send, send_text};

/// Version of this crate, shown in the UI.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Why a transfer failed.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("nothing to send")]
    NothingToSend,
    #[error("could not pack the files: {0}")]
    Zip(std::io::Error),
    #[error("invalid server setting: {0}")]
    Config(String),
    #[error("could not connect: {0}")]
    Connection(String),
    #[error("transfer failed: {0}")]
    Transfer(String),
    #[error("invalid code: {0}")]
    InvalidCode(String),
    #[error("no free file name for {0}")]
    NoFreeName(String),
    #[error("could not create {0}: {1}")]
    FileOpen(PathBuf, std::io::Error),
}
