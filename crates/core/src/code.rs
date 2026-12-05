// SPDX-License-Identifier: GPL-3.0-only
//! Wormhole codes as people type, paste and scan them.

use std::str::FromStr;

use magic_wormhole::Code;
use magic_wormhole::rendezvous::DEFAULT_RENDEZVOUS_SERVER;
use magic_wormhole::uri::WormholeTransferUri;

use crate::ServerConfig;

/// A code taken from user input, a pasted text or a QR code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeInput {
    pub code: String,
    /// Rendezvous server named by a `wormhole-transfer:` link, if not the
    /// default one.
    pub rendezvous_url: Option<String>,
}

/// Reads a code from typed or pasted text, or from a `wormhole-transfer:`
/// link as other magic-wormhole apps put into QR codes.
pub fn parse_code(text: &str) -> Option<CodeInput> {
    let text = text.trim();
    if text.starts_with("wormhole-transfer:") {
        let uri = WormholeTransferUri::from_str(text).ok()?;
        return Some(CodeInput {
            code: uri.code.to_string(),
            rendezvous_url: uri.rendezvous_server.map(|u| u.to_string()),
        });
    }
    // Pasted codes may carry spaces or capitals, e.g. from a chat message.
    let cleaned: String = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-")
        .to_lowercase();
    let (nameplate, words) = cleaned.split_once('-')?;
    if nameplate.is_empty()
        || !nameplate.chars().all(|c| c.is_ascii_digit())
        || words.is_empty()
        || words.split('-').any(str::is_empty)
    {
        return None;
    }
    Code::from_str(&cleaned).ok()?;
    Some(CodeInput {
        code: cleaned,
        rendezvous_url: None,
    })
}

/// The `wormhole-transfer:` link for a code, for QR codes.
pub fn transfer_uri(code: &str, server: &ServerConfig) -> String {
    let Ok(code) = Code::from_str(code) else {
        return format!("wormhole-transfer:{code}");
    };
    let mut uri = WormholeTransferUri::new(code);
    if server.rendezvous_url != DEFAULT_RENDEZVOUS_SERVER {
        uri.rendezvous_server = url::Url::parse(&server.rendezvous_url).ok();
    }
    url::Url::from(&uri).to_string()
}

/// Lists the code words that can follow what the user typed, e.g. for
/// "7-gui" the completions "7-guitarist" and so on. Empty until the last
/// word has a letter, since a bare "7-" would list hundreds of words.
pub fn complete_code(partial: &str) -> Vec<String> {
    let partial = partial.trim().to_lowercase();
    let Some((nameplate, words)) = partial.split_once('-') else {
        return Vec::new();
    };
    if nameplate.is_empty() || !nameplate.chars().all(|c| c.is_ascii_digit()) {
        return Vec::new();
    }
    if words.rsplit('-').next().is_none_or(str::is_empty) {
        return Vec::new();
    }
    let count = words.split('-').count().max(2);
    let mut list = magic_wormhole::Wordlist::default_wordlist(count).get_completions(&partial);
    list.sort();
    list
}

/// How many words a complete code has after the number. Codes made by
/// Flexwormhole and the usual clients have two.
pub const CODE_WORDS: usize = 2;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_plain_and_pasted_codes() {
        let want = Some(CodeInput {
            code: "7-guitarist-revenge".into(),
            rendezvous_url: None,
        });
        assert_eq!(parse_code("7-guitarist-revenge"), want);
        assert_eq!(parse_code("  7 Guitarist Revenge\n"), want);
        assert_eq!(parse_code("wormhole-transfer:7-guitarist-revenge"), want);
        assert_eq!(parse_code("guitarist-revenge"), None);
        assert_eq!(parse_code("7-"), None);
        assert_eq!(parse_code("7--x"), None);
        assert_eq!(parse_code(""), None);
    }

    #[test]
    fn uri_round_trip_keeps_custom_server() {
        let mut server = ServerConfig::default();
        assert_eq!(
            transfer_uri("4-hurricane-equipment", &server),
            "wormhole-transfer:4-hurricane-equipment"
        );
        server.rendezvous_url = "ws://localhost:4000/v1".into();
        let uri = transfer_uri("4-hurricane-equipment", &server);
        let parsed = parse_code(&uri).unwrap();
        assert_eq!(parsed.code, "4-hurricane-equipment");
        assert_eq!(
            parsed.rendezvous_url.as_deref(),
            Some("ws://localhost:4000/v1")
        );
    }

    #[test]
    fn completes_last_word_only() {
        assert!(complete_code("7-").is_empty());
        assert!(complete_code("").is_empty());
        assert!(complete_code("x-gu").is_empty());
        let first = complete_code("7-gui");
        assert!(first.contains(&"7-guitarist".to_string()), "{first:?}");
        let second = complete_code("7-guitarist-reve");
        assert!(
            second.contains(&"7-guitarist-revenge".to_string()),
            "{second:?}"
        );
        assert!(second.iter().all(|c| c.starts_with("7-guitarist-reve")));
    }
}
