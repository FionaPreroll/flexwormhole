// SPDX-License-Identifier: GPL-3.0-only
// Derived from wormhole-app/wormhole (rust/src/wormhole/{send,receive,handler}.rs
// and rust/src/api/wormhole.rs at 9b6c328), Copyright (C) 2025 Lukas
// Heiligenbrunner, GPL-3.0-or-later.
// Changes: one entry point each for sending and receiving, events through a
// callback instead of a Flutter stream, errors as a Result, a whole folder
// is zipped like several files.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::str::FromStr;

use magic_wormhole::transit::{self, TransitInfo};
use magic_wormhole::{Code, MailboxConnection, Wormhole, transfer};

use crate::names::{free_path, sanitize_filename};
use crate::zip::{create_zip, list_folder};
use crate::{CancelToken, Error, ServerConfig};

/// How the two devices ended up connected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Connection {
    /// Directly, e.g. in the same network; the peer's address.
    Direct(String),
    /// Through the transit relay server; its name or address.
    Relay(String),
}

/// Progress of a transfer, in the order it happens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// Packing several files or a folder into one zip file.
    Zipping { done: u64, total: u64 },
    /// Connecting to the rendezvous server.
    Connecting,
    /// The code the receiver has to enter (sending only).
    Code(String),
    /// What the sender offers (receiving only), before it is accepted.
    Offer { name: String, size: u64 },
    /// The devices are connected.
    Connected(Connection),
    /// Bytes transferred so far.
    Progress { done: u64, total: u64 },
}

/// How a transfer ended, if not with an error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Everything was sent; the name the receiver got.
    Sent {
        name: String,
    },
    /// The file was saved at `path`.
    Received {
        path: PathBuf,
    },
    /// A text message, e.g. from `wormhole send --text`.
    ReceivedText(String),
    Cancelled,
}

/// Receives the events of one transfer.
pub type EventSink = Rc<dyn Fn(Event)>;

/// Options for [`send`].
#[derive(Clone, Debug)]
pub struct SendOptions {
    pub server: ServerConfig,
    /// Number of words in the code, after the number. 2 is the usual.
    pub code_words: usize,
    /// Where to put the temporary zip file when sending several files or a
    /// folder.
    pub temp_dir: PathBuf,
}

/// Sends files or a folder. One file is sent as it is; several files or a
/// folder are packed into a zip file first, like wormhole-app does.
pub async fn send(
    paths: &[PathBuf],
    options: &SendOptions,
    events: EventSink,
    cancel: &CancelToken,
) -> Result<Outcome, Error> {
    let (file, name, temp) = match paths {
        [] => return Err(Error::NothingToSend),
        [single] if single.is_file() => (single.clone(), file_name(single), None),
        _ => {
            let (files, name) = if let [folder] = paths {
                (
                    list_folder(folder).map_err(Error::Zip)?,
                    format!("{}.zip", file_name(folder)),
                )
            } else {
                let files = paths.iter().map(|p| (p.clone(), file_name(p))).collect();
                (files, format!("{}.zip", stem(&paths[0])))
            };
            if files.is_empty() {
                return Err(Error::NothingToSend);
            }
            let ev = events.clone();
            let zip = create_zip(
                &files,
                &options.temp_dir,
                |done, total| ev(Event::Zipping { done, total }),
                cancel,
            )
            .map_err(Error::Zip)?;
            match zip {
                Some(zip) => (zip.clone(), name, Some(zip)),
                None => return Ok(Outcome::Cancelled),
            }
        }
    };

    let result = send_file(&file, &name, options, events, cancel).await;
    if let Some(temp) = temp {
        let _ = std::fs::remove_file(temp);
    }
    result
}

async fn send_file(
    path: &Path,
    name: &str,
    options: &SendOptions,
    events: EventSink,
    cancel: &CancelToken,
) -> Result<Outcome, Error> {
    let relay_hints = options.server.relay_hints()?;
    let Some(wormhole) = open_for_sending(options, &events, cancel).await? else {
        return Ok(Outcome::Cancelled);
    };

    let result = transfer::send_file_or_folder(
        wormhole,
        relay_hints,
        path,
        name,
        transit::Abilities::ALL,
        transit_handler(events.clone()),
        progress_handler(events),
        cancel.future(),
    )
    .await;

    // magic-wormhole tells the peer and returns Ok when cancelled.
    if cancel.is_cancelled() {
        return Ok(Outcome::Cancelled);
    }
    result.map_err(|e| Error::Transfer(e.to_string()))?;
    Ok(Outcome::Sent {
        name: name.to_string(),
    })
}

/// Sends a text message, which the receiver can put into its clipboard.
/// `wormhole receive` prints it.
pub async fn send_text(
    text: &str,
    options: &SendOptions,
    events: EventSink,
    cancel: &CancelToken,
) -> Result<Outcome, Error> {
    if text.is_empty() {
        return Err(Error::NothingToSend);
    }
    let Some(wormhole) = open_for_sending(options, &events, cancel).await? else {
        return Ok(Outcome::Cancelled);
    };
    let result = transfer::send_text(wormhole, text, cancel.future()).await;
    if cancel.is_cancelled() {
        return Ok(Outcome::Cancelled);
    }
    result.map_err(|e| Error::Transfer(e.to_string()))?;
    Ok(Outcome::Sent {
        name: String::new(),
    })
}

/// Allocates a code, reports it and waits for the receiver. `None` if
/// cancelled.
async fn open_for_sending(
    options: &SendOptions,
    events: &EventSink,
    cancel: &CancelToken,
) -> Result<Option<Wormhole>, Error> {
    events(Event::Connecting);
    let Some(connection) = cancel
        .guard(MailboxConnection::create(
            options.server.app_config(),
            options.code_words,
        ))
        .await
    else {
        return Ok(None);
    };
    let connection = connection.map_err(|e| Error::Connection(e.to_string()))?;
    events(Event::Code(connection.code().to_string()));

    let Some(wormhole) = cancel.guard(Wormhole::connect(connection)).await else {
        return Ok(None);
    };
    wormhole
        .map(Some)
        .map_err(|e| Error::Connection(e.to_string()))
}

/// Receives whatever the code's sender offers: a file into `folder`, or a
/// text message. Never overwrites: a taken name gets a number. A folder
/// arrives as a zip file.
pub async fn receive(
    code: &str,
    folder: &Path,
    server: &ServerConfig,
    events: EventSink,
    cancel: &CancelToken,
) -> Result<Outcome, Error> {
    let code = Code::from_str(code.trim()).map_err(|e| Error::InvalidCode(e.to_string()))?;
    let relay_hints = server.relay_hints()?;

    events(Event::Connecting);
    let Some(connection) = cancel
        .guard(MailboxConnection::connect(server.app_config(), code, true))
        .await
    else {
        return Ok(Outcome::Cancelled);
    };
    let connection = connection.map_err(|e| Error::Connection(e.to_string()))?;
    let Some(wormhole) = cancel.guard(Wormhole::connect(connection)).await else {
        return Ok(Outcome::Cancelled);
    };
    let wormhole = wormhole.map_err(|e| Error::Connection(e.to_string()))?;

    let offer = transfer::request_file_or_text(
        wormhole,
        relay_hints,
        transit::Abilities::ALL,
        cancel.future(),
    )
    .await
    .map_err(|e| Error::Transfer(e.to_string()))?;
    let request = match offer {
        None => return Ok(Outcome::Cancelled),
        Some(transfer::FileOrText::Text(text)) => return Ok(Outcome::ReceivedText(text)),
        Some(transfer::FileOrText::File(request)) => request,
    };
    events(Event::Offer {
        name: request.file_name(),
        size: request.file_size(),
    });

    let name = sanitize_filename(&request.file_name());
    let Some(path) = free_path(folder, &name) else {
        let _ = request.reject().await;
        return Err(Error::NoFreeName(name));
    };
    let mut file = match async_fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .await
    {
        Ok(f) => f,
        Err(e) => {
            let _ = request.reject().await;
            return Err(Error::FileOpen(path, e));
        }
    };

    let result = request
        .accept(
            transit_handler(events.clone()),
            progress_handler(events),
            &mut file,
            cancel.future(),
        )
        .await;
    drop(file);

    if cancel.is_cancelled() || result.is_err() {
        let _ = async_fs::remove_file(&path).await;
    }
    if cancel.is_cancelled() {
        return Ok(Outcome::Cancelled);
    }
    result.map_err(|e| Error::Transfer(e.to_string()))?;
    Ok(Outcome::Received { path })
}

/// Lists the code words that can follow what the user typed, e.g. for
/// "7-gui" the completions "7-guitarist" and "7-guidance".
pub fn complete_code(partial: &str) -> Vec<String> {
    let words = partial.split('-').count().saturating_sub(1).max(2);
    magic_wormhole::Wordlist::default_wordlist(words).get_completions(partial)
}

fn transit_handler(events: EventSink) -> impl FnOnce(TransitInfo) {
    move |info: TransitInfo| {
        let connection = match info.conn_type {
            transit::ConnectionType::Direct => Connection::Direct(info.peer_addr.to_string()),
            transit::ConnectionType::Relay { name: Some(name) } => Connection::Relay(name),
            _ => Connection::Relay(info.peer_addr.to_string()),
        };
        events(Event::Connected(connection));
    }
}

fn progress_handler(events: EventSink) -> impl FnMut(u64, u64) + 'static {
    move |done, total| events(Event::Progress { done, total })
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".into())
}

fn stem(path: &Path) -> String {
    path.file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "files".into())
}
