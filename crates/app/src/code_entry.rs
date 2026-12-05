// SPDX-License-Identifier: GPL-3.0-only
//! Typing a wormhole code with the remote: an on-screen keyboard and word
//! suggestions, so a few letters per word are enough.

use flexwormhole_core::{CODE_WORDS, complete_code};

/// Keys of the on-screen keyboard, ten per row.
pub const KEYS: [&str; 38] = [
    "1", "2", "3", "4", "5", "6", "7", "8", "9", "0", //
    "q", "w", "e", "r", "t", "y", "u", "i", "o", "p", //
    "a", "s", "d", "f", "g", "h", "j", "k", "l", "-", //
    "z", "x", "c", "v", "b", "n", "m", "⌫",
];
pub const KEY_COLUMNS: usize = 10;
pub const BACKSPACE: &str = "⌫";

/// At most this many suggestions are shown.
pub const MAX_SUGGESTIONS: usize = 8;

/// Applies an on-screen key to the code. A letter right after the number
/// adds the dash itself.
pub fn press(code: &str, key: &str) -> String {
    let mut code = code.to_string();
    match key {
        BACKSPACE => {
            code.pop();
        }
        "-" => {
            if !code.is_empty() && !code.ends_with('-') {
                code.push('-');
            }
        }
        k if k.chars().all(|c| c.is_ascii_digit()) => {
            // Digits belong to the number at the start only.
            if !code.contains('-') {
                code.push_str(k);
            }
        }
        k => {
            if code.is_empty() {
                return code;
            }
            if !code.contains('-') {
                code.push('-');
            }
            code.push_str(k);
        }
    }
    code
}

/// Suggestions for the word being typed.
pub fn suggestions(code: &str) -> Vec<String> {
    let mut list = complete_code(code);
    list.truncate(MAX_SUGGESTIONS);
    list
}

/// The code after picking a suggestion: with a dash if a word is missing.
pub fn pick(suggestion: &str) -> String {
    let words = suggestion.split('-').count().saturating_sub(1);
    if words < CODE_WORDS {
        format!("{suggestion}-")
    } else {
        suggestion.to_string()
    }
}

/// Only the last word of a suggestion, for the buttons.
pub fn last_word(suggestion: &str) -> &str {
    suggestion.rsplit('-').next().unwrap_or(suggestion)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_a_code() {
        let mut code = String::new();
        for k in ["a", "7", "g", "u", "i"] {
            code = press(&code, k);
        }
        assert_eq!(code, "7-gui");
        assert_eq!(press(&code, "3"), "7-gui", "no digits in words");
        assert_eq!(press(&code, BACKSPACE), "7-gu");
        assert_eq!(press("7-", "-"), "7-");
        assert_eq!(press("", "-"), "");
    }

    #[test]
    fn suggestions_complete_words() {
        let s = suggestions("7-gui");
        assert!(s.contains(&"7-guitarist".to_string()));
        assert_eq!(pick("7-guitarist"), "7-guitarist-");
        assert_eq!(pick("7-guitarist-revenge"), "7-guitarist-revenge");
        assert_eq!(last_word("7-guitarist-revenge"), "revenge");
        assert!(suggestions("7-").is_empty());
    }
}
