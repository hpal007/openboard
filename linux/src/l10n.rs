//! The window's text in the system's language or the one chosen in Settings: English, or a language
//! with a table in `l10n/`.
//! Commands, stored names, and the core's messages stay English.

use std::fmt::Display;
use std::sync::atomic::{AtomicUsize, Ordering};

use gtk4::glib;

mod ar;
mod de;
mod es;
mod fr;
mod ja;
mod ko;
mod pt_br;
mod uk;
mod vi;
mod zh_hans;

/// In the order of `TABLES`, after English.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Lang {
    English,
    Arabic,
    Chinese,
    French,
    German,
    Japanese,
    Korean,
    Portuguese,
    Spanish,
    Ukrainian,
    Vietnamese,
}

type Table = &'static [(&'static str, &'static str)];

const TABLES: [Table; 10] =
    [ar::AR, zh_hans::ZH_HANS, fr::FR, de::DE, ja::JA, ko::KO, pt_br::PT_BR, es::ES, uk::UK, vi::VI];

/// Where a text is in each of `TABLES`.
pub type Places = [usize; TABLES.len()];

/// Every language as Settings lists it: the code its settings file keeps, and its name in its own words.
pub const LANGUAGES: [(Lang, &str, &str); TABLES.len() + 1] = [
    (Lang::English, "en", "English"),
    (Lang::German, "de", "Deutsch"),
    (Lang::Spanish, "es", "Español"),
    (Lang::French, "fr", "Français"),
    (Lang::Portuguese, "pt_BR", "Português (Brasil)"),
    (Lang::Vietnamese, "vi", "Tiếng Việt"),
    (Lang::Ukrainian, "uk", "Українська"),
    (Lang::Arabic, "ar", "العربية"),
    (Lang::Korean, "ko", "한국어"),
    (Lang::Japanese, "ja", "日本語"),
    (Lang::Chinese, "zh_CN", "简体中文"),
];

/// The place in `LANGUAGES` of the one shown; English until `choose`.
static SHOWN: AtomicUsize = AtomicUsize::new(0);

/// Shows the language with this code from now on, or the system's for any other text. Widgets made
/// before keep their text.
pub fn choose(code: &str) {
    let place = LANGUAGES.iter().position(|(_, known, _)| *known == code).unwrap_or_else(|| {
        let system = detect(glib::language_names().iter().map(|name| name.as_str()));
        LANGUAGES.iter().position(|(lang, ..)| *lang == system).unwrap_or(0)
    });
    SHOWN.store(place, Ordering::Relaxed);
}

pub fn lang() -> Lang {
    #[cfg(test)]
    if let Some(lang) = tests::LANG.get() {
        return lang;
    }
    LANGUAGES[SHOWN.load(Ordering::Relaxed)].0
}

/// Whether the shown language is written from the right, which mirrors the window.
pub fn is_right_to_left() -> bool {
    lang() == Lang::Arabic
}

/// Lays every window out in the shown language's direction, whatever the system's is. After GTK starts.
pub fn mirror() {
    let direction = if is_right_to_left() { gtk4::TextDirection::Rtl } else { gtk4::TextDirection::Ltr };
    gtk4::Widget::set_default_direction(direction);
}

/// The commands that move the thing at `at` in a row, and where to: its start is on the right when
/// the window is mirrored.
pub fn left_and_right(at: usize) -> [(&'static str, usize); 2] {
    let (left, right) = if is_right_to_left() { (at + 1, at.wrapping_sub(1)) } else { (at.wrapping_sub(1), at + 1) };
    [(tr!("Move left"), left), (tr!("Move right"), right)]
}

/// The first language we have in the user's order of locale names, like `pt_BR.UTF-8`.
fn detect<'a>(names: impl IntoIterator<Item = &'a str>) -> Lang {
    names
        .into_iter()
        .find_map(|name| match name.split(['_', '.', '@']).next() {
            Some("pt") => Some(Lang::Portuguese),
            Some("uk") => Some(Lang::Ukrainian),
            Some("vi") => Some(Lang::Vietnamese),
            Some("ar") => Some(Lang::Arabic),
            Some("es") => Some(Lang::Spanish),
            // Traditional Chinese readers get English rather than the simplified script, as on Windows.
            Some("zh") if ["zh_TW", "zh_HK", "zh_MO"].iter().any(|region| name.starts_with(region)) => {
                Some(Lang::English)
            }
            Some("zh") => Some(Lang::Chinese),
            Some("de") => Some(Lang::German),
            Some("fr") => Some(Lang::French),
            Some("ja") => Some(Lang::Japanese),
            Some("ko") => Some(Lang::Korean),
            Some("en" | "C") => Some(Lang::English),
            _ => None,
        })
        .unwrap_or(Lang::English)
}

/// The text in the current language: `tr!("Cancel")`, or `tr!("Move to {0}", name)` with values.
/// `tr!("Reset" as "status")` reads the entry `Reset|status`, for English that needs two translations.
/// Text missing from any language's table doesn't compile, nor does a wrong number of values.
macro_rules! tr {
    ($text:literal) => {
        $crate::l10n::pick($text, const { $crate::l10n::places($text, 0) })
    };
    ($text:literal as $context:literal) => {
        $crate::l10n::pick($text, const { $crate::l10n::places(concat!($text, "|", $context), 0) })
    };
    ($text:literal, $($value:expr),+) => {
        $crate::l10n::fill(
            $crate::l10n::pick($text, const { $crate::l10n::places($text, [$(stringify!($value)),+].len()) }),
            &[$(&$value),+],
        )
    };
}
pub(crate) use tr;

/// A count with its noun, singular only for 1: `plural!(count, "{0} project", "{0} projects")`. The
/// second text may have several forms in a language's table (see `form`).
macro_rules! plural {
    ($count:expr, $one:literal, $other:literal) => {{
        let count = $count;
        if count == 1 {
            $crate::l10n::tr!($one, count)
        } else {
            let text = $crate::l10n::pick($other, const { $crate::l10n::places($other, 1) });
            $crate::l10n::fill($crate::l10n::form(text, count as u64), &[&count])
        }
    }};
}
pub(crate) use plural;

/// `places` is where the text is in each table, from `places`.
pub fn pick(english: &'static str, places: Places) -> &'static str {
    match lang() as usize {
        0 => english,
        shown => TABLES[shown - 1][places[shown - 1]].1,
    }
}

/// The form of a counted text for `count`, which isn't 1. A language with several has them in one
/// entry: French's "for 0|for the rest", Ukrainian's "for 21, 31|for 2 to 4, 22 to 24|for the rest", Arabic's "for 0|for 2|for 3 to 10,
/// 103 to 110|for 11 to 99|for the rest".
pub fn form(text: &'static str, count: u64) -> &'static str {
    let place = match lang() {
        Lang::Arabic => match (count, count % 100) {
            (0, _) => 0,
            (2, _) => 1,
            (_, 3..=10) => 2,
            (_, 11..=99) => 3,
            _ => 4,
        },
        Lang::French => (count > 1) as usize,
        Lang::Ukrainian => match (count % 10, count % 100) {
            (_, 11..=14) => 2,
            (1, _) => 0,
            (2..=4, _) => 1,
            _ => 2,
        },
        _ => 0,
    };
    text.split('|').nth(place).unwrap_or(text)
}

/// Puts `values` in place of `{0}`, `{1}`, and so on. Braces inside a value stay as they are.
pub fn fill(text: &str, values: &[&dyn Display]) -> String {
    let mut parts = text.split('{');
    let mut filled = parts.next().unwrap_or_default().to_string();
    for part in parts {
        let (index, rest) = part.split_once('}').expect("a closed placeholder");
        filled += &values[index.parse::<usize>().expect("a numbered placeholder")].to_string();
        filled += rest;
    }
    filled
}

/// The place of `key` in each table, looked up while compiling.
pub const fn places(key: &str, values: usize) -> Places {
    assert!(placeholders(key) == values, "the values don't match the text's placeholders");
    let mut places = [0; TABLES.len()];
    let mut at = 0;
    while at < TABLES.len() {
        places[at] = place(TABLES[at], key);
        at += 1;
    }
    places
}

const fn place(table: Table, key: &str) -> usize {
    let mut at = 0;
    while at < table.len() {
        if same(table[at].0, key) {
            return at;
        }
        at += 1;
    }
    panic!("add this text to every table in l10n/");
}

const fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let mut at = 0;
    while at < a.len() && at < b.len() && a[at] == b[at] {
        at += 1;
    }
    at == a.len() && at == b.len()
}

const fn placeholders(text: &str) -> usize {
    let (text, mut at, mut count) = (text.as_bytes(), 0, 0);
    while at < text.len() {
        count += (text[at] == b'{') as usize;
        at += 1;
    }
    count
}

#[cfg(test)]
pub mod tests {
    use std::cell::Cell;

    use super::*;

    thread_local! {
        /// The language of one test, so tests in other threads keep theirs.
        pub(super) static LANG: Cell<Option<Lang>> = const { Cell::new(None) };
    }

    pub fn shown_in<T>(lang: Lang, f: impl FnOnce() -> T) -> T {
        LANG.set(Some(lang));
        let shown = f();
        LANG.set(None);
        shown
    }

    #[test]
    fn the_first_supported_language_wins() {
        let of = |names: &[&str]| detect(names.iter().copied());
        assert_eq!(of(&["pt_BR.UTF-8", "pt_BR", "pt", "C"]), Lang::Portuguese);
        assert_eq!(of(&["pt_PT@euro", "C"]), Lang::Portuguese);
        assert_eq!(of(&["it_IT", "it", "pt_BR", "en", "C"]), Lang::Portuguese);
        assert_eq!(of(&["vi_VN.UTF-8", "vi_VN", "vi", "C"]), Lang::Vietnamese);
        assert_eq!(of(&["it_IT", "vi_VN", "pt_BR", "C"]), Lang::Vietnamese);
        assert_eq!(of(&["uk_UA.UTF-8", "uk_UA", "uk", "C"]), Lang::Ukrainian);
        assert_eq!(of(&["zh_CN.UTF-8", "zh_CN", "zh", "C"]), Lang::Chinese);
        assert_eq!(of(&["zh_TW.UTF-8", "zh_TW", "zh", "C"]), Lang::English);
        assert_eq!(of(&["en_US.UTF-8", "en", "pt_BR", "C"]), Lang::English);
        assert_eq!(of(&["C", "pt"]), Lang::English);
        assert_eq!(of(&["nl_NL", "ptx"]), Lang::English);
        assert_eq!(of(&[]), Lang::English);
    }

    #[test]
    fn languages_and_tables_are_in_one_order() {
        for (lang, _, name) in &LANGUAGES[1..] {
            let own = shown_in(*lang, || tr!("Delete…"));
            assert!(own != "Delete…" && TABLES[*lang as usize - 1].contains(&("Delete…", own)), "{name}");
        }
    }

    #[test]
    fn settings_find_every_language_by_its_code() {
        for (at, (lang, code, name)) in LANGUAGES.iter().enumerate() {
            assert_eq!(detect([*code]), *lang, "{name}");
            assert!(LANGUAGES[..at].iter().all(|(other, ..)| other != lang), "{name} is there twice");
        }
    }

    #[test]
    fn text_follows_the_language_and_its_context() {
        assert_eq!(tr!("Cancel"), "Cancel");
        assert_eq!(tr!("Reset" as "status"), "Reset");
        assert_eq!(shown_in(Lang::Portuguese, || tr!("Cancel")), "Cancelar");
        assert_eq!(
            shown_in(Lang::Portuguese, || (tr!("Reset"), tr!("Reset" as "status"))),
            ("Redefinir", "Redefinido")
        );
        assert_eq!(shown_in(Lang::Vietnamese, || tr!("Cancel")), "Hủy");
        assert_eq!(shown_in(Lang::Vietnamese, || (tr!("Reset"), tr!("Reset" as "status"))), ("Đặt lại", "Đã đặt lại"));
    }

    #[test]
    fn fill_replaces_each_placeholder_once() {
        assert_eq!(fill("{1} of {0}", &[&"{1}", &2]), "2 of {1}");
        assert_eq!(fill("plain", &[]), "plain");
        assert_eq!(shown_in(Lang::Portuguese, || tr!("Delete “{0}”?", "a {0} b")), "Excluir “a {0} b”?");
        assert_eq!(shown_in(Lang::Vietnamese, || tr!("Delete “{0}”?", "a {0} b")), "Xóa “a {0} b”?");
    }

    #[test]
    fn counts_pick_the_form_of_each_language() {
        let shown = |count: u32| plural!(count, "{0} work item", "{0} work items");
        assert_eq!([0, 1, 2].map(shown), ["0 work items", "1 work item", "2 work items"]);
        assert_eq!(
            shown_in(Lang::Portuguese, || [0, 1, 2].map(shown)),
            ["0 itens de trabalho", "1 item de trabalho", "2 itens de trabalho"]
        );
        // Vietnamese has one form for every count.
        assert_eq!(
            shown_in(Lang::Vietnamese, || [0, 1, 2].map(shown)),
            ["0 hạng mục công việc", "1 hạng mục công việc", "2 hạng mục công việc"]
        );
        // Ukrainian has three.
        for (form, counts) in [("елемент", [1, 21, 101]), ("елементи", [2, 34, 102]), ("елементів", [0, 11, 112])]
        {
            for count in counts {
                assert!(shown_in(Lang::Ukrainian, || shown(count)).ends_with(&format!(" {form}")), "{count}");
            }
        }
    }

    /// `fill` counts on the same placeholders, and menus trim or keep a closing "…" in every language.
    #[test]
    fn every_translation_keeps_placeholders_and_ellipsis() {
        for (lang, ..) in &LANGUAGES[1..] {
            let table = TABLES[*lang as usize - 1];
            let forms = match lang {
                Lang::Arabic => 5,
                Lang::French => 2,
                Lang::Ukrainian => 3,
                _ => 1,
            };
            for (at, (key, translated)) in table.iter().enumerate() {
                let english = key.split('|').next().unwrap();
                let holes = |text: &str| {
                    let mut found: Vec<char> = text.split('{').skip(1).filter_map(|part| part.chars().next()).collect();
                    found.sort();
                    found
                };
                let values = vec![&"" as &dyn Display; placeholders(english)];
                fill(english, &values);
                for form in translated.split('|') {
                    // Arabic says none and two without a number.
                    let numberless = translated.contains('|') && *lang == Lang::Arabic && holes(form).is_empty();
                    assert!(numberless || holes(english) == holes(form), "{key}");
                    fill(form, &values);
                    assert_eq!(english.ends_with('…'), form.ends_with('…'), "{key}");
                    assert!(!form.is_empty(), "{key}");
                }
                let count = translated.split('|').count();
                assert!(count == 1 || count == forms, "{key}");
                assert!(table[..at].iter().all(|(other, _)| other != key), "{key} is there twice");
            }
            assert_eq!(table.len(), TABLES[0].len(), "a text no other language has");
        }
    }
}
