use super::*;

mod strings;
use strings::{interface_strings, ui_sources};

/// The macOS app names the interface's languages to AppKit (`CFBundleLocalizations`), so its own
/// open and save panels speak them: the list is exactly the languages there are catalogs for.
#[test]
fn the_mac_app_names_every_interface_language() {
    let plist = include_str!("../../../../packaging/macos/Info.plist.in");
    let list = plist.split("<key>CFBundleLocalizations</key>").nth(1).and_then(|s| s.split("</array>").next()).unwrap_or_default();
    let mut named: Vec<String> = list.split("<string>").skip(1).filter_map(|s| s.split("</string>").next()).map(str::to_ascii_lowercase).collect();
    let mut ours: Vec<String> = Lang::all().map(|l| l.code().to_string()).collect();
    named.sort();
    ours.sort();
    assert_eq!(named, ours, "Info.plist.in's CFBundleLocalizations and the catalogs differ");
}

#[test]
fn catalogs_parse_cleanly() {
    for l in LANGUAGES.iter().skip(1) {
        let (entries, errors) = parse(l.source);
        assert!(errors.is_empty(), "{}: {errors:?}", l.code);
        assert!(entries.len() > 100, "{}: only {} entries", l.code, entries.len());
    }
}

/// The word written just before byte `at` of a sentence (spaces and an opening « skipped),
/// lower case.
fn word_before(sentence: &str, at: usize) -> String {
    let head = sentence.get(..at).unwrap_or("").trim_end_matches(|c: char| c.is_whitespace() || c == '«');
    let start = head.rfind(|c: char| !c.is_alphabetic()).map_or(0, |i| i + head.get(i..).and_then(|r| r.chars().next()).map_or(1, char::len_utf8));
    head.get(start..).unwrap_or("").to_lowercase()
}

/// In French « de », « le », « que » and a few more lose their vowel before one (« d’Ana »), so
/// a value filled in when the app runs can't come straight after them: the catalog says
/// « du dossier {folder} », « du compte {account} » instead. Values that are dates begin with the
/// day's name and may follow « le ».
#[test]
fn french_keeps_filled_in_values_away_from_words_that_elide() {
    const ELIDING: [&str; 10] = ["ce", "de", "je", "la", "le", "me", "ne", "que", "se", "te"];
    let Some(fr) = LANGUAGES.iter().find(|l| l.code == "fr") else { panic!("no French catalog") };
    let (entries, _) = parse(fr.source);
    let mut wrong: Vec<String> = Vec::new();
    for (source, french) in &entries {
        for (at, _) in french.match_indices('{') {
            let value: String = french.get(at + 1..).unwrap_or("").chars().take_while(|c| *c != '}').collect();
            let dated = matches!(value.as_str(), "date" | "when");
            if !dated && ELIDING.contains(&word_before(french, at).as_str()) {
                wrong.push(format!("{source} | {french}"));
            }
        }
    }
    assert!(wrong.is_empty(), "a value straight after a word French elides: {wrong:#?}");
    assert_eq!(word_before("Mise à jour de « {x}", 19), "de");
    assert_eq!(word_before("{x}", 0), "");
}

/// Issue #239: the reminder window's hint names its Snooze button as each language has it (in six,
/// it named another word: German "Erneut erinnern" beside a "Zurückstellen" button).
#[test]
fn the_snooze_hint_names_the_snooze_button() {
    for lang in Lang::for_picker() {
        set_current(lang);
        assert!(t("Click Snooze to be reminded again in:").contains(t("Snooze")), "{}", lang.code());
    }
    set_current(Lang::EN);
}

/// Issue #260: "eol@example.org needs its password" came up in English in a Russian window: a
/// notice naming an account is translated around its address, a server's reason after it too.
#[test]
fn an_account_needing_its_password_is_said_in_the_windows_language() {
    let ru = Lang::from_code("ru").unwrap();
    set_current(ru);
    assert_eq!(notice("ann@studio.example needs its password"), "Для ann@studio.example нужен пароль");
    assert_eq!(notice("ann@studio.example needs you to sign in again"), "ann@studio.example: войдите снова");
    let google = format!("ann@gmail.com needs its password: sign-in failed: {}", mailcraft_engine::model::GOOGLE_APP_PASSWORD_NEEDED);
    assert_eq!(notice(&google), format!("Для ann@gmail.com нужен пароль: {}", t(mailcraft_engine::model::GOOGLE_APP_PASSWORD_NEEDED)));
    assert_eq!(notice("ann@studio.example needs its password: LOGIN refused"), "Для ann@studio.example нужен пароль: LOGIN refused");
    // Not this notice: words before the address, or something else after it.
    assert_eq!(notice("Your mail needs its password checked"), "Your mail needs its password checked");
    assert_eq!(notice("ann@studio.example needs its passwords"), "ann@studio.example needs its passwords");
    set_current(Lang::EN);
    assert_eq!(notice("ann@studio.example needs its password"), "ann@studio.example needs its password");
}

/// Every interface string is in every catalog. With `MAILCRAFT_DUMP_STRINGS=<file>` set, the
/// strings are also written to that file, one a line, for a new language's catalog to start from.
#[test]
fn every_interface_string_is_translated() {
    let strings = interface_strings();
    if let Ok(path) = std::env::var("MAILCRAFT_DUMP_STRINGS") {
        let _ = std::fs::write(path, strings.iter().map(|s| s.replace('\n', "\\n")).collect::<Vec<_>>().join("\n"));
    }
    assert!(strings.len() > 200, "{} strings found", strings.len());
    for l in Lang::all().skip(1) {
        let missing: Vec<&String> = strings.iter().filter(|s| l.0.catalog().get(s.as_str()).is_none()).collect();
        assert!(missing.is_empty(), "{}: {} untranslated, e.g. {:?}", l.code(), missing.len(), missing.iter().take(12).collect::<Vec<_>>());
    }
}

#[test]
fn tags_templates_and_dates() {
    assert_eq!(lang_from_tag("pt_BR.UTF-8").map(Lang::code), Some("pt-br"));
    assert_eq!(lang_from_tag("pt-PT"), None);
    assert_eq!(lang_from_tag("zh-Hans-CN").map(Lang::code), Some("zh-hans"));
    assert_eq!(lang_from_tag("zh_TW").map(Lang::code), Some("zh-hant"));
    assert_eq!(lang_from_tag("zh-Hant-HK").map(Lang::code), Some("zh-hant"));
    assert_eq!(lang_from_tag("zh-Hans-HK").map(Lang::code), Some("zh-hans"), "the script wins over the region");
    assert_eq!(lang_from_tag("ko-KR").map(Lang::code), Some("ko"));
    assert_eq!(lang_from_tag("it_IT.UTF-8").map(Lang::code), Some("it"));
    assert_eq!(lang_from_tag("ru").map(Lang::code), Some("ru"));
    assert_eq!(lang_from_tag("tr").map(Lang::code), Some("tr"));
    assert_eq!(lang_from_tag("tr-TR").map(Lang::code), Some("tr"));
    assert_eq!(lang_from_tag("tr_TR.UTF-8").map(Lang::code), Some("tr"));
    assert_eq!(lang_from_tag("cs").map(Lang::code), Some("cs"));
    assert_eq!(lang_from_tag("cs-CZ").map(Lang::code), Some("cs"));
    assert_eq!(lang_from_tag("cs_CZ.UTF-8").map(Lang::code), Some("cs"));
    assert_eq!(lang_from_tag("sk").map(Lang::code), Some("sk"));
    assert_eq!(lang_from_tag("sk-SK").map(Lang::code), Some("sk"));
    assert_eq!(lang_from_tag("sk_SK.UTF-8").map(Lang::code), Some("sk"));
    assert_eq!(lang_from_tag("pl").map(Lang::code), Some("pl"));
    assert_eq!(lang_from_tag("pl-PL").map(Lang::code), Some("pl"));
    assert_eq!(lang_from_tag("pl_PL.UTF-8").map(Lang::code), Some("pl"));
    assert_eq!(lang_from_tag("hu").map(Lang::code), Some("hu"));
    assert_eq!(lang_from_tag("hu-HU").map(Lang::code), Some("hu"));
    assert_eq!(lang_from_tag("hu_HU.UTF-8").map(Lang::code), Some("hu"));
    assert_eq!(lang_from_tag("ro").map(Lang::code), Some("ro"));
    assert_eq!(lang_from_tag("ro-RO").map(Lang::code), Some("ro"));
    assert_eq!(lang_from_tag("ro_MD.UTF-8").map(Lang::code), Some("ro"));
    assert_eq!(lang_from_tag("da").map(Lang::code), Some("da"));
    assert_eq!(lang_from_tag("da-DK").map(Lang::code), Some("da"));
    assert_eq!(lang_from_tag("da_DK.UTF-8").map(Lang::code), Some("da"));
    assert_eq!(lang_from_tag("sv").map(Lang::code), Some("sv"));
    assert_eq!(lang_from_tag("sv-SE").map(Lang::code), Some("sv"));
    assert_eq!(lang_from_tag("sv_SE.UTF-8").map(Lang::code), Some("sv"));
    assert_eq!(lang_from_tag("hr").map(Lang::code), Some("hr"));
    assert_eq!(lang_from_tag("hr-HR").map(Lang::code), Some("hr"));
    assert_eq!(lang_from_tag("hr_HR.UTF-8").map(Lang::code), Some("hr"));
    assert_eq!(lang_from_tag("de-AT").map(Lang::code), Some("de"));
    assert_eq!(lang_from_tag("C"), Some(Lang::EN));
    assert_eq!(lang_from_tag("xx"), None);
    assert_eq!(fmt("Saved {n} in {folder}", &[("n", "3"), ("folder", "{n}")]), "Saved 3 in {n}", "values aren't templates");
    assert_eq!(fmt("{missing} ok", &[]), "{missing} ok");
    set_current(Lang::from_code("de").unwrap_or(Lang::EN));
    assert_ne!(date("Wed 21:51"), "Wed 21:51");
    set_current(Lang::from_code("ja").unwrap_or(Lang::EN));
    assert_eq!(date("Wed 1:53 PM"), "水 午後1:53", "a 12-hour time as Japanese writes it");
    assert_eq!(date("1 AM"), "午前1時", "an hour alone (the calendar's), as Japanese writes it");
    set_current(Lang::from_code("de").unwrap_or(Lang::EN));
    assert_eq!(date("Wed 1:53 PM"), "Mi 1:53 PM");
    assert_eq!(t("Delete"), "Löschen");
    assert_eq!((t("Archive"), tc("folder", "Archive")), ("Archivieren", "Archiv"), "the command, then the folder");
    assert_eq!(tc("folder", "Projects"), "Projects");
    set_current(Lang::from_code("ro").unwrap_or(Lang::EN));
    assert_eq!(number(25_000), "25.000", "Romanian groups thousands with dots");
    assert_eq!(date("Sat 14 Nov"), "sâm 14 nov");
    set_current(Lang::from_code("da").unwrap_or(Lang::EN));
    assert_eq!(number(25_000), "25.000", "Danish groups thousands with dots");
    assert_eq!(date("Sat 14 Nov"), "lør 14 nov");
    assert_eq!((t("Archive"), tc("folder", "Archive")), ("Arkivér", "Arkiv"), "the command, then the folder");
    set_current(Lang::from_code("sv").unwrap_or(Lang::EN));
    assert_eq!(number(25_000), "25\u{a0}000", "Swedish groups thousands with non-breaking spaces");
    assert_eq!(date("Sat 14 Nov"), "lör 14 nov");
    assert_eq!((t("Archive"), tc("folder", "Archive")), ("Arkivera", "Arkiv"), "the command, then the folder");
    set_current(Lang::from_code("cs").unwrap_or(Lang::EN));
    assert_eq!(number(25_000), "25\u{a0}000", "Czech groups thousands with non-breaking spaces");
    assert_eq!((t("Archive"), tc("folder", "Archive")), ("Archivovat", "Archiv"), "the command, then the folder");
    set_current(Lang::from_code("hr").unwrap_or(Lang::EN));
    assert_eq!(number(25_000), "25.000", "Croatian groups thousands with dots");
    assert_eq!(date("Sat 14 Nov"), "sub 14 stu");
    assert_eq!((t("January"), crate::calendar::date_month_name(1)), ("Siječanj", "siječnja"), "a month alone, then in a date");
    assert_eq!((t("Archive"), tc("folder", "Archive")), ("Arhiviraj", "Arhiva"), "the command, then the folder");
    set_current(Lang::EN);
    assert_eq!(date("Wed 21:51"), "Wed 21:51");
}

/// Gap 9: every minute of the day, shown in a time box on either clock in every language,
/// reads back as itself, whichever language it's typed in; as do the hours the calendar shows.
#[test]
fn every_time_shown_in_a_box_reads_back() {
    use mailcraft_engine::model::dates::{DateStyle, hour_label};
    for lang in Lang::all() {
        set_current(lang);
        for hours12 in [false, true] {
            let style = DateStyle { hours12, ..DateStyle::default() };
            for minute in 0..24 * 60 {
                let (hour, minute) = (minute / 60, minute % 60);
                let shown = time_box(hour, minute, style);
                assert_eq!(read_time(&shown), Some((hour, minute)), "{} {shown}", lang.code());
                assert_eq!(read_time(&shown.to_uppercase()), Some((hour, minute)), "{} {shown}", lang.code());
            }
            for hour in 0..24 {
                let shown = date(&hour_label(hour, style));
                assert_eq!(read_time(&shown), Some((hour, 0)), "{} {shown}", lang.code());
            }
        }
    }
    set_current(Lang::EN);
    // Typed as people do, in any language's words whichever is chosen.
    for (typed, time) in [("1:30 p. m.", (13, 30)), ("午後1:30", (13, 30)), ("午前1時", (1, 0)), ("오후 1시", (13, 0)), ("1:30 ÖS", (13, 30))]
    {
        assert_eq!(read_time(typed), Some(time), "{typed}");
    }
    for typed in ["13 PM", "25:00", "garbage", "午後13:30"] {
        assert_eq!(read_time(typed), None, "{typed}");
    }
}

/// Values filled into a template where right-to-left and left-to-right text meet are isolated,
/// so each keeps its own order: a server's error in an Arabic sentence was drawn scrambled
/// ("bob@x.example>: … rejected< 5.1.1 550").
#[test]
fn values_in_right_to_left_text_keep_their_order() {
    let error = "550 5.1.1 <bob@x.example>: Recipient address rejected";
    let arabic = fmt("لم تُرسل: {error}", &[("error", error)]);
    assert_eq!(arabic, format!("لم تُرسل: \u{2068}{error}\u{2069}"));
    assert_eq!(fmt("Not sent: {error}", &[("error", error)]), format!("Not sent: {error}"), "left to right only: as it was");
    assert_eq!(fmt("Organizer: {name}", &[("name", "דנה")]), "Organizer: \u{2068}דנה\u{2069}");
    assert_eq!(fmt("לא נשלח: {error}", &[("error", "")]), "לא נשלח: ", "nothing to isolate");
    // As egui draws it: the error reads as written, left to right, beside the Arabic.
    let ctx = egui::Context::default();
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        let job = egui::text::LayoutJob::simple(arabic.clone(), egui::FontId::proportional(14.0), egui::Color32::WHITE, f32::INFINITY);
        let g = ui.fonts_mut(|f| f.layout_job(job));
        let mut glyphs: Vec<(f32, char)> = g.rows.iter().flat_map(|r| r.row.glyphs.iter().map(|x| (x.pos.x, x.chr))).collect();
        glyphs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let seen: String = glyphs.iter().map(|(_, c)| *c).filter(|c| !matches!(c, '\u{2068}' | '\u{2069}')).collect();
        assert!(seen.contains(error), "{seen}");
    });
    out.textures_delta.clear();
}

#[test]
fn a_tour_in_the_pseudo_language_only_draws_known_strings() {
    let known = interface_strings();
    pseudo::set(true);
    crate::tests::tour();
    pseudo::set(false);
    let unknown: Vec<String> = pseudo::seen().into_iter().filter(|s| !known.contains(s)).collect();
    // Dynamic text (names, subjects, notices with values) also goes through `t`; only fixed
    // interface wording must be known. What reads as wording and the scan doesn't find (looked up
    // through a variable: "Incoming mail (IMAP)", "No task matches.") must still be in every
    // catalog; the only text drawn that isn't, the values the tour hands the interface.
    let values = [
        "Archive.pst: 100 messages imported".to_string(),
        format!("{}. Turn on IMAP on Outlook.com.", mailcraft_engine::model::MICROSOFT_IMAP_CLOSED),
    ];
    let wording: Vec<&String> = unknown
        .iter()
        .filter(|s| {
            s.len() < 120
                && !s.contains('@')
                && s.chars().next().is_some_and(char::is_uppercase)
                && s.split(' ').count() > 2
                && !s.contains("Storyboard")
                && !values.contains(s)
                && Lang::all().skip(1).any(|l| l.0.catalog().get(s.as_str()).is_none())
        })
        .collect();
    assert!(wording.is_empty(), "drawn, read as wording, but not in every catalog: {wording:?}");
    // Short labels too (the filter above passes "To:" and "Sent to", looked up by a variable):
    // what was drawn and is written as a literal in the interface's code is wording, and must
    // be in the catalogs.
    let sources = ui_sources().concat();
    let catalog = Lang::from_code("de").unwrap_or(Lang::EN).0.catalog();
    let literal: Vec<&String> =
        unknown.iter().filter(|s| !s.is_empty() && !catalog.contains_key(*s) && sources.contains(&format!("\"{s}\""))).collect();
    assert!(literal.is_empty(), "drawn, written in the code, but not in the catalogs: {literal:?}");
}

/// The Language list: English first, the languages in Latin letters by their own names with
/// accents set aside, then the other scripts; every language once.
#[test]
fn the_language_list_reads_in_order() {
    let names: Vec<&str> = Lang::for_picker().iter().map(|l| l.name()).collect();
    assert_eq!(names.len(), LANGUAGES.len());
    let latin = [
        "English",
        "Čeština",
        "Dansk",
        "Deutsch",
        "Español",
        "Français",
        "Hrvatski",
        "Italiano",
        "Magyar",
        "Nederlands",
        "Polski",
        "Português (Brasil)",
        "Română",
        "Slovenčina",
        "Svenska",
        "Türkçe",
    ];
    assert_eq!(names.get(..latin.len()), Some(&latin[..]), "{names:?}");
    assert!(names.iter().skip(latin.len()).all(|n| !n.is_ascii()), "{names:?}");
}

/// The catalog reader as it was, each key checked against every one before it: what [`parse`]
/// must still read, entry for entry and error for error.
fn parse_as_it_was(text: &str) -> (Vec<(String, String)>, Vec<String>) {
    let mut entries: Vec<(String, String)> = Vec::new();
    let mut errors = Vec::new();
    for (i, line) in text.lines().enumerate() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let mut cols = line.split('\t');
        let (Some(ctx), Some(src), Some(tr), None) = (cols.next(), cols.next(), cols.next(), cols.next()) else {
            errors.push(format!("line {}: expected context<TAB>source<TAB>translation", i + 1));
            continue;
        };
        match (unescape(src), unescape(tr)) {
            (Ok(s), Ok(t)) if !s.is_empty() && !t.is_empty() => {
                if placeholders(&s) != placeholders(&t) {
                    errors.push(format!("line {}: placeholders differ: {s:?}", i + 1));
                } else if s.ends_with('…') != t.ends_with('…') {
                    errors.push(format!("line {}: trailing ellipsis differs: {s:?}", i + 1));
                } else {
                    let key = if ctx.is_empty() { s } else { format!("{ctx}{CTX}{s}") };
                    if entries.iter().any(|(e, _)| *e == key) {
                        errors.push(format!("line {}: duplicate {key:?}", i + 1));
                    } else {
                        entries.push((key, t));
                    }
                }
            }
            (Err(e), _) | (_, Err(e)) => errors.push(format!("line {}: {e}", i + 1)),
            _ => errors.push(format!("line {}: empty column", i + 1)),
        }
    }
    (entries, errors)
}

/// A catalog with every kind of line: twice the same key (the first kept), a bad line before a
/// good one for the same key, escapes, contexts, comments.
const TRICKY: &str = "# a comment\n\tSave\tGuardar\n\tSave\tSalvar\nfolder\tArchive\tArchivo\n\tArchive\tArchivar\n\
    \tOpen {x}\tAbrir\n\tOpen {x}\tAbrir {x}\n\tTab\\there\tTab\\taquí\n\tBad\\q\tMal\n\tBad\\q\tMal2\n\ttwo\n\t\tvacío\n\
    \tMore…\tMás\n\tMore…\tMás…\n\tBack\\\\slash\tBarra\\\\invertida\n\t{time} AM\t{time} a. m.\n\t{time} AM\t{time} AM\n";

/// Every key of every catalog reads as it did, translated the same, with the same errors; and a
/// string read alone from a catalog's text ([`find`], what typing a time reads) is what the
/// whole catalog gives it.
#[test]
fn every_catalog_reads_as_it_did() {
    for (code, text) in LANGUAGES.iter().map(|l| (l.code, l.source)).chain([("tricky", TRICKY)]) {
        let (entries, errors) = parse(text);
        let (was, was_errors) = parse_as_it_was(text);
        assert_eq!(entries, was, "{code}");
        assert_eq!(errors, was_errors, "{code}");
        let catalog: HashMap<String, String> = entries.into_iter().collect();
        for (key, translation) in &was {
            assert_eq!(catalog.get(key), Some(translation), "{code} {key:?}");
            if !key.contains(CTX) {
                assert_eq!(find(text, key).as_ref(), Some(translation), "{code} {key:?}");
            }
        }
        for slot in ["{time}", "{hour}"] {
            for half in ["AM", "PM"] {
                let key = format!("{slot} {half}");
                assert_eq!(find(text, &key), catalog.get(&key).cloned(), "{code} {key:?}");
            }
        }
    }
    // Loaded, a right-to-left language's paragraphs that start with a Latin word read from the
    // right ([`from_the_right`]).
    for l in Lang::all() {
        let (was, _) = parse_as_it_was(l.0.source);
        assert_eq!(l.0.catalog().len(), was.len(), "{}", l.code());
        let loaded = |t: &String| if l.rtl() { from_the_right(t.clone()) } else { t.clone() };
        assert!(was.iter().all(|(k, t)| l.0.catalog().get(k) == Some(&loaded(t))), "{}", l.code());
    }
    let (tricky, _) = parse(TRICKY);
    assert_eq!(tricky.len(), 8, "{tricky:?}");
    assert_eq!(find(TRICKY, "Save").as_deref(), Some("Guardar"), "the first of two");
    assert_eq!(find(TRICKY, "Open {x}").as_deref(), Some("Abrir {x}"), "the first good one");
    assert_eq!(find(TRICKY, "Tab\there").as_deref(), Some("Tab\taquí"));
    assert_eq!(find(TRICKY, "Back\\slash").as_deref(), Some("Barra\\invertida"));
    assert_eq!(find(TRICKY, "Archive").as_deref(), Some("Archivar"), "not the folder's");
    assert_eq!(find(TRICKY, "Bad\\q"), None);
    assert_eq!(find(TRICKY, "Missing"), None);
}

/// The first time typed into a box (the words for before and after noon of every language),
/// cold; then parsing all the catalogs, as showing the interface in each language once does.
#[test]
#[ignore = "a measurement: cargo test --release -p mailcraft-ui-egui --lib measure_catalogs -- --ignored --nocapture"]
fn measure_catalogs() {
    let start = std::time::Instant::now();
    let halves = build_day_halves();
    let cold = start.elapsed();
    assert_eq!(dates::read_time("1:30 PM", &halves), Some((13, 30)));
    const ROUNDS: u32 = 20;
    let start = std::time::Instant::now();
    let mut entries = 0;
    for _ in 0..ROUNDS {
        for l in &LANGUAGES {
            entries += parse(l.source).0.len();
        }
    }
    let each = start.elapsed() / ROUNDS;
    println!("MEASURE first typed time (cold, every catalog's AM and PM): {cold:?}");
    println!("MEASURE parsing all {} catalogs ({} entries): {each:?}", LANGUAGES.len(), entries / ROUNDS as usize);
}

/// Every catalog's strings with a context are found by context and English as by their whole
/// key, and there are no others; the plain translation stays the fallback.
#[test]
fn contexted_strings_are_found_without_a_key() {
    for l in Lang::all() {
        let mut n = 0;
        for (key, t) in l.0.catalog() {
            if let Some((ctx, s)) = key.split_once(CTX) {
                assert_eq!(l.0.contexted(ctx, s), Some(t.as_str()), "{} {key:?}", l.code());
                n += 1;
            }
        }
        let indexed: usize = l.0.loaded().contexted.values().map(HashMap::len).sum();
        assert_eq!(indexed, n, "{}", l.code());
        assert!(n > 0 || l == Lang::EN, "{} has the folder names", l.code());
    }
    assert_eq!(Lang::from_code("de").and_then(|de| de.0.contexted("folder", "Archive")), Some("Archiv"));
    assert_eq!(Lang::from_code("de").and_then(|de| de.0.contexted("folder", "Projects")), None);
}

/// A folder's name looked up with its context, as the folder pane does for every folder on
/// every frame: in English, and in German (which has the folder's own word).
#[test]
#[ignore = "a measurement: cargo test --release -p mailcraft-ui-egui --lib measure_contexted_lookup -- --ignored --nocapture"]
fn measure_contexted_lookup() {
    for code in ["en", "de"] {
        set_current(Lang::from_code(code).unwrap_or(Lang::EN));
        let _ = tc("folder", "Archive");
        const ROUNDS: u32 = 1_000_000;
        let start = std::time::Instant::now();
        let mut bytes = 0;
        for _ in 0..ROUNDS {
            for name in ["Inbox", "Archive", "Projects"] {
                bytes += tc("folder", std::hint::black_box(name)).len();
            }
        }
        assert!(bytes > 0);
        println!("MEASURE tc(\"folder\", …) in {code}: {:?} a call", start.elapsed() / (ROUNDS * 3));
    }
    set_current(Lang::EN);
}

/// The File page's rail reads as different places in every language: About was "Info" in German
/// beside Info's "Informationen", and the same word as Info in Dutch and Polish.
#[test]
fn the_file_rail_names_each_place_apart() {
    let rail = crate::panes::backstage::RAIL_LABELS;
    for lang in Lang::all() {
        let names: Vec<String> = rail.iter().map(|l| tr(lang, l).to_lowercase()).collect();
        for (i, a) in names.iter().enumerate() {
            for (j, b) in names.iter().enumerate() {
                assert!(i == j || !b.starts_with(a.as_str()), "{}: \"{}\" and \"{}\" ({} and {})", lang.code(), a, b, rail[i], rail[j]);
            }
        }
    }
}

/// Audit S15: a label is in sentence case, its first word alone capitalised ("Address Book",
/// "Save As" and "Current Mailbox" stood beside "Save draft" and "Date & time"), but for names:
/// MailCraft's, other products', the special folders' and a few features'. A word after a
/// separator (" / ", " & ", " · ", a bullet) starts a phrase of its own. Short labels only: a sentence
/// can name a folder or a feature in passing.
#[test]
fn labels_are_in_sentence_case() {
    const NAMES: [&str; 20] = [
        // The longer first: taken out whole.
        "All Deleted Items",
        "All Junk Email",
        "Search Folder",
        "Search Folders",
        "Quick Step",
        "Deleted Items",
        "Sent Items",
        "Junk Email",
        "Global Address List",
        "Scheduling Assistant",
        "To-Do Bar",
        "Public Folders",
        "Focused Inbox",
        "All Inboxes",
        "All Sent",
        "Microsoft Graph",
        "Google Calendar",
        "Outlook data file",
        "Sample mailbox",
        "Open & Export",
    ];
    const WORDS: [&str; 16] = [
        "MailCraft",
        "Outlook",
        "Microsoft",
        "Windows",
        "OpenPGP",
        "GitHub",
        "AutoArchive",
        "Keychain",
        "Inbox",
        "Drafts",
        "Favorites",
        "Focused",
        "Other",
        "Bcc",
        "Cc",
        "To",
    ];
    let de = LANGUAGES.iter().find(|l| l.code == "de").map(|l| parse(l.source).0).unwrap_or_default();
    assert!(de.len() > 1000, "the catalog: {}", de.len());
    let mut titled = Vec::new();
    for (key, _) in &de {
        let english = key.rsplit(CTX).next().unwrap_or(key).trim();
        let mut rest = english.trim_end_matches('…').to_string();
        for n in NAMES {
            rest = rest.replace(n, "name");
        }
        let words: Vec<&str> = rest.split(' ').collect();
        if words.len() > 5 || rest.contains(['.', ':', ',', '(', '"', '{', '?', '!']) {
            continue;
        }
        for (i, w) in words.iter().enumerate() {
            let after_separator = i == 0 || ["/", "&", "·", "–", "•"].contains(&words[i - 1]);
            let capital = w.chars().next().is_some_and(char::is_uppercase) && w.chars().nth(1).is_some_and(char::is_lowercase);
            if capital && !after_separator && !WORDS.contains(w) {
                titled.push(english.to_string());
                break;
            }
        }
    }
    assert!(titled.is_empty(), "labels in Title Case: {titled:?}");
}

/// Every Hebrew and Arabic sentence reads from the right, as it's written: one whose first word
/// is in Latin letters ("MailCraft ישאל שוב אם…", "Ctrl+Enter שולח…") was laid out left to right,
/// read back to front, its full stop at its start.
#[test]
fn right_to_left_translations_read_from_the_right() {
    for code in ["he", "ar"] {
        let lang = Lang::from_code(code).unwrap_or(Lang::EN);
        let mut read = 0;
        for translation in lang.0.catalog().values() {
            for p in translation.split('\n').filter(|p| crate::bidi::has_rtl(p)) {
                let filled = fmt(p, &placeholders(p).into_iter().map(|n| (n, "x")).collect::<Vec<_>>());
                assert!(crate::bidi::paragraph_rtl(&filled), "{code}: {p:?}");
                read += 1;
            }
        }
        assert!(read > 1000, "{code}: {read}");
    }
    // As drawn: the full stop at the left, Ctrl+Enter at the right.
    let he = Lang::from_code("he").unwrap_or(Lang::EN);
    let said = tr(he, "Ctrl+Enter sends the message you're writing.");
    let ctx = egui::Context::default();
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        let job = egui::text::LayoutJob::simple(said.to_string(), egui::FontId::proportional(14.0), egui::Color32::WHITE, f32::INFINITY);
        let g = ui.fonts_mut(|f| f.layout_job(job));
        let mut glyphs: Vec<(f32, char)> = g.rows.iter().flat_map(|r| r.row.glyphs.iter().map(|x| (x.pos.x, x.chr))).collect();
        glyphs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let seen: String = glyphs.iter().map(|(_, c)| *c).filter(|c| !c.is_whitespace() && *c != '\u{200F}').collect();
        assert!(seen.starts_with('.') && seen.ends_with("Ctrl+Enter"), "{seen}");
    });
    out.textures_delta.clear();
}

/// A count of several has words for one too ("1 task", not "1 tasks"): the same text with 1 and
/// the thing in the singular, for the code to use when there's one. The others are never of one,
/// or say one in words of their own.
#[test]
fn a_count_of_several_has_words_for_one() {
    const NOUNS: [(&str, &str); 24] = [
        ("accounts", "account"),
        ("attachments", "attachment"),
        ("characters", "character"),
        ("contacts", "contact"),
        ("days", "day"),
        ("events", "event"),
        ("files", "file"),
        ("folders", "folder"),
        ("hours", "hour"),
        ("items", "item"),
        ("messages", "message"),
        ("minutes", "minute"),
        ("months", "month"),
        ("notes", "note"),
        ("pages", "page"),
        ("people", "person"),
        ("recipients", "recipient"),
        ("reminders", "reminder"),
        ("seconds", "second"),
        ("subtasks", "subtask"),
        ("tasks", "task"),
        ("weeks", "week"),
        // The same in English, not in other languages ("1 non lu", "2 non lus").
        ("overdue", "overdue"),
        ("unread", "unread"),
    ];
    // Shown for two or more alone, or with one said another way ("Every day", "New message").
    const APART: [&str; 14] = [
        "Clashes with {n} events on your calendar",
        "Every {days} days, old mail is archived by each folder's settings.",
        "Every {n} minutes",
        "Sending {count} messages · {n} s",
        "The first {shown} of {total} pages: open it to read the rest.",
        "These {n} messages will be deleted for good. This can't be undone.",
        "{done} of {total} data files",
        "{n} messages are being written. They're kept in Drafts if you save them.",
        "{n} messages are being written. They're kept in Drafts if you save them; those to be encrypted on this computer, and in Drafts only encrypted.",
        "{n} messages in this conversation",
        "{n} messages selected",
        "{n} messages",
        "{n} new messages",
        "{n} people who may not know each other will all see each other's addresses.",
    ];
    // A text's last word, as one or several alike.
    let end = |s: &str| {
        let last = s.rsplit(' ').next().unwrap_or("").trim_matches(|c: char| !c.is_alphabetic()).to_string();
        NOUNS.iter().find(|(many, _)| *many == last).map_or(last.trim_end_matches('s').to_string(), |(_, one)| (*one).to_string())
    };
    let strings = interface_strings();
    let mut counts = 0;
    for s in &strings {
        for (close, _) in s.match_indices("} ") {
            let Some(open) = s[..close].rfind('{') else { continue };
            let words: Vec<&str> = s[close + 2..].split(' ').take(2).map(|w| w.trim_matches(|c: char| !c.is_alphabetic())).collect();
            let Some((at, one)) = words.iter().enumerate().find_map(|(i, w)| NOUNS.iter().find(|(many, _)| many == w).map(|(_, one)| (i, *one)))
            else {
                continue;
            };
            counts += 1;
            if APART.contains(&s.as_str()) {
                continue;
            }
            let start = format!("{}1 {}{one}", &s[..open], if at == 1 { format!("{} ", words[0]) } else { String::new() });
            assert!(strings.iter().any(|o| o.starts_with(&start) && end(o) == end(s)), "{s:?} for one: \"{start}…\"");
        }
    }
    assert!(counts > 40, "{counts} counts found");
    // English says "1 unread" and "2 unread" alike; these don't.
    for (lang, one, many) in [("fr", "1 non lu", "{n} non lus"), ("pt-br", "1 não lido", "{n} não lidos"), ("da", "1 ulæst", "{n} ulæste")] {
        let catalog = Lang::from_code(lang).unwrap().0.catalog();
        assert_eq!((catalog.get("1 unread").map(String::as_str), catalog.get("{n} unread").map(String::as_str)), (Some(one), Some(many)), "{lang}");
    }
    let gone: Vec<&&str> = APART.iter().filter(|s| !strings.contains(**s)).collect();
    assert!(gone.is_empty(), "no longer in the interface: {gone:?}");
}
