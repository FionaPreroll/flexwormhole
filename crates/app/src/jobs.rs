// SPDX-License-Identifier: GPL-3.0-only
//! Runs transfers on a background thread and reports back to the UI.

use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use flexwormhole_core::{
    CancelToken, Event, Outcome, SendOptions, ServerConfig, receive, send, send_text,
};

#[derive(Clone, Debug)]
pub enum Job {
    SendFiles(Vec<PathBuf>),
    SendText(String),
    Receive { code: String, server: ServerConfig },
}

#[derive(Clone, Debug)]
pub enum Update {
    Event(Event),
    Finished(Result<Outcome, String>),
}

/// How often progress is reported at most.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(150);

/// Starts `job` and returns the token to cancel it. `report` is called on
/// the transfer thread; it has to pass the update on to the UI thread.
pub fn start(
    job: Job,
    server: ServerConfig,
    download_dir: PathBuf,
    temp_dir: PathBuf,
    report: impl Fn(Update) + Send + Clone + 'static,
) -> CancelToken {
    let cancel = CancelToken::new();
    let token = cancel.clone();
    std::thread::Builder::new()
        .name("transfer".into())
        .spawn(move || {
            let last = std::cell::Cell::new(None::<Instant>);
            let r = report.clone();
            let events = Rc::new(move |event: Event| {
                if let Event::Progress { done, total } | Event::Zipping { done, total } = event
                    && done < total
                {
                    let now = Instant::now();
                    if last
                        .get()
                        .is_some_and(|t| now.duration_since(t) < PROGRESS_INTERVAL)
                    {
                        return;
                    }
                    last.set(Some(now));
                }
                r(Update::Event(event));
            });
            let _ = std::fs::create_dir_all(&temp_dir);
            let options = SendOptions {
                server: server.clone(),
                code_words: flexwormhole_core::CODE_WORDS,
                temp_dir,
            };
            let result = futures::executor::block_on(async {
                match job {
                    Job::SendFiles(paths) => send(&paths, &options, events, &cancel).await,
                    Job::SendText(text) => send_text(&text, &options, events, &cancel).await,
                    Job::Receive { code, server } => {
                        let _ = std::fs::create_dir_all(&download_dir);
                        receive(&code, &download_dir, &server, events, &cancel).await
                    }
                }
            });
            report(Update::Finished(result.map_err(|e| e.to_string())));
        })
        .expect("cannot start the transfer thread");
    token
}
