// SPDX-License-Identifier: GPL-3.0-only
//! Minimal command line for trying the transfer core, e.g. against the
//! Python `wormhole` CLI:
//!
//!     fwh send <path>...        fwh send-text <text>
//!     fwh receive <code> <dir>  fwh complete <partial code>
//!
//! FWH_RENDEZVOUS and FWH_TRANSIT override the public servers.

use std::path::PathBuf;
use std::process::ExitCode;
use std::rc::Rc;

use flexwormhole_core::{
    CancelToken, Event, Outcome, SendOptions, ServerConfig, complete_code, receive, send, send_text,
};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut server = ServerConfig::default();
    if let Ok(url) = std::env::var("FWH_RENDEZVOUS") {
        server.rendezvous_url = url;
    }
    if let Ok(url) = std::env::var("FWH_TRANSIT") {
        server.transit_url = url;
    }
    let options = SendOptions {
        server: server.clone(),
        code_words: 2,
        temp_dir: std::env::temp_dir(),
    };
    let events = Rc::new(|event: Event| match event {
        Event::Code(code) => println!("code {code}"),
        Event::Progress { .. } | Event::Zipping { .. } => {}
        other => eprintln!("{other:?}"),
    });
    let cancel = CancelToken::new();

    let result = futures::executor::block_on(async {
        match args.first().map(String::as_str) {
            Some("send") => {
                let paths: Vec<PathBuf> = args[1..].iter().map(PathBuf::from).collect();
                send(&paths, &options, events, &cancel).await
            }
            Some("send-text") if args.len() == 2 => {
                send_text(&args[1], &options, events, &cancel).await
            }
            Some("receive") if args.len() == 3 => {
                receive(&args[1], &PathBuf::from(&args[2]), &server, events, &cancel).await
            }
            Some("complete") if args.len() == 2 => {
                for word in complete_code(&args[1]) {
                    println!("{word}");
                }
                Ok(Outcome::Cancelled)
            }
            _ => {
                eprintln!(
                    "usage: fwh send PATH... | send-text TEXT | receive CODE DIR | complete CODE"
                );
                std::process::exit(2);
            }
        }
    });
    match result {
        Ok(Outcome::ReceivedText(text)) => {
            println!("text {text}");
            ExitCode::SUCCESS
        }
        Ok(outcome) => {
            println!("{outcome:?}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
