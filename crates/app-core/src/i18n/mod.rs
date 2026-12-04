#[cfg(feature = "i18n")]
mod catalog;
#[cfg(all(test, feature = "i18n"))]
mod tests;

use std::cell::Cell;
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

#[macro_export]
macro_rules! tr_noop {
    ($s:literal) => {
        $s
    };
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    En,
    De,
}

impl Lang {
    pub fn from_id(id: &str) -> Option<Lang> {
        match id {
            "en" => Some(Lang::En),
            "de" => Some(Lang::De),
            _ => None,
        }
    }

    pub fn from_locale(locale: &str) -> Lang {
        let b = locale.as_bytes();
        if b.len() >= 2
            && b[..2].eq_ignore_ascii_case(b"de")
            && b.get(2)
                .is_none_or(|c| matches!(c, b'-' | b'_' | b'.' | b'@'))
        {
            Lang::De
        } else {
            Lang::En
        }
    }
}

static LANG: AtomicU8 = AtomicU8::new(0);

thread_local! {
    static PINNED: Cell<Option<Lang>> = const { Cell::new(None) };
}

pub fn current() -> Lang {
    PINNED.with(Cell::get).unwrap_or(match LANG.load(Relaxed) {
        0 => Lang::En,
        _ => Lang::De,
    })
}

#[doc(hidden)]
pub fn isolate_thread() {
    PINNED.with(|p| p.set(Some(current())));
}

fn store(lang: Lang) {
    PINNED.with(|p| match p.get() {
        Some(_) => p.set(Some(lang)),
        None => LANG.store(lang as u8, Relaxed),
    });
}

pub fn set_language(setting: &str) -> Result<(), String> {
    let (lang, res) = resolve(setting);
    store(lang);
    res
}

#[cfg(feature = "i18n")]
fn resolve(setting: &str) -> (Lang, Result<(), String>) {
    let lang = match setting {
        "" => catalog::system_language(),
        id => match Lang::from_id(id) {
            Some(l) => l,
            None => {
                return (
                    catalog::system_language(),
                    Err(format!(
                        "Unknown language \"{id}\" in the settings; using Automatic"
                    )),
                );
            }
        },
    };
    match lang {
        Lang::En => (lang, Ok(())),
        _ => match catalog::load() {
            Ok(_) => (lang, Ok(())),
            Err(e) => (Lang::En, Err(e)),
        },
    }
}

#[cfg(not(feature = "i18n"))]
fn resolve(_: &str) -> (Lang, Result<(), String>) {
    (Lang::En, Ok(()))
}

pub fn use_system_locale() {
    #[cfg(feature = "i18n")]
    catalog::use_system_locale();
}

pub fn tr(s: &'static str) -> &'static str {
    #[cfg(feature = "i18n")]
    if let Some(v) = catalog::active().and_then(|t| t.get(s)) {
        return v;
    }
    s
}

pub fn trn(one: &'static str, other: &'static str, n: usize) -> String {
    #[cfg(feature = "i18n")]
    if let Some(s) = catalog::active().and_then(|t| t.plural(other, n)) {
        return s;
    }
    fill(if n == 1 { one } else { other }, &[("n", &n.to_string())])
}

pub fn fill(template: &str, args: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let mut rest = template;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let arg = tail.find('}').and_then(|j| {
            args.iter()
                .find(|(k, _)| *k == &tail[1..j])
                .map(|(_, v)| (j, v))
        });
        match arg {
            Some((j, v)) => {
                out.push_str(v);
                rest = &tail[j + 1..];
            }
            None => {
                out.push('{');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod base_tests {
    use super::*;

    #[test]
    fn english_is_identity_and_fill_replaces_only_known_names() {
        isolate_thread();
        set_language("en").expect("en");
        let key = "Search settings";
        assert!(
            std::ptr::eq(tr(key), key),
            "the same &'static str, no lookup copy"
        );
        assert_eq!(trn("{n} note", "{n} notes", 1), "1 note");
        assert_eq!(trn("{n} note", "{n} notes", 0), "0 notes");
        assert_eq!(
            fill("{a} and {b} {c", &[("a", "x"), ("b", "{a}")]),
            "x and {a} {c"
        );
        assert_eq!(fill("{} {unknown}", &[("a", "x")]), "{} {unknown}");
    }

    #[test]
    fn locale_detection_maps_german_variants_only() {
        for l in ["de", "de-DE", "de_AT.UTF-8", "DE-ch", "de@euro"] {
            assert_eq!(Lang::from_locale(l), Lang::De, "{l}");
        }
        for l in ["en-US", "dee", "fr-FR", "", "d", "C", "POSIX"] {
            assert_eq!(Lang::from_locale(l), Lang::En, "{l}");
        }
    }

    #[test]
    fn isolated_thread_does_not_change_the_global_language() {
        isolate_thread();
        let _ = set_language("de");
        let other = std::thread::spawn(current).join().expect("thread");
        assert_eq!(other, Lang::En);
    }
}
