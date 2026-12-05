// SPDX-License-Identifier: GPL-3.0-only
//! Typing a wormhole code with the remote: an on-screen keyboard and word
//! suggestions, so a few letters per word are enough.

use flexwormhole_core::{CODE_WORDS, complete_code};

use crate::nav::Dir;

pub const BACKSPACE: &str = "⌫";

/// Rows of the on-screen keyboard. Dash and backspace are used most, so
/// they sit in the top row, next to the code, and are wider.
const ROWS: [&[&str]; 4] = [
    &[
        "1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "-", BACKSPACE,
    ],
    &["q", "w", "e", "r", "t", "y", "u", "i", "o", "p"],
    &["a", "s", "d", "f", "g", "h", "j", "k", "l"],
    &["z", "x", "c", "v", "b", "n", "m"],
];

/// Layout for server addresses: the code layout plus the characters of a
/// URL.
const URL_ROWS: [&[&str]; 4] = [
    &[
        "1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "-", BACKSPACE,
    ],
    &["q", "w", "e", "r", "t", "y", "u", "i", "o", "p", "/"],
    &["a", "s", "d", "f", "g", "h", "j", "k", "l", ":"],
    &["z", "x", "c", "v", "b", "n", "m", ".", "_"],
];

/// Width of a keyboard row in key units; dash and backspace take 1.5.
pub const ROW_UNITS: f32 = 13.0;

/// A key and where it sits, in key units from the left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Key {
    pub label: &'static str,
    pub row: usize,
    pub x: f32,
    pub width: f32,
}

/// All keys of the code keyboard, row by row; their order is the focus
/// index.
pub fn keys() -> Vec<Key> {
    layout(&ROWS)
}

/// The keyboard for server addresses.
pub fn url_keys() -> Vec<Key> {
    layout(&URL_ROWS)
}

/// Applies an on-screen key to free text, such as an address.
pub fn press_plain(text: &str, key: &str) -> String {
    let mut text = text.to_string();
    if key == BACKSPACE {
        text.pop();
    } else {
        text.push_str(key);
    }
    text
}

fn layout(rows: &[&[&'static str]]) -> Vec<Key> {
    let mut keys = Vec::new();
    for (row, labels) in rows.iter().enumerate() {
        let width = |l: &str| if l == "-" || l == BACKSPACE { 1.5 } else { 1.0 };
        let total: f32 = labels.iter().map(|l| width(l)).sum();
        // Shorter rows are centred, like on a real keyboard.
        let mut x = (ROW_UNITS - total) / 2.0;
        for &label in labels.iter() {
            keys.push(Key {
                label,
                row,
                x,
                width: width(label),
            });
            x += width(label);
        }
    }
    keys
}

/// Moves the keyboard focus. Left and right wrap around within a row;
/// up and down go to the key nearest above or below. None when leaving the
/// keyboard at the top or bottom.
pub fn move_key(keys: &[Key], index: usize, dir: Dir) -> Option<usize> {
    let key = keys.get(index)?;
    let row: Vec<usize> = (0..keys.len())
        .filter(|&i| keys[i].row == key.row)
        .collect();
    let pos = row.iter().position(|&i| i == index)?;
    let target_row = match dir {
        Dir::Left => return Some(row[(pos + row.len() - 1) % row.len()]),
        Dir::Right => return Some(row[(pos + 1) % row.len()]),
        Dir::Up => key.row.checked_sub(1)?,
        Dir::Down => key.row + 1,
    };
    let centre = key.x + key.width / 2.0;
    (0..keys.len())
        .filter(|&i| keys[i].row == target_row)
        .min_by(|&a, &b| {
            let d = |i: usize| (keys[i].x + keys[i].width / 2.0 - centre).abs();
            d(a).total_cmp(&d(b))
        })
}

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
    fn url_keyboard() {
        let keys = url_keys();
        for label in [":", "/", ".", "_", "-"] {
            assert!(keys.iter().any(|k| k.label == label), "{label}");
        }
        assert!(
            keys.iter()
                .all(|k| k.x >= 0.0 && k.x + k.width <= ROW_UNITS)
        );
        let mut t = String::new();
        for k in ["w", "s", ":", "/", "/", "x", BACKSPACE] {
            t = press_plain(&t, k);
        }
        assert_eq!(t, "ws://");
    }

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
    fn keyboard_wraps_and_moves_between_rows() {
        let keys = keys();
        let at = |l: &str| keys.iter().position(|k| k.label == l).unwrap();
        assert_eq!(move_key(&keys, at("1"), Dir::Left), Some(at(BACKSPACE)));
        assert_eq!(move_key(&keys, at(BACKSPACE), Dir::Right), Some(at("1")));
        assert_eq!(move_key(&keys, at("p"), Dir::Right), Some(at("q")));
        assert_eq!(move_key(&keys, at("1"), Dir::Up), None);
        assert_eq!(move_key(&keys, at("m"), Dir::Down), None);
        assert_eq!(move_key(&keys, at("q"), Dir::Up), Some(at("2")));
        assert_eq!(move_key(&keys, at("p"), Dir::Up), Some(at("-")));
        assert_eq!(move_key(&keys, at("a"), Dir::Down), Some(at("z")));
        assert!(
            keys.iter()
                .all(|k| k.x >= 0.0 && k.x + k.width <= ROW_UNITS)
        );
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
