//! English or Spanish, following the system locale.
//!
//! Every message is written with both languages side by side, `t!("Checking", "Comprobando")`, so
//! neither can be forgotten: a message without its translation does not compile.

use std::cell::Cell;
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En,
    Es,
}

static LANG: AtomicU8 = AtomicU8::new(0);

thread_local! {
    // The tests draw every screen in both languages, in parallel.
    static HERE: Cell<Option<Lang>> = const { Cell::new(None) };
}

pub fn set(lang: Lang) {
    LANG.store(lang as u8, Ordering::Relaxed);
}

/// The language for this thread only.
pub fn set_here(lang: Lang) {
    HERE.with(|h| h.set(Some(lang)));
}

pub fn lang() -> Lang {
    HERE.with(Cell::get).unwrap_or(if LANG.load(Ordering::Relaxed) == Lang::Es as u8 { Lang::Es } else { Lang::En })
}

/// `setting` is what the configuration says: "es", "en", or anything else to follow the system.
pub fn detect(setting: &str, var: impl Fn(&str) -> Option<String>) -> Lang {
    let from = |s: &str| if s.starts_with("es") { Lang::Es } else { Lang::En };
    if matches!(setting, "es" | "en") {
        return from(setting);
    }
    // The order the C library follows. An empty variable counts as unset.
    ["LC_ALL", "LC_MESSAGES", "LANG"].iter().filter_map(|v| var(v)).find(|v| !v.is_empty()).map_or(Lang::En, |v| from(&v))
}

/// A message in the current language, with `format!` arguments captured by name.
#[macro_export]
macro_rules! t {
    ($en:literal, $es:literal $(, $arg:expr)* $(,)?) => {
        match $crate::i18n::lang() {
            $crate::i18n::Lang::En => format!($en $(, $arg)*),
            $crate::i18n::Lang::Es => format!($es $(, $arg)*),
        }
    };
}

/// "1 package", "3 packages".
pub fn count(n: usize, one: &str, many: &str) -> String {
    format!("{} {}", number(n as u64), if n == 1 { one } else { many })
}

/// Thousands separated the way the language does it. Spanish leaves four digits together.
pub fn number(n: u64) -> String {
    let digits = n.to_string();
    let (sep, from) = match lang() {
        Lang::En => (',', 4),
        Lang::Es => ('.', 5),
    };
    if digits.len() < from {
        return digits;
    }
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(sep);
        }
        out.push(c);
    }
    out
}

/// A size a person can read, in the units pacman uses.
pub fn size(bytes: u64) -> String {
    let mut value = bytes as f64;
    let mut unit = "B";
    for next in ["KiB", "MiB", "GiB", "TiB"] {
        if value < 1024.0 {
            break;
        }
        value /= 1024.0;
        unit = next;
    }
    let text = if unit == "B" || value >= 100.0 { format!("{value:.0}") } else { format!("{value:.1}") };
    let text = if lang() == Lang::Es { text.replace('.', ",") } else { text };
    format!("{text} {unit}")
}

/// The other way round, from what pacman prints: `20.07 MiB`.
pub fn bytes(text: &str) -> Option<u64> {
    let (n, unit) = text.trim().split_once(' ')?;
    let power = ["B", "KiB", "MiB", "GiB", "TiB"].iter().position(|u| *u == unit)?;
    Some((n.parse::<f64>().ok()? * 1024f64.powi(power as i32)) as u64)
}

pub fn duration(seconds: i64) -> String {
    let s = seconds.max(0);
    match (s / 3600, s / 60 % 60, s % 60) {
        (0, 0, s) => format!("{s} s"),
        (0, m, 0) => format!("{m} min"),
        (0, m, s) => format!("{m} min {s} s"),
        (h, m, _) => format!("{h} h {m} min"),
    }
}

/// The same as `t!` for text that never changes, such as the name of a key.
pub fn word(en: &'static str, es: &'static str) -> &'static str {
    if lang() == Lang::Es { es } else { en }
}

const MONTHS: [(&str, &str); 12] = [
    ("Jan", "ene"),
    ("Feb", "feb"),
    ("Mar", "mar"),
    ("Apr", "abr"),
    ("May", "may"),
    ("Jun", "jun"),
    ("Jul", "jul"),
    ("Aug", "ago"),
    ("Sep", "sep"),
    ("Oct", "oct"),
    ("Nov", "nov"),
    ("Dec", "dic"),
];

/// "28 dic 2026" or "28 Dec 2026".
pub fn date(d: chrono::NaiveDate) -> String {
    use chrono::Datelike;
    let (en, es) = MONTHS[d.month0() as usize];
    format!("{} {} {}", d.day(), if lang() == Lang::Es { es } else { en }, d.year())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_system_locale() {
        let env = |pairs: &'static [(&str, &str)]| move |k: &str| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| v.to_string());
        assert_eq!(detect("auto", env(&[("LANG", "es_ES.UTF-8")])), Lang::Es);
        assert_eq!(detect("auto", env(&[("LANG", "es_ES.UTF-8"), ("LC_MESSAGES", "C")])), Lang::En);
        assert_eq!(detect("auto", env(&[("LANG", "es_ES.UTF-8"), ("LC_ALL", "")])), Lang::Es);
        assert_eq!(detect("auto", env(&[])), Lang::En);
        assert_eq!(detect("en", env(&[("LANG", "es_ES.UTF-8")])), Lang::En);
    }

    #[test]
    fn numbers_and_sizes_read_naturally() {
        set_here(Lang::En);
        assert_eq!((number(999), number(1234), number(1_234_567)), ("999".into(), "1,234".into(), "1,234,567".into()));
        assert_eq!((size(0), size(1536), size(7_194_070_220)), ("0 B".into(), "1.5 KiB".into(), "6.7 GiB".into()));
        set_here(Lang::Es);
        assert_eq!((number(1234), number(12_345)), ("1234".into(), "12.345".into()));
        assert_eq!((size(1536), duration(75), duration(3700)), ("1,5 KiB".into(), "1 min 15 s".into(), "1 h 1 min".into()));
        assert_eq!(date(chrono::NaiveDate::from_ymd_opt(2026, 12, 28).unwrap()), "28 dic 2026");
    }
}
