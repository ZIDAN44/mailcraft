//! Interface languages. Strings in the code stay English and are the lookup keys; a catalog per
//! language (`*.tsv`) maps them to what the interface shows. Command ids, mail, file names, the
//! CLI and agents never see translated text. A string without a translation shows in English, so
//! catalogs can grow one entry at a time.
//!
//! The format and habits are the Crafting Apps' (WordCraft, PdfCraft): three TAB-separated
//! columns (`context`, English, translation), `\n` `\t` `\\` escapes, `{name}` placeholders kept
//! in both columns, `#` comments.
//!
//! The language follows the system's (Windows display language, macOS preferred languages,
//! `LANG`/`LC_*`; `MAILCRAFT_LANGUAGE` overrides) unless one is chosen in Settings.
//!
//! # Adding a language
//! Add `xx.tsv` next to `es.tsv` (translate from the *meaning* of the English, never from another
//! product's localisation) and a row to [`LANGUAGES`]. The tests check every catalog's entries
//! and that it covers every string the interface draws.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use mailcraft_engine::model::dates;

/// The language setting that follows the system.
pub const AUTO: &str = "auto";

pub struct LangInfo {
    /// BCP 47, lower case (`pt-br`, `zh-hans`); also the setting's value.
    pub code: &'static str,
    /// The language's own name, for the Settings list.
    pub name: &'static str,
    source: &'static str,
    /// Needs a CJK font.
    pub cjk: bool,
    /// Written right to left (its text goes through [`crate::bidi`]).
    pub rtl: bool,
    catalog: OnceLock<Catalog>,
}

pub static LANGUAGES: [LangInfo; 23] = [
    LangInfo { code: "en", name: "English", source: "", cjk: false, rtl: false, catalog: OnceLock::new() },
    LangInfo { code: "es", name: "Español", source: include_str!("i18n/es.tsv"), cjk: false, rtl: false, catalog: OnceLock::new() },
    LangInfo { code: "fr", name: "Français", source: include_str!("i18n/fr.tsv"), cjk: false, rtl: false, catalog: OnceLock::new() },
    LangInfo { code: "de", name: "Deutsch", source: include_str!("i18n/de.tsv"), cjk: false, rtl: false, catalog: OnceLock::new() },
    LangInfo { code: "da", name: "Dansk", source: include_str!("i18n/da.tsv"), cjk: false, rtl: false, catalog: OnceLock::new() },
    LangInfo { code: "sv", name: "Svenska", source: include_str!("i18n/sv.tsv"), cjk: false, rtl: false, catalog: OnceLock::new() },
    LangInfo { code: "hr", name: "Hrvatski", source: include_str!("i18n/hr.tsv"), cjk: false, rtl: false, catalog: OnceLock::new() },
    LangInfo { code: "hu", name: "Magyar", source: include_str!("i18n/hu.tsv"), cjk: false, rtl: false, catalog: OnceLock::new() },
    LangInfo { code: "nl", name: "Nederlands", source: include_str!("i18n/nl.tsv"), cjk: false, rtl: false, catalog: OnceLock::new() },
    LangInfo { code: "pt-br", name: "Português (Brasil)", source: include_str!("i18n/pt-br.tsv"), cjk: false, rtl: false, catalog: OnceLock::new() },
    LangInfo { code: "it", name: "Italiano", source: include_str!("i18n/it.tsv"), cjk: false, rtl: false, catalog: OnceLock::new() },
    LangInfo { code: "tr", name: "Türkçe", source: include_str!("i18n/tr.tsv"), cjk: false, rtl: false, catalog: OnceLock::new() },
    LangInfo { code: "cs", name: "Čeština", source: include_str!("i18n/cs.tsv"), cjk: false, rtl: false, catalog: OnceLock::new() },
    LangInfo { code: "sk", name: "Slovenčina", source: include_str!("i18n/sk.tsv"), cjk: false, rtl: false, catalog: OnceLock::new() },
    LangInfo { code: "pl", name: "Polski", source: include_str!("i18n/pl.tsv"), cjk: false, rtl: false, catalog: OnceLock::new() },
    LangInfo { code: "ro", name: "Română", source: include_str!("i18n/ro.tsv"), cjk: false, rtl: false, catalog: OnceLock::new() },
    LangInfo { code: "ru", name: "Русский", source: include_str!("i18n/ru.tsv"), cjk: false, rtl: false, catalog: OnceLock::new() },
    LangInfo { code: "ja", name: "日本語", source: include_str!("i18n/ja.tsv"), cjk: true, rtl: false, catalog: OnceLock::new() },
    LangInfo { code: "ko", name: "한국어", source: include_str!("i18n/ko.tsv"), cjk: true, rtl: false, catalog: OnceLock::new() },
    LangInfo { code: "zh-hans", name: "简体中文", source: include_str!("i18n/zh-hans.tsv"), cjk: true, rtl: false, catalog: OnceLock::new() },
    LangInfo { code: "zh-hant", name: "繁體中文", source: include_str!("i18n/zh-hant.tsv"), cjk: true, rtl: false, catalog: OnceLock::new() },
    LangInfo { code: "ar", name: "العربية", source: include_str!("i18n/ar.tsv"), cjk: false, rtl: true, catalog: OnceLock::new() },
    LangInfo { code: "he", name: "עברית", source: include_str!("i18n/he.tsv"), cjk: false, rtl: true, catalog: OnceLock::new() },
];

fn unescape(text: &str) -> Result<String, String> {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('\\') => out.push('\\'),
            Some(o) => return Err(format!("unknown escape \\{o}")),
            None => return Err("trailing backslash".into()),
        }
    }
    Ok(out)
}

/// A right-to-left language's translation with each of its paragraphs reading from the right, as
/// it's written: one whose first word is in Latin letters ("MailCraft ישאל שוב…", "Ctrl+Enter
/// שולח…") was laid out left to right, the sentence read back to front, its full stop at its
/// start. A right-to-left mark (U+200F) before such a paragraph sets its direction (UAX #9, P2).
/// A value filled in (`{n}`) doesn't count: it's isolated ([`fmt`]). One with no Hebrew or Arabic
/// letters (a name, a key) is left as it is.
fn from_the_right(text: String) -> String {
    let needs = |p: &str| crate::bidi::has_rtl(p) && !crate::bidi::paragraph_rtl(&without_values(p));
    if !text.split('\n').any(needs) {
        return text;
    }
    let marked: Vec<String> = text.split('\n').map(|p| if needs(p) { format!("\u{200F}{p}") } else { p.to_string() }).collect();
    marked.join("\n")
}

/// A template without its `{name}` placeholders.
fn without_values(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('{') {
        out.push_str(before);
        let Some((_, tail)) = after.split_once('}') else {
            out.push_str(after);
            return out;
        };
        rest = tail;
    }
    out.push_str(rest);
    out
}

/// `{name}` placeholders of a template, sorted.
pub fn placeholders(text: &str) -> Vec<&str> {
    let mut names = Vec::new();
    let mut rest = text;
    while let Some((_, after)) = rest.split_once('{') {
        let Some((name, tail)) = after.split_once('}') else { break };
        names.push(name);
        rest = tail;
    }
    names.sort_unstable();
    names
}

/// The entries of a catalog, and the errors of the lines that were skipped. A key written twice
/// keeps its first translation.
pub fn parse(text: &str) -> (Vec<(String, String)>, Vec<String>) {
    let mut entries: Vec<(String, String)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut errors = Vec::new();
    for (i, line) in text.lines().enumerate() {
        match entry(line) {
            None => {}
            Some(Err(e)) => errors.push(format!("line {}: {e}", i + 1)),
            Some(Ok((key, t))) => {
                if seen.contains(&key) {
                    errors.push(format!("line {}: duplicate {key:?}", i + 1));
                } else {
                    seen.insert(key.clone());
                    entries.push((key, t));
                }
            }
        }
    }
    (entries, errors)
}

/// One line of a catalog as its key (the context and the English) and translation, or why it's
/// skipped; `None` for a blank line or a comment.
fn entry(line: &str) -> Option<Result<(String, String), String>> {
    if line.trim().is_empty() || line.starts_with('#') {
        return None;
    }
    let mut cols = line.split('\t');
    let (Some(ctx), Some(src), Some(tr), None) = (cols.next(), cols.next(), cols.next(), cols.next()) else {
        return Some(Err("expected context<TAB>source<TAB>translation".into()));
    };
    Some(match (unescape(src), unescape(tr)) {
        (Ok(s), Ok(t)) if !s.is_empty() && !t.is_empty() => {
            if placeholders(&s) != placeholders(&t) {
                Err(format!("placeholders differ: {s:?}"))
            } else if s.ends_with('…') != t.ends_with('…') {
                Err(format!("trailing ellipsis differs: {s:?}"))
            } else {
                Ok((if ctx.is_empty() { s } else { format!("{ctx}{CTX}{s}") }, t))
            }
        }
        (Err(e), _) | (_, Err(e)) => Err(e),
        _ => Err("empty column".into()),
    })
}

/// The translation a catalog's text gives a string that has no context, as [`parse`] reads it
/// (its first good line), without reading the rest of the catalog.
fn find(text: &str, s: &str) -> Option<String> {
    text.lines()
        .filter(|line| {
            // Only a line whose English could be `s` is read in full.
            line.split('\t').nth(1).is_some_and(|src| if src.contains('\\') { unescape(src).is_ok_and(|u| u == s) } else { src == s })
        })
        .find_map(|line| entry(line)?.ok().filter(|(key, _)| key == s))
        .map(|(_, t)| t)
}

/// A language's translations: each by its key (the English, after its context and [`CTX`] when
/// it has one), and those with a context again by context, then English, so that looking one
/// up builds no key.
#[derive(Default)]
struct Catalog {
    all: HashMap<String, String>,
    contexted: HashMap<String, HashMap<String, String>>,
}

impl LangInfo {
    fn catalog(&self) -> &HashMap<String, String> {
        &self.loaded().all
    }

    /// `s`'s translation where its context is `ctx`, if the catalog has one.
    fn contexted(&self, ctx: &str, s: &str) -> Option<&str> {
        self.loaded().contexted.get(ctx)?.get(s).map(String::as_str)
    }

    fn loaded(&self) -> &Catalog {
        self.catalog.get_or_init(|| {
            let (entries, errors) = parse(self.source);
            for e in errors {
                log::warn!("{} catalog: {e} (shown in English)", self.code);
            }
            let mut catalog = Catalog::default();
            for (key, translation) in entries {
                let translation = if self.rtl { from_the_right(translation) } else { translation };
                if let Some((ctx, s)) = key.split_once(CTX) {
                    catalog.contexted.entry(ctx.to_string()).or_default().insert(s.to_string(), translation.clone());
                }
                catalog.all.insert(key, translation);
            }
            catalog
        })
    }
}

/// A language the interface can be shown in.
#[derive(Clone, Copy)]
pub struct Lang(&'static LangInfo);

impl PartialEq for Lang {
    fn eq(&self, other: &Self) -> bool {
        self.0.code == other.0.code
    }
}

impl std::fmt::Debug for Lang {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Lang({})", self.0.code)
    }
}

impl Lang {
    pub const EN: Lang = Lang(&LANGUAGES[0]);

    pub fn code(self) -> &'static str {
        self.0.code
    }
    pub fn name(self) -> &'static str {
        self.0.name
    }
    pub fn cjk(self) -> bool {
        self.0.cjk
    }
    pub fn rtl(self) -> bool {
        self.0.rtl
    }
    pub fn all() -> impl Iterator<Item = Lang> {
        LANGUAGES.iter().map(Lang)
    }
    /// The languages as the Language list shows them: English first, then those written in
    /// Latin letters in the order of their own names with accents set aside (Español between
    /// Deutsch and Français, Türkçe after Português), then the other scripts (as GridCraft's
    /// list).
    pub fn for_picker() -> Vec<Lang> {
        let mut all: Vec<Lang> = Self::all().collect();
        all.sort_by_cached_key(|l| {
            // Latin letters, accented ones too, end before U+0250.
            let latin = l.name().chars().all(|c| !c.is_alphabetic() || (c as u32) < 0x250);
            (l.code() != "en", !latin, mailcraft_engine::model::search::fold::fold_all(l.name()), l.name().to_string())
        });
        all
    }
    pub fn from_code(code: &str) -> Option<Lang> {
        LANGUAGES.iter().find(|l| l.code.eq_ignore_ascii_case(code)).map(Lang)
    }
    /// The setting (`auto` or a code) as a language.
    pub fn from_pref(pref: &str) -> Lang {
        Lang::from_code(pref).unwrap_or_else(system_lang)
    }
}

/// The language for a locale tag (`pt_BR.UTF-8`, `zh-Hans-CN`, `ja-JP`), if there's a catalog.
pub fn lang_from_tag(tag: &str) -> Option<Lang> {
    let base = tag.split(['.', '@']).next().unwrap_or("").replace('_', "-").to_ascii_lowercase();
    let parts: Vec<&str> = base.split('-').filter(|p| !p.is_empty()).collect();
    let primary = *parts.first()?;
    if matches!(primary, "c" | "posix") {
        return Some(Lang::EN);
    }
    if primary == "zh" {
        // The script decides; without one, the region (Taiwan, Hong Kong, Macau write Traditional).
        let traditional = parts.iter().any(|p| matches!(*p, "hant" | "tw" | "hk" | "mo")) && !parts.contains(&"hans");
        return Lang::from_code(if traditional { "zh-hant" } else { "zh-hans" });
    }
    // Hebrew's old code.
    if primary == "iw" {
        return Lang::from_code("he");
    }
    if primary == "pt" {
        return parts.contains(&"br").then(|| Lang::from_code("pt-br")).flatten();
    }
    Lang::from_code(primary)
}

/// The system's language when there's a catalog for it; English otherwise (and in tests).
pub fn system_lang() -> Lang {
    if cfg!(test) {
        return Lang::EN;
    }
    static SYSTEM: OnceLock<Lang> = OnceLock::new();
    *SYSTEM.get_or_init(|| {
        if let Some(l) = std::env::var("MAILCRAFT_LANGUAGE").ok().and_then(|v| lang_from_tag(&v)) {
            return l;
        }
        sys_locale::get_locales().take(16).find_map(|t| lang_from_tag(&t)).unwrap_or(Lang::EN)
    })
}

thread_local! {
    static CURRENT: Cell<Lang> = const { Cell::new(Lang::EN) };
}

/// Set the language the interface is drawn in (each frame, from the setting).
pub fn set_current(lang: Lang) {
    CURRENT.set(lang);
}

/// A category's name as shown: one of the five MailCraft starts with, while it's still called
/// that, in the language shown (they stayed English in every language); any other as it's named.
pub fn category(name: &str) -> &str {
    const BUILT_IN: [&str; 5] = ["Important", "Work", "Personal", "To do", "Later"];
    if BUILT_IN.contains(&name) { t(name) } else { name }
}

/// A calendar's name as shown: one called "Calendar" (this computer's, or a server's first, as
/// most servers name it) in the language shown.
pub fn calendar(name: &str) -> &str {
    if name == "Calendar" { t(name) } else { name }
}

/// A whole number as the language writes it, its thousands grouped ("1,000", "1.000",
/// "1 000"): the Options' counts were in English in every language.
pub fn number(n: u64) -> String {
    let sep = match current().code() {
        "da" | "de" | "es" | "hr" | "it" | "nl" | "pt-br" | "ro" | "tr" => ".",
        "fr" => "\u{202f}",
        "cs" | "hu" | "pl" | "ru" | "sk" | "sv" => "\u{a0}",
        _ => ",",
    };
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push_str(sep);
        }
        out.push(c);
    }
    out
}

pub fn current() -> Lang {
    CURRENT.get()
}

/// `s` in the current language (as written: egui orders right-to-left text when it draws it).
pub fn t(s: &str) -> &str {
    tr(current(), s)
}

/// A template in the current language with its `{name}` values filled in, ready to draw (see
/// `tf!`).
pub fn tfmt(template: &str, args: &[(&str, &str)]) -> String {
    fmt(tr(current(), template), args)
}

/// MailCraft's own words for a refusal, found in an error (Google asking for an app password,
/// issue #164: after "sign-in failed: " where the server's refusal of a message passes it
/// on; why a shared mailbox didn't open; why a draft to be encrypted wasn't saved), translated;
/// `None` for a server's own words, which aren't.
pub fn fixed_reason(error: &str) -> Option<String> {
    use mailcraft_engine::model::{
        DRAFT_KEY_NOT_READY, DRAFT_NO_KEY, DRAFT_NOT_ENCRYPTED, DRAFT_NOT_KEPT, GOOGLE_APP_PASSWORD_NEEDED, MICROSOFT_ACCESS_REFUSED,
        SHARED_MAILBOX_DENIED, SHARED_MAILBOX_EMPTY, SHARED_MAILBOX_REFUSED,
    };
    // A draft not kept either is matched first: it's no refusal that says it was kept.
    [
        GOOGLE_APP_PASSWORD_NEEDED,
        MICROSOFT_ACCESS_REFUSED,
        SHARED_MAILBOX_DENIED,
        SHARED_MAILBOX_EMPTY,
        SHARED_MAILBOX_REFUSED,
        DRAFT_NOT_KEPT,
        DRAFT_NOT_ENCRYPTED,
        DRAFT_NO_KEY,
        DRAFT_KEY_NOT_READY,
    ]
    .into_iter()
    .find(|r| error.contains(r))
    .map(|r| t(r).to_string())
}

/// An error as shown: [`fixed_reason`] alone where it holds one, else as it is.
pub fn error(e: &str) -> String {
    fixed_reason(e).unwrap_or_else(|| t(e).to_string())
}

/// A notice as shown: translated where its text is fixed, or "Not sent: " and a
/// [`fixed_reason`].
pub fn notice(text: &str) -> String {
    if let Some(shown) = account_notice(text).or_else(|| directory_notice(text)).or_else(|| drafts_held(text)) {
        return shown;
    }
    match (fixed_reason(text), text.starts_with("Not sent: ")) {
        (Some(r), true) => tfmt("Not sent: {error}", &[("error", &r)]),
        (Some(r), false) => r,
        (None, _) => t(text).to_string(),
    }
}

/// How many drafts an earlier version kept still wait ([`mailcraft_engine::model::DRAFTS_HELD`]),
/// translated with its number.
fn drafts_held(text: &str) -> Option<String> {
    use mailcraft_engine::model::DRAFTS_HELD;
    let (before, after) = DRAFTS_HELD.split_once("{n}")?;
    let n: u64 = text.strip_prefix(before)?.strip_suffix(after)?.parse().ok()?;
    Some(tfmt(DRAFTS_HELD, &[("n", &number(n))]))
}

/// A notice the engine writes as an account's address and what it needs ("{email} needs its
/// password", then ": " and the server's reason when there is one), translated: it came out in
/// English in a Russian window (issue #260), its address keeping the whole from the catalogs.
fn account_notice(text: &str) -> Option<String> {
    const PASSWORD: &str = " needs its password";
    const SIGN_IN: &str = " needs you to sign in again";
    let (at, len, password) = [(PASSWORD, true), (SIGN_IN, false)].into_iter().find_map(|(what, p)| text.find(what).map(|at| (at, what.len(), p)))?;
    let who = text.get(..at)?;
    let why = match text.get(at + len..)? {
        "" => None,
        rest => Some(error(rest.strip_prefix(": ")?)),
    };
    // An address has no spaces: words before it aren't this notice.
    if who.is_empty() || who.contains(char::is_whitespace) {
        return None;
    }
    let shown = if password { tf!("{email} needs its password", email = who) } else { tf!("{email} needs you to sign in again", email = who) };
    Some(match why {
        Some(why) => format!("{shown}: {why}"),
        None => shown,
    })
}

/// The notice that an account's directory can't be searched, and why: translated with the
/// account's address kept, as its mail goes on (issue #582's words for a refusal, alone, read as
/// if the account had none).
fn directory_notice(text: &str) -> Option<String> {
    let (who, why) = text.split_once(": the directory can't be searched: ")?;
    if who.is_empty() || who.contains(char::is_whitespace) {
        return None;
    }
    Some(tf!("{email}: the directory can't be searched: {error}", email = who, error = error(why)))
}

/// Separates a context from the English in catalog keys.
const CTX: char = '\u{4}';

/// `s` where its context tells words that are the same in English apart (`folder`: the
/// Archive folder, not the Archive command); the plain translation without one.
pub fn tc<'a>(ctx: &str, s: &'a str) -> &'a str {
    #[cfg(test)]
    if pseudo::on() {
        return pseudo::mark(s);
    }
    current().0.contexted(ctx, s).unwrap_or_else(|| t(s))
}

/// `s`'s translation where its context is `ctx`, when the catalog has one of its own there (no
/// plain one in its place).
pub fn tc_own(ctx: &str, s: &str) -> Option<&'static str> {
    #[cfg(test)]
    if pseudo::on() {
        return None;
    }
    current().0.contexted(ctx, s)
}

/// `s` as a heading starts it: its first letter a capital (issue #215: Russian weekdays, small
/// inside a sentence, began the message list's date headings small, under Сегодня and Вчера).
/// Turkish and Azerbaijani's dotted i is İ.
pub fn heading(s: &str) -> String {
    let mut letters = s.chars();
    let Some(first) = letters.next().filter(|c| c.is_lowercase()) else { return s.to_string() };
    let dotted = first == 'i' && matches!(current().code(), "tr" | "az");
    let capital: String = if dotted { "İ".to_string() } else { first.to_uppercase().collect() };
    capital + letters.as_str()
}

/// A folder's name as shown: the name its server gives a special folder as it is (Exchange
/// names them in the mailbox's language, as Outlook shows them), any other translated.
pub fn folder(f: &mailcraft_engine::model::Folder) -> String {
    match f.server_name() {
        Some(n) => n.to_string(),
        None => tc("folder", &f.display_name()).to_string(),
    }
}

/// `s` in `lang` (unchanged without a translation).
pub fn tr(lang: Lang, s: &str) -> &str {
    #[cfg(test)]
    if pseudo::on() {
        return pseudo::mark(s);
    }
    lang.0.catalog().get(s).map_or(s, String::as_str)
}

/// Fill `{name}` placeholders in one pass (values are never read as templates).
///
/// Where right-to-left and left-to-right text meet (a Hebrew or Arabic template, or such a
/// value), each value is isolated (FSI … PDI, UAX #9): a server's "550 5.1.1 <bob@x.example>"
/// in an Arabic sentence kept its own order instead of being drawn as "bob@x.example>…< 5.1.1
/// 550". Text with no right-to-left letters is left as it is.
pub fn fmt(template: &str, args: &[(&str, &str)]) -> String {
    let rtl_template = crate::bidi::has_rtl(template);
    let mut out = String::with_capacity(template.len() + 16);
    let mut rest = template;
    while let Some((before, after)) = rest.split_once('{') {
        out.push_str(before);
        let Some((name, tail)) = after.split_once('}') else {
            out.push('{');
            out.push_str(after);
            return out;
        };
        match args.iter().find(|(k, _)| *k == name) {
            Some((_, v)) if !v.is_empty() && (rtl_template || crate::bidi::has_rtl(v)) => {
                out.push('\u{2068}');
                out.push_str(v);
                out.push('\u{2069}');
            }
            Some((_, v)) => out.push_str(v),
            None => {
                out.push('{');
                out.push_str(name);
                out.push('}');
            }
        }
        rest = tail;
    }
    out.push_str(rest);
    out
}

/// A date or time from `dates` with its English day and month names translated, and a 12-hour
/// time written as the language writes it.
pub fn date(s: &str) -> String {
    const NAMES: [&str; 26] = [
        "Mon",
        "Tue",
        "Wed",
        "Thu",
        "Fri",
        "Sat",
        "Sun",
        "Jan",
        "Feb",
        "Mar",
        "Apr",
        "May",
        "Jun",
        "Jul",
        "Aug",
        "Sep",
        "Oct",
        "Nov",
        "Dec",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
    ];
    if current() == Lang::EN {
        return s.to_string();
    }
    let mut out: Vec<String> = Vec::new();
    for w in s.split(' ') {
        // A 12-hour time (`1:53 PM`) or hour (`1 PM`, the calendar's): as the language writes it,
        // its AM or PM before the time where that's the way (午後1:53, 午後1時).
        if matches!(w, "AM" | "PM")
            && let Some(time) = out.last().filter(|t| !t.is_empty() && t.chars().all(|c| c.is_ascii_digit() || c == ':'))
        {
            let written = if time.contains(':') {
                tr(current(), &format!("{{time}} {w}")).replace("{time}", time)
            } else {
                tr(current(), &format!("{{hour}} {w}")).replace("{hour}", time)
            };
            out.pop();
            out.push(written);
            continue;
        }
        out.push(if NAMES.contains(&w) { tr(current(), w) } else { w }.to_string());
    }
    out.join(" ")
}

/// A time of day (hour 0 to 23) as a box to type a time in shows it (gap 9): `13:30`, or on a
/// 12-hour clock as the language writes it (`1:30 PM`, `午後1:30`).
pub fn time_box(hour: u32, minute: u32, style: dates::DateStyle) -> String {
    date(&dates::time_text(hour, minute, style))
}

/// A time typed into a box, as (hour 0 to 23, minute): on either clock, with the words for
/// before and after noon of any language there's a catalog for (gap 9).
pub fn read_time(text: &str) -> Option<(u32, u32)> {
    dates::read_time(text, day_halves())
}

/// `AM` and `PM`, and what every catalog writes around a 12-hour time and hour in their place
/// (`午後{time}`, `午後{hour}時`), as [`date`] shows them.
fn day_halves() -> &'static dates::DayHalves {
    static HALVES: OnceLock<dates::DayHalves> = OnceLock::new();
    HALVES.get_or_init(build_day_halves)
}

/// Read from each catalog's text: the four strings of every language don't need its whole
/// catalog built (and kept) for the first time typed into a box.
fn build_day_halves() -> dates::DayHalves {
    let mut halves = dates::DayHalves::default();
    for lang in &LANGUAGES {
        for slot in ["{time}", "{hour}"] {
            let word = |half: &str| find(lang.source, &format!("{slot} {half}")).map(|w| w.replace(slot, ""));
            if let (Some(am), Some(pm)) = (word("AM"), word("PM")) {
                halves.add(&am, &pm);
            }
        }
    }
    halves
}

mod app_menu;
mod files;
mod mail;
pub use app_menu::app_menu_word;
pub use files::{file_dialog_word, file_kind};
pub use mail::mail_words;

#[cfg(test)]
pub(crate) mod pseudo {
    //! A test-only pseudo-language: every looked-up string is recorded and comes back wrapped in
    //! `⟦…⟧`, so the coverage test can list what the interface draws.
    use std::cell::{Cell, RefCell};
    use std::collections::{BTreeSet, HashMap};

    thread_local! {
        static ON: Cell<bool> = const { Cell::new(false) };
        static CACHE: RefCell<HashMap<String, &'static str>> = RefCell::new(HashMap::new());
        static SEEN: RefCell<BTreeSet<String>> = const { RefCell::new(BTreeSet::new()) };
    }

    pub fn on() -> bool {
        ON.get()
    }
    pub fn set(on: bool) {
        ON.set(on);
    }
    pub fn seen() -> BTreeSet<String> {
        SEEN.with_borrow(Clone::clone)
    }
    pub fn mark(s: &str) -> &'static str {
        SEEN.with_borrow_mut(|l| l.insert(s.to_string()));
        CACHE.with_borrow_mut(|c| *c.entry(s.to_string()).or_insert_with(|| Box::leak(format!("⟦{s}⟧").into_boxed_str())))
    }
}

#[cfg(test)]
mod tests;
