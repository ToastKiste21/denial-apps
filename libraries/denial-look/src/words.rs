//! The apps' words in the user's language. Apps are written in English;
//! each registers its translations, from the English, and passes what it
//! shows through `tr`. Denial's `localization.locale` picks the language,
//! as it does the shell's: English, Simplified Chinese, German, or the
//! system's, from `LC_ALL`, `LC_MESSAGES` or `LANG`. Words with no
//! translation stay English.
//!
//! Words that take a value name it in braces, `"{count} fingers"`, the
//! same in every language; the app replaces it after `tr`, or with `fill`.
//!
//! English apps often write only the many of a thing, `"{count} minutes"`,
//! and Chinese has one form for both. German has another word for one, "1
//! Minute" but "2 Minuten": its translations come with a second table, of
//! the sentences in the form they take when a value is 1, and `fill` takes
//! that form.

use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    English,
    Chinese,
    German,
}

/// A table of words: each English with its translation.
pub type Words = &'static [(&'static str, &'static str)];

static LANGUAGE: AtomicU8 = AtomicU8::new(0);
static CHINESE: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
static GERMAN: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
/// German sentences in the form they take when a value is 1.
static GERMAN_ONE: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();

/// The app's words in Simplified Chinese, by their English; once, at start.
pub fn register_chinese(words: Words) {
    let _ = CHINESE.set(words.iter().copied().collect());
}

/// The app's words in German, by their English; once, at start. `one` has
/// the sentences whose German differs when a value is 1: `"{count}
/// minutes"` is `"{count} Minuten"` in `words` and `"{count} Minute"` in
/// `one`.
pub fn register_german(words: Words, one: Words) {
    let _ = GERMAN.set(words.iter().copied().collect());
    let _ = GERMAN_ONE.set(one.iter().copied().collect());
}

/// The language the app shows, as Denial's settings last said.
pub fn language() -> Language {
    match LANGUAGE.load(Ordering::Relaxed) {
        1 => Language::Chinese,
        2 => Language::German,
        _ => Language::English,
    }
}

/// Takes the language from Denial's settings, for a program that shows
/// words without a look; `Look::load` does this too.
pub fn load() {
    follow(&crate::settings());
}

pub(crate) fn follow(settings: &Value) {
    let language = match settings["localization"]["locale"].as_str() {
        Some("english") => Language::English,
        Some("simplifiedChinese") => Language::Chinese,
        Some("german") => Language::German,
        _ => system(),
    };
    LANGUAGE.store(language as u8, Ordering::Relaxed);
}

/// The system's language, as the C library would pick it.
fn system() -> Language {
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .filter_map(std::env::var_os)
        .find(|value| !value.is_empty())
        .unwrap_or_default();
    of_locale(&locale.to_string_lossy())
}

/// The language of a locale as the C library names it, "de_AT.UTF-8".
fn of_locale(locale: &str) -> Language {
    if locale.starts_with("zh") {
        Language::Chinese
    } else if locale.split(['_', '.', '@']).next() == Some("de") {
        Language::German
    } else {
        Language::English
    }
}

/// `english` in the app's language.
pub fn tr(english: &'static str) -> &'static str {
    translate(english).unwrap_or(english)
}

/// `english` in the app's language, its named values filled in:
/// `fill("{count} fingers", &[("count", &count.to_string())])`. In German,
/// a sentence with a value of 1 takes its form for one, when it has one.
pub fn fill(english: &'static str, values: &[(&str, &str)]) -> String {
    let one = (language() == Language::German && values.iter().any(|(_, value)| *value == "1"))
        .then(|| GERMAN_ONE.get()?.get(english).copied())
        .flatten();
    values.iter().fold(
        one.unwrap_or_else(|| tr(english)).to_owned(),
        |text, (name, value)| text.replace(&format!("{{{name}}}"), value),
    )
}

/// `text` in the app's language, when it is a word the app translates:
/// for text that may also be a name, as a network's, which stays as it is.
pub fn translate(text: &str) -> Option<&'static str> {
    match language() {
        Language::English => None,
        Language::Chinese => CHINESE.get()?.get(text).copied(),
        Language::German => GERMAN.get()?.get(text).copied(),
    }
}

/// What is wrong with a table of words, for the app's tests: an English
/// given twice, or a translation that names other values than its English.
pub fn faults(words: &[(&str, &str)]) -> Vec<String> {
    let names = |text: &str| {
        let mut names: Vec<String> = text
            .split('{')
            .skip(1)
            .filter_map(|rest| rest.split_once('}').map(|(name, _)| name.to_owned()))
            .collect();
        names.sort();
        names
    };
    let mut seen = std::collections::HashSet::new();
    let mut faults = Vec::new();
    for (english, translated) in words {
        if !seen.insert(*english) {
            faults.push(format!("{english:?} twice"));
        }
        if names(english) != names(translated) {
            faults.push(format!("{english:?} and {translated:?} name other values"));
        }
    }
    faults
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_faults() {
        assert!(faults(&[("{count} fingers", "{count} 个指纹")]).is_empty());
        assert_eq!(faults(&[("A", "甲"), ("A", "乙")]).len(), 1);
        assert_eq!(faults(&[("{count} fingers", "{n} 个指纹")]).len(), 1);
    }

    #[test]
    fn reads_locales() {
        for german in ["de", "de_DE.UTF-8", "de_AT", "de_CH.UTF-8", "de@euro"] {
            assert_eq!(of_locale(german), Language::German, "{german}");
        }
        for chinese in ["zh_CN.UTF-8", "zh_TW", "zh"] {
            assert_eq!(of_locale(chinese), Language::Chinese, "{chinese}");
        }
        for english in ["", "C", "C.UTF-8", "POSIX", "en_US.UTF-8", "den", "fr_FR"] {
            assert_eq!(of_locale(english), Language::English, "{english}");
        }
    }

    /// One test for all that reads or sets the language: it is the
    /// process's.
    #[test]
    fn speaks_each_language() {
        register_chinese(&[("Screen", "屏幕")]);
        register_german(
            &[
                ("Screen", "Bildschirm"),
                ("{count} minutes", "{count} Minuten"),
            ],
            &[("{count} minutes", "{count} Minute")],
        );
        let locale = |word: &str| serde_json::json!({"localization": {"locale": word}});
        follow(&locale("english"));
        assert_eq!((tr("Screen"), translate("Screen")), ("Screen", None));
        assert_eq!(fill("{count} minutes", &[("count", "1")]), "1 minutes");
        follow(&locale("simplifiedChinese"));
        assert_eq!((tr("Screen"), tr("Lost")), ("屏幕", "Lost"));
        follow(&locale("german"));
        assert_eq!(language(), Language::German);
        assert_eq!((tr("Screen"), tr("Lost")), ("Bildschirm", "Lost"));
        assert_eq!(translate("Lost"), None);
        assert_eq!(fill("{count} minutes", &[("count", "1")]), "1 Minute");
        assert_eq!(fill("{count} minutes", &[("count", "12")]), "12 Minuten");
        assert_eq!(fill("{count} minutes", &[("count", "10")]), "10 Minuten");
        follow(&locale("english"));
    }
}
