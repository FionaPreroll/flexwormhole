// SPDX-License-Identifier: GPL-3.0-only
//! Translations. The texts in the code are English; other languages come
//! from gettext files in `lang/<code>/LC_MESSAGES/flexwormhole-app.po`.
//! Slint bundles the same files for the `@tr()` texts of the UI, so one file
//! per language serves both sides.
//!
//! In Rust, write `tr!("Text")` for a fixed text and `tr!("{} files", n)` for
//! one with values: `{}` takes the values in order, `{0}`, `{1}` … by
//! position, which lets a translation change the order.

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU8, Ordering};

/// The languages of the app. English is the language of the code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En,
    De,
}

impl Lang {
    /// The language for a locale such as `de_DE.UTF-8` or `de-AT`; English
    /// for anything without a translation.
    pub fn from_locale(locale: &str) -> Lang {
        let base = locale
            .split(['-', '_', '.', '@'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        match base.as_str() {
            "de" => Lang::De,
            _ => Lang::En,
        }
    }

    /// The code of the language: its folder under `lang/`, and the value in
    /// the settings.
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::De => "de",
        }
    }

    /// The name of the language in that language.
    pub fn name(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::De => "Deutsch",
        }
    }
}

static LANG: AtomicU8 = AtomicU8::new(0);

static DE: LazyLock<HashMap<String, String>> =
    LazyLock::new(|| parse_po(include_str!("../lang/de/LC_MESSAGES/flexwormhole-app.po")));

/// Sets the language of the Rust texts and of the Slint UI. The UI part needs
/// a window: call it after the first component exists.
pub fn set_language(lang: Lang) {
    LANG.store(lang as u8, Ordering::Relaxed);
    if let Err(e) = slint::select_bundled_translation(lang.code()) {
        log::warn!("Cannot switch the UI to {}: {e}", lang.code());
    }
}

/// Sets only the language of the Rust texts (tests, before the UI exists).
pub fn set_text_language(lang: Lang) {
    LANG.store(lang as u8, Ordering::Relaxed);
}

pub fn language() -> Lang {
    match LANG.load(Ordering::Relaxed) {
        1 => Lang::De,
        _ => Lang::En,
    }
}

/// The translation of `text`, or `text` itself where there is none.
pub fn tr(text: &str) -> &str {
    match language() {
        Lang::En => text,
        Lang::De => DE.get(text).map(String::as_str).unwrap_or(text),
    }
}

/// Translates `text` and fills in its `{}` and `{0}` … placeholders.
pub fn trf(text: &str, args: &[&dyn Display]) -> String {
    fill(tr(text), args)
}

fn fill(text: &str, args: &[&dyn Display]) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut next = 0;
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('}') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let inner = &after[..end];
        let index = if inner.is_empty() {
            next += 1;
            Some(next - 1)
        } else {
            inner.parse::<usize>().ok()
        };
        match index.and_then(|i| args.get(i)) {
            Some(arg) => out.push_str(&arg.to_string()),
            None => out.push_str(&rest[start..start + end + 2]),
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

/// `tr!("Text")` translates a text; `tr!("Sent {}", name)` also fills in
/// values and gives a `String`.
#[macro_export]
macro_rules! tr {
    ($text:literal) => {
        $crate::i18n::tr($text)
    };
    ($text:literal, $($arg:expr),+ $(,)?) => {
        $crate::i18n::trf($text, &[$(&$arg as &dyn ::std::fmt::Display),+])
    };
}

/// Marks a text for translation where it cannot be translated yet, such as
/// a `&'static str` error that the caller passes through `i18n::tr`.
#[macro_export]
macro_rules! tr_noop {
    ($text:literal) => {
        $text
    };
}

/// Reads the `msgid`/`msgstr` pairs of a gettext file. Enough for the files
/// of this project: no plurals, contexts are ignored, empty and fuzzy
/// translations are left out.
pub fn parse_po(source: &str) -> HashMap<String, String> {
    #[derive(PartialEq)]
    enum Part {
        None,
        Id,
        Str,
    }
    let mut map = HashMap::new();
    let (mut id, mut text) = (String::new(), String::new());
    let mut part = Part::None;
    let mut fuzzy = false;
    let mut finish = |id: &mut String, text: &mut String, fuzzy: &mut bool| {
        if !id.is_empty() && !text.is_empty() && !*fuzzy {
            map.insert(std::mem::take(id), std::mem::take(text));
        }
        id.clear();
        text.clear();
        *fuzzy = false;
    };
    for line in source.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(flags) = line.strip_prefix("#,") {
            if part == Part::Str {
                finish(&mut id, &mut text, &mut fuzzy);
                part = Part::None;
            }
            fuzzy = flags.contains("fuzzy");
        } else if line.starts_with('#') {
            continue;
        } else if line.starts_with("msgctxt ") {
            if part == Part::Str {
                finish(&mut id, &mut text, &mut fuzzy);
            }
            part = Part::None;
        } else if let Some(rest) = line.strip_prefix("msgid ") {
            if part == Part::Str {
                finish(&mut id, &mut text, &mut fuzzy);
            }
            id = unquote(rest);
            part = Part::Id;
        } else if let Some(rest) = line.strip_prefix("msgstr ") {
            text = unquote(rest);
            part = Part::Str;
        } else if line.starts_with('"') {
            match part {
                Part::Id => id.push_str(&unquote(line)),
                Part::Str => text.push_str(&unquote(line)),
                Part::None => {}
            }
        }
    }
    finish(&mut id, &mut text, &mut fuzzy);
    map
}

fn unquote(s: &str) -> String {
    let s = s.trim();
    let s = s.strip_prefix('"').unwrap_or(s);
    let s = s.strip_suffix('"').unwrap_or(s);
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

/// A longer text that is kept as a file per language in `text/`.
#[derive(Clone, Copy, Debug)]
pub enum LongText {
    Privacy,
    AdbHelp,
    #[cfg(feature = "self-update")]
    UpdateConsent,
}

pub fn long_text(text: LongText) -> &'static str {
    match (text, language()) {
        (LongText::Privacy, Lang::En) => include_str!("../text/en/privacy.txt"),
        (LongText::Privacy, Lang::De) => include_str!("../text/de/privacy.txt"),
        (LongText::AdbHelp, Lang::En) => include_str!("../text/en/adb-help.txt"),
        (LongText::AdbHelp, Lang::De) => include_str!("../text/de/adb-help.txt"),
        #[cfg(feature = "self-update")]
        (LongText::UpdateConsent, Lang::En) => include_str!("../text/en/update-consent.txt"),
        #[cfg(feature = "self-update")]
        (LongText::UpdateConsent, Lang::De) => include_str!("../text/de/update-consent.txt"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locales() {
        assert_eq!(Lang::from_locale("de_DE.UTF-8"), Lang::De);
        assert_eq!(Lang::from_locale("de-AT"), Lang::De);
        assert_eq!(Lang::from_locale("DE"), Lang::De);
        assert_eq!(Lang::from_locale("en_US"), Lang::En);
        assert_eq!(Lang::from_locale("fr"), Lang::En);
        assert_eq!(Lang::from_locale(""), Lang::En);
    }

    #[test]
    fn po_files() {
        let po = r#"
# comment
msgid ""
msgstr ""
"Content-Type: text/plain; charset=UTF-8\n"

msgid "Send"
msgstr "Senden"

#, fuzzy
msgid "Old"
msgstr "Alt"

msgctxt "Ctx"
msgid "Two\n"
"lines \"quoted\""
msgstr "Zwei\n"
"Zeilen „zitiert“"

msgid "Missing"
msgstr ""
"#;
        let map = parse_po(po);
        assert_eq!(map["Send"], "Senden");
        assert_eq!(map["Two\nlines \"quoted\""], "Zwei\nZeilen „zitiert“");
        assert!(!map.contains_key("Old"));
        assert!(!map.contains_key("Missing"));
        assert!(!map.contains_key(""));
    }

    #[test]
    fn placeholders() {
        assert_eq!(fill("Send {} files", &[&3]), "Send 3 files");
        assert_eq!(fill("{1} von {0}", &[&"a", &"b"]), "b von a");
        assert_eq!(fill("{} of {}", &[&1]), "1 of {}");
        assert_eq!(fill("brace { only", &[]), "brace { only");
    }

    #[test]
    fn german_file_parses() {
        assert!(DE.len() > 50);
        for (id, text) in DE.iter() {
            let holes = |s: &str| s.matches('{').count();
            assert_eq!(holes(id), holes(text), "placeholders differ: {id:?}");
        }
    }
}
