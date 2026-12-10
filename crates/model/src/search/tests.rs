use super::*;
use crate::dates::Clock;
use crate::dates::zone::Zone;
use crate::{EmailAddress, Flags};

fn sample() -> Summary {
    Summary {
        subject: "Project kickoff: storyboards".into(),
        from: EmailAddress::new("Zoe Park", "zoe@studio.example"),
        to: vec![EmailAddress::new("Ann", "ann@studio.example")],
        preview: "Bring the sketches for the opening scene".into(),
        has_attachments: true,
        flags: Flags { seen: false, flagged: true, ..Default::default() },
        ..Default::default()
    }
}

/// A query against a summary and a text (`""`: nothing besides the summary).
fn eval(query: &Query, m: &Summary, text: &dyn TextSource) -> Tri {
    let st = SummaryText::of(m);
    query.eval(&Doc { summary: m, summary_text: &st, awaiting: false, files: None, text })
}

fn q(s: &str, m: &Summary) -> bool {
    eval(&Query::parse(s), m, &"") == Tri::Yes
}

/// A text the index knows has every word looked for.
struct Found;

impl TextSource for Found {
    fn word(&self, _: TextField, _: &str) -> Tri {
        Tri::Yes
    }

    fn phrase(&self, _: TextField, _: &[String], _: &str) -> Tri {
        Tri::Unknown
    }
}

/// Whitespace between `field:` and its value is tolerated.
#[test]
fn whitespace_between_field_and_value() {
    let m = sample();
    assert_eq!(Query::parse("from: zoe").clauses, Query::parse("from:zoe").clauses);
    assert_eq!(Query::parse("FROM:   \"zoe park\"  -is:  read").clauses, Query::parse("from:\"zoe park\" -is:read").clauses);
    assert!(q("from: zoe", &m) && !q("from: ann", &m) && q("to: ann", &m) && q("-is: read", &m));
    // Unknown prefixes stay plain words, and so does a trailing `from:`.
    assert_eq!(Query::parse("note: zoe").clauses.len(), 2);
    assert_eq!(Query::parse("zoe from:").clauses.len(), 2);
    assert!(Query::parse("from:\t\n").clauses.len() == 1);
}

/// Sizes, and lists matching any of their names.
#[test]
fn sizes_and_lists() {
    let mut m = sample();
    m.size = 300 * 1024;
    assert!(q("larger:100KB", &m) && q("larger:100kb", &m) && !q("larger:1MB", &m) && q("smaller:0.5mb", &m) && !q("smaller:300K", &m));
    assert!(q("-larger:1MB", &m) && q("larger:307199", &m) && !q("larger:307200", &m));
    // Not sizes: plain words, never a crash.
    for junk in ["larger:", "larger:big", "larger:-5", "larger:1e999MB", "larger:NaN", "smaller:12XB", "larger:99999999999999999999GB"] {
        let _ = q(junk, &m);
    }
    assert_eq!(Query::parse("larger:99999999999999999999GB").clauses[0].term, Term::Size(true, 1024u64.pow(4)));
    // A space before the unit, quoted or not, is still one size (it was 2 bytes and "mb").
    for spaced in ["larger:2 MB", "larger:\"2 MB\"", "larger:2 mb budget"] {
        let parsed = Query::parse(spaced);
        assert_eq!(parsed.clauses[0].term, Term::Size(true, 2 << 20), "{spaced}");
        assert_eq!(parsed.clauses.len(), 1 + usize::from(spaced.ends_with("budget")), "{spaced}");
    }
    assert_eq!(Query::parse("larger:2 m&m").clauses.len(), 2, "a word that only starts like a unit stays a word");
    assert!(q("from:ana,zoe", &m) && q("from:\"zoe park\",ann", &m) && !q("from:ana,jun", &m) && q("to:x,ann", &m));
    assert!(!q("-from:ana,zoe", &m) && q("from:zoe,", &m) && q("from:,zoe", &m));
    assert_eq!(Query::parse("from:,,").clauses.len(), 1, "commas alone: a phrase to look for");
    assert!(matches!(&Query::parse("from:a,b,c").clauses[0].term, Term::AnyOf(v) if v.len() == 3));
}

#[test]
fn parsing() {
    let p = Query::parse("from:zoe \"opening scene\" -is:read has:attachment");
    assert_eq!(p.clauses.len(), 4);
    assert_eq!(p.clauses[0].term, Term::Words(Field::From, vec!["zoe".into()]));
    assert_eq!(p.clauses[1].term, Term::Phrase(Field::Any, "opening scene".into()));
    assert!(p.clauses[2].negated);
    assert!(Query::parse("   ").is_empty());
    assert_eq!(Query::parse("subject:\"a b\"").clauses[0].term, Term::Phrase(Field::Subject, "a b".into()));
    assert_eq!(Query::parse("attachment:report,plan").clauses[0].term, {
        Term::AnyOf(vec![Term::Words(Field::Attachment, vec!["report".into()]), Term::Words(Field::Attachment, vec!["plan".into()])])
    });
    assert_eq!(Query::parse("attachments:\"q3 plan\"").clauses[0].term, Term::Phrase(Field::Attachment, "q3 plan".into()));
}

#[test]
fn matching() {
    let m = sample();
    assert!(q("proj", &m));
    assert!(q("from:zoe", &m));
    assert!(!q("from:ann", &m));
    assert!(q("to:ann", &m));
    assert!(q("subject:kickoff is:unread is:flagged", &m));
    assert!(q("hasattachments:yes", &m));
    assert!(!q("is:read", &m));
    assert!(q("\"opening scene\"", &m));
    assert!(!q("\"scene opening\"", &m));
    assert!(q("-from:ann", &m));
    assert!(q("zoe@studio.example", &m));
    assert!(q("body:sketches", &m));
    assert!(!q("is:important", &m) && !q("is:categorized", &m));
    let mut m2 = m.clone();
    m2.importance = 1;
    m2.flags.keywords = vec!["$Pinned".into(), "work".into()];
    assert!(q("is:important is:categorized", &m2));
    assert!(!q("is:complete", &m2));
    m2.flags.keywords.push(crate::FOLLOW_UP_COMPLETE.into());
    m2.flags.flagged = false;
    assert!(q("is:complete", &m2) && q("is:completed", &m2) && !q("-is:complete", &m2));
    // Flagged again elsewhere, the keyword left behind: flagged, as the list shows it.
    m2.flags.flagged = true;
    assert!(!q("is:complete", &m2) && q("-is:complete", &m2) && q("is:flagged", &m2));
    let label = Query { clauses: vec![Clause { term: Term::Categorized(vec!["$label1".into()]), negated: false }], problems: Vec::new() };
    assert_eq!(eval(&label, &m2, &""), Tri::Yes, "a keyword not in the list counts");
    m2.flags.keywords = vec!["$Pinned".into(), "$Forwarded".into(), "NonJunk".into(), "$MailFlagBit1".into()];
    assert_eq!(eval(&label, &m2, &""), Tri::No, "system keywords don't");
    m2.flags.keywords.push("$LABEL1".into());
    assert_eq!(eval(&label, &m2, &""), Tri::Yes);
    assert_eq!(eval(&Query::parse(""), &m, &""), Tri::Yes);
}

/// The body's text and the files' names answer what the summary doesn't, each where asked.
#[test]
fn the_text_answers_body_and_names() {
    let m = sample();
    let doc = IndexDoc {
        text: "The budget for the shoot".into(),
        names: vec!["Q3 Plan.pdf".into()],
        files: 1,
        truncated: false,
        parts_cut: false,
        has_text: true,
    };
    let t = |s: &str| eval(&Query::parse(s), &m, &doc);
    assert_eq!(t("budget"), Tri::Yes);
    assert_eq!(t("body:budget"), Tri::Yes);
    assert_eq!(t("attachment:budget"), Tri::No, "names only");
    assert_eq!(t("attachment:plan"), Tri::Yes);
    assert_eq!(t("attachment:\"q3 plan\""), Tri::Yes);
    assert_eq!(t("plan"), Tri::Yes, "words anywhere are looked for in the names too");
    assert_eq!(t("body:plan"), Tri::No);
    assert_eq!(t("\"for the shoot\""), Tri::Yes);
    assert_eq!(t("\"the shoot for\""), Tri::No);
    assert_eq!(t("-budget"), Tri::No);
    assert_eq!(t("-invoice"), Tri::Yes);
    assert_eq!(t("from:budget"), Tri::No, "the summary's fields don't read the text");
    assert_eq!(eval(&Query::parse("body:budget"), &m, &""), Tri::No, "without the text, the preview alone");
}

/// An address is found inside the preview's words, as in the rest of the summary, when the
/// text isn't there to look in.
#[test]
fn an_address_in_the_preview() {
    let mut m = sample();
    m.preview = "Write to <ana@studio.example> about it".into();
    assert!(q("ana@studio.example", &m));
    assert!(q("body:ana@studio.example", &m));
    assert!(q("\"ana@studio.example\"", &m));
    assert!(!q("jun@studio.example", &m));
}

/// The preview looked through for an address without being copied lower-cased first says what
/// the copy would: an ASCII one as it is, any other (a Kelvin sign lower-cases to `k`) copied.
#[test]
fn a_preview_looked_through_as_written_says_what_lower_cased_would() {
    for (text, want) in [
        ("Write to <ANA@Studio.Example>", "ana@studio.example"),
        ("Write to <ana@studio.example>", "ana@studio.exam"),
        ("ana@studio", "ana@studio.example"),
        ("", "a"),
        ("abc", ""),
        ("a\u{212a}b@studio.example", "akb@studio"),
        ("Zürich ana@x.example", "ana@x.example"),
        ("Ana@x", "Ana@x"),
    ] {
        assert_eq!(matching::lowered_contains(text, want), text.to_lowercase().contains(want), "{text:?} {want:?}");
    }
}

/// `has:attachment` asks the text's files first (pictures shown in it aren't), then the summary.
#[test]
fn files_known_from_the_text_come_first() {
    let mut m = sample();
    m.has_attachments = true;
    let st = SummaryText::of(&m);
    let query = Query::parse("has:attachment");
    let doc = |files| Doc { summary: &m, summary_text: &st, awaiting: false, files, text: &"" };
    assert_eq!(query.eval(&doc(Some(false))), Tri::No, "only a picture the text shows");
    assert_eq!(query.eval(&doc(Some(true))), Tri::Yes);
    assert_eq!(query.eval(&doc(None)), Tri::Yes, "not read yet: the summary's mark");
}

/// Kleene's logic: a no settles an AND, a yes an OR, and NOT turns yes and no round.
#[test]
fn three_valued_logic() {
    use Tri::{No, Unknown, Yes};
    for (a, b, and, or) in [
        (Yes, Yes, Yes, Yes),
        (Yes, No, No, Yes),
        (Yes, Unknown, Unknown, Yes),
        (No, No, No, No),
        (No, Unknown, No, Unknown),
        (Unknown, Unknown, Unknown, Unknown),
    ] {
        assert_eq!((a.and(b), b.and(a), a.or(b), b.or(a)), (and, and, or, or), "{a:?} {b:?}");
    }
    assert_eq!((!Yes, !No, !Unknown), (No, Yes, Unknown));
}

/// What isn't in an index's postings is a no, unless the text it was made from was cut short:
/// then a word looked for, or left out with `-`, can't be told, and only a summary clause that
/// fails settles it. A message read whole with no text (pictures only) has no word: `-word`
/// finds it (658 of the 41 GB file's weren't found, and were told as not indexed yet).
#[test]
fn a_truncated_doc_is_unknown_when_a_word_is_missing() {
    let m = sample(); // unread
    let whole = IndexDoc { text: "storyboard notes".into(), has_text: true, ..Default::default() };
    let cut = IndexDoc { truncated: true, ..whole.clone() };
    let files_only = IndexDoc { text: String::new(), names: vec!["scan.pdf".into()], files: 1, truncated: false, parts_cut: false, has_text: false };
    let t = |s: &str, d: &IndexDoc| eval(&Query::parse(s), &m, d);
    assert_eq!((t("budget", &whole), t("-budget", &whole)), (Tri::No, Tri::Yes));
    assert_eq!((t("budget", &cut), t("-budget", &cut)), (Tri::Unknown, Tri::Unknown), "past the cut, it may be there");
    assert_eq!((t("budget", &files_only), t("-budget", &files_only)), (Tri::No, Tri::Yes), "no text: no word");
    // AND: another clause's no settles it, a yes doesn't.
    assert_eq!(t("budget is:read", &cut), Tri::No);
    assert_eq!(t("-budget is:read", &files_only), Tri::No);
    assert_eq!(t("-budget is:unread", &files_only), Tri::Yes);
    assert_eq!(t("budget is:unread", &cut), Tri::Unknown);
    assert_eq!(t("storyboard budget", &cut), Tri::Unknown);
    assert_eq!(t("storyboard", &cut), Tri::Yes, "found is found");
    assert_eq!(t("-storyboard", &cut), Tri::No);
    // A word the summary has needs no text.
    assert_eq!(t("kickoff -zoe", &cut), Tri::No);
    assert_eq!(t("kickoff", &files_only), Tri::Yes);
    // Names: cut short, a name may be missing; no text says nothing about names.
    assert_eq!(t("attachment:report", &cut), Tri::Unknown);
    assert_eq!((t("attachment:scan", &files_only), t("attachment:report", &files_only)), (Tri::Yes, Tri::No));
    assert_eq!(indexed(false, false), Tri::No, "read whole: text or none");
    assert_eq!(indexed(false, true), Tri::Unknown);
}

/// Plain words the index found are settled: the summary alone doesn't have them.
#[test]
fn the_index_settles_plain_words() {
    let query = Query::parse("storyboard review");
    assert!(query.needs_text());
    let m = Summary { subject: "Weekly".into(), ..Default::default() };
    assert_eq!(eval(&query, &m, &Found), Tri::Yes, "the index found both words");
    assert_eq!(eval(&query, &m, &""), Tri::No, "without it, the words aren't in the summary");
    assert_eq!(eval(&Query::parse("\"storyboard review\""), &m, &Found), Tri::Unknown, "a phrase is checked in the text");
    for needs in ["\"storyboard review\"", "-budget storyboard", "body:storyboard", "zoe@studio.example", "attachment:plan"] {
        assert!(Query::parse(needs).needs_text(), "{needs}");
    }
    for not in ["from:zoe", "is:unread larger:1MB", "subject:weekly", "received:2024 to:ann"] {
        assert!(!Query::parse(not).needs_text(), "{not}");
    }
}

/// The words asked of the text, folded, with where and whether they must be missing.
#[test]
fn text_words_are_folded_and_placed() {
    let words = Query::parse("Résumé -body:draft attachment:\"Q3 plan\" from:ana").text_words();
    assert_eq!(
        words,
        [
            (TextField::Body, "resume".to_string(), false),
            (TextField::Names, "resume".to_string(), false),
            (TextField::Body, "draft".to_string(), true),
            (TextField::Names, "q3".to_string(), false),
            (TextField::Names, "plan".to_string(), false),
        ]
    );
}

/// The phrases asked of the text, each where it's looked for, with its folded words (a negated
/// one too); one of no words isn't one, and one only of the summary isn't asked of the text.
#[test]
fn text_phrases_are_folded_and_placed() {
    let phrases = Query::parse("\"Thank Yöu\" attachment:\"Q3 plan\" -\"x y\" \"@\" subject:\"a b\"").text_phrases();
    let p = |f, ws: &[&str]| (f, ws.iter().map(|w| w.to_string()).collect::<Vec<_>>());
    assert_eq!(
        phrases,
        [
            p(TextField::Body, &["thank", "you"]),
            p(TextField::Names, &["thank", "you"]),
            p(TextField::Names, &["q3", "plan"]),
            p(TextField::Body, &["x", "y"]),
            p(TextField::Names, &["x", "y"]),
        ]
    );
}

/// A text's placed words are its index words, each at the place of the word it is or is a part
/// of among the words a phrase reads; a word too long to index keeps only its place.
#[test]
fn placed_words_are_the_index_words_in_place() {
    let text = format!("Résumé: see site.word now, 東京 {} l'avion end", "x".repeat(50));
    let placed: Vec<Placed<'_>> = placed_tokens(&text).collect();
    let words: Vec<String> = placed
        .iter()
        .filter_map(|p| match p {
            Placed::Word(_, w) => Some(w.to_string()),
            Placed::Part(_, w) => Some(w.clone()),
            Placed::Long(_) => None,
        })
        .collect();
    // The text's words, each followed by its parts, those too long left out.
    let fits = |w: &String| w.chars().count() <= MAX_TOKEN_CHARS;
    let indexed: Vec<String> =
        fold_all(&text).split(' ').flat_map(|w| std::iter::once(w.to_string()).chain(parts(w).map(String::from))).filter(fits).collect();
    assert_eq!(words, indexed);
    let all: Vec<String> = fold_all(&text).split(' ').map(String::from).collect();
    let mut at = 0;
    for p in &placed {
        match p {
            Placed::Word(i, w) => {
                assert_eq!((*i, all.get(*i as usize)), (at, Some(&w.to_string())));
                at += 1;
            }
            Placed::Long(i) => {
                assert!(*i == at && all[*i as usize].len() == 50);
                at += 1;
            }
            Placed::Part(i, w) => assert!(*i + 1 == at && all[*i as usize].contains(w.as_str())),
        }
    }
    assert_eq!(at as usize, all.len());
}

/// An address is split into the words the index holds of it, and found in a summary as written.
#[test]
fn addresses_narrow_by_the_words_the_index_holds() {
    assert_eq!(Query::parse("from:zoe@studio.example").clauses[0].term, Term::Words(Field::From, vec!["zoe".into(), "studio.example".into()]));
    let m = sample();
    assert!(q("from:zoe@studio.example", &m));
    assert!(q("from:dio.example", &m) && q("to:udio.example", &m), "inside the address as written");
    assert!(!q("from:dio.exampel", &m));
    assert_eq!(eval(&Query::parse("someone@else.example"), &m, &"budget from <someone@else.example>"), Tri::Yes);
}

#[test]
fn categories_asked_by_keyword() {
    let k = |v: &str| (v == "Work" || v == "To do").then(|| if v == "Work" { "$label2".to_string() } else { "$label4".to_string() });
    assert_eq!(Query::with_keywords("category:Work  -tag:\"To do\" plan", k), "keyword:$label2 -keyword:$label4 plan");
    assert_eq!(Query::with_keywords("from:ana  category:Other", k), "from:ana  category:Other");
    // What gives no keyword atom is left as typed.
    assert_eq!(Query::with_keywords("category:x", |_| Some("two words".into())), "category:x");
    assert_eq!(Query::with_keywords("category: Work", k), "keyword:$label2");
    let q = Query::parse(&Query::with_keywords("-category:Work", k));
    assert_eq!(q.clauses.first().map(|c| (&c.term, c.negated)), Some((&Term::Keyword("$label2".into()), true)));
}

/// Folding: accents go both ways, letters are spelled out, other scripts stay as they are.
#[test]
fn folding_reads_accents_and_letters() {
    let f = |w: &str| fold_word(w).into_owned();
    assert_eq!((f("é"), f("É"), f("e")), ("e".into(), "e".into(), "e".into()));
    assert_eq!((f("Straße"), f("STRASSE")), ("strasse".into(), "strasse".into()));
    assert_eq!((f("Æsir"), f("Øresund"), f("łódź"), f("Œuvre")), ("aesir".into(), "oresund".into(), "lodz".into(), "oeuvre".into()));
    assert_eq!((f("ıstanbul"), f("İstanbul"), f("ISTANBUL")), ("istanbul".into(), "istanbul".into(), "istanbul".into()));
    assert_eq!((f("Άθήνα"), f("ΑΘΗΝΑ"), f("λόγος"), f("ΛΟΓΟΣ")), ("αθηνα".into(), "αθηνα".into(), "λογοσ".into(), "λογοσ".into()));
    assert_eq!((f("ёлка"), f("йод")), ("елка".into(), "йод".into()), "ё folds, й stays");
    assert_eq!(f("Ｒｅｐｏｒｔ２０２４"), "report2024", "fullwidth letters and digits");
    assert_eq!(f("Re\u{301}sume\u{301}"), "resume", "accents written apart (NFD)");
    // Bengali and CJK pass through unchanged.
    assert_eq!((f("বাংলা"), f("東京")), ("বাংলা".into(), "東京".into()));
    assert!(matches!(fold_word("plain"), std::borrow::Cow::Borrowed(_)), "lower-case ASCII isn't copied");
    // Through the query: both ways round.
    let mut m = sample();
    m.subject = "Résumé für Zoë".into();
    assert!(q("resume", &m) && q("RÉSUMÉ", &m) && q("fur zoe", &m) && q("subject:\"resume fur\"", &m));
    m.subject = "resume".into();
    assert!(q("résumé", &m), "an accent typed finds the word written without");
    assert_eq!(tokens("a\u{301}bc ").collect::<Vec<_>>(), ["abc"]);
    assert_eq!(tokens("Grüße, Ana! 東京").collect::<Vec<_>>(), ["grusse", "ana", "東", "京"]);
    assert_eq!(tokens(&"x".repeat(41)).count(), 0, "base64 debris isn't a word");
}

fn berlin(now: i64) -> Clock {
    Clock::new(now, 3600).in_zone(Zone::named("Europe/Berlin"))
}

fn range(q: &str, clock: &Clock) -> Option<(i64, i64)> {
    let mut query = Query::parse(q);
    query.resolve(clock);
    match query.clauses.first().map(|c| &c.term) {
        Some(Term::Date(spec)) => spec.range,
        _ => None,
    }
}

/// UTC seconds of a local Berlin wall-clock time.
fn local(y: i64, m: u32, d: u32, clock: &Clock) -> i64 {
    clock.midnight(crate::dates::days_from_civil(y, m, d))
}

/// What a server is asked for (issue #179): where every date named holds, a day wider each side;
/// nothing when no date is named, or only one left out.
#[test]
fn a_server_is_asked_for_the_period_a_day_wider() {
    const DAY: i64 = 86_400;
    let c = berlin(1_718_000_000);
    let asked = |s: &str| Query::parse(s).server_period(&c);
    assert_eq!(asked("before:2024-03-01"), Some((None, Some(local(2024, 3, 1, &c) + DAY))));
    assert_eq!(asked("after:2024-03-01 budget"), Some((Some(local(2024, 3, 1, &c) - DAY), None)));
    assert_eq!(asked("received:2024 before:2024-03-01"), Some((Some(local(2024, 1, 1, &c) - DAY), Some(local(2024, 3, 1, &c) + DAY))), "both hold");
    assert_eq!(asked("budget"), None);
    assert_eq!(asked("-before:2024-03-01"), None, "left out: not asked");
}

/// Issue #444: a week asked of a server takes in the week from any first day, the worker asking
/// not knowing the one chosen (Saturday's mail is this week from Saturday, two days before
/// Monday's); the search here keeps to the one chosen.
#[test]
fn a_server_is_asked_for_a_week_from_any_first_day() {
    const DAY: i64 = 86_400;
    let c = berlin(1_718_000_000); // Monday 10 June 2024
    let Some((Some(from), Some(to))) = Query::parse("received:thisweek").server_period(&c) else { panic!("a period") };
    // From Tuesday 4 June (weeks from Tuesday) to Monday 17 June (weeks from Monday), a day wider.
    assert_eq!((from, to), (local(2024, 6, 4, &c) - DAY, local(2024, 6, 17, &c) + DAY));
    assert_eq!(range("received:thisweek", &c.weeks_from(5)).map(|w| w.0), Some(local(2024, 6, 8, &c)), "from Saturday 8 June");
}

/// `received:2024` is the year in the user's zone: from its first local midnight to the next
/// year's.
#[test]
fn received_is_a_period_in_the_local_zone() {
    let c = berlin(1_718_000_000); // June 2024
    assert_eq!(range("received:2024", &c), Some((1_704_063_600, 1_735_686_000)), "2024-01-01 00:00 and 2025-01-01 00:00, CET");
    assert_eq!(range("received:2024-03", &c), Some((local(2024, 3, 1, &c), local(2024, 4, 1, &c))));
    assert_eq!(range("sent:2024/03/15", &c), Some((local(2024, 3, 15, &c), local(2024, 3, 16, &c))));
    assert_eq!(range("date:20240315", &c), range("received:2024-03-15", &c));
    // Summer time starts on 31 March 2024: that day is 23 hours long.
    let (start, end) = range("received:2024-03-31", &c).unwrap_or_default();
    assert_eq!(end - start, 23 * 3600);
    let (start, end) = range("received:2024-10-27", &c).unwrap_or_default();
    assert_eq!(end - start, 25 * 3600, "and it ends on 27 October");
    assert_eq!(start, 1_729_980_000, "midnight there is still summer time (UTC+2)");
    // Ranges, comparisons, after and before.
    assert_eq!(range("received:2024-01-01..2024-03-31", &c), Some((local(2024, 1, 1, &c), local(2024, 4, 1, &c))));
    assert_eq!(range("received:2024-03..", &c), Some((local(2024, 3, 1, &c), i64::MAX)));
    assert_eq!(range("received:..2024", &c), Some((i64::MIN, local(2025, 1, 1, &c))));
    assert_eq!(range("received:>=2024-03-01", &c), Some((local(2024, 3, 1, &c), i64::MAX)));
    assert_eq!(range("received:>2024-03", &c), Some((local(2024, 4, 1, &c), i64::MAX)));
    assert_eq!(range("received:<2024-03-01", &c), Some((i64::MIN, local(2024, 3, 1, &c))));
    assert_eq!(range("received:<=2024-03", &c), Some((i64::MIN, local(2024, 4, 1, &c))));
    assert_eq!(range("after:2024-03-01", &c), Some((local(2024, 3, 1, &c), i64::MAX)));
    assert_eq!(range("before:2024-03-01", &c), Some((i64::MIN, local(2024, 3, 1, &c))));
    // Matching: inside, at the ends, turned round.
    let mut m = sample();
    let check = |s: &str, m: &Summary| {
        let mut query = Query::parse(s);
        query.resolve(&c);
        eval(&query, m, &"")
    };
    m.date = local(2024, 1, 1, &c);
    assert_eq!((check("received:2024", &m), check("received:2023", &m), check("-received:2024", &m)), (Tri::Yes, Tri::No, Tri::No));
    m.date = local(2025, 1, 1, &c) - 1;
    assert_eq!((check("received:2024", &m), check("before:2025", &m), check("after:2025", &m)), (Tri::Yes, Tri::Yes, Tri::No));
    assert_eq!(eval(&Query::parse("received:2024"), &m, &""), Tri::Unknown, "not placed in a zone yet: can't tell");
    // Sent late in 2023, it came in 2024: `received:` (and after/before) go by when it came,
    // `sent:` and `date:` by its Date:.
    m.date = local(2024, 1, 1, &c) - 3600;
    m.received = local(2024, 1, 1, &c) + 3600;
    assert_eq!((check("received:2024", &m), check("after:2024", &m), check("before:2024", &m)), (Tri::Yes, Tri::Yes, Tri::No));
    assert_eq!((check("sent:2024", &m), check("sent:2023", &m), check("date:2023", &m)), (Tri::No, Tri::Yes, Tri::Yes));
    assert!(!Query::parse("received:2024").needs_text());
}

/// `last week` is Monday to Monday, whether today is a Monday or a Sunday.
#[test]
fn weeks_months_and_days_from_today() {
    let monday = berlin(1_718_013_600); // Monday 2024-06-10 12:00 CEST
    let sunday = berlin(1_718_532_000); // Sunday 2024-06-16 12:00 CEST
    for c in [monday, sunday] {
        assert_eq!(range("received:\"last week\"", &c), Some((local(2024, 6, 3, &c), local(2024, 6, 10, &c))));
        assert_eq!(range("received:lastweek", &c), range("received:last-week", &c));
        assert_eq!(range("received:thisweek", &c), Some((local(2024, 6, 10, &c), local(2024, 6, 17, &c))));
        assert_eq!(range("received:lastmonth", &c), Some((local(2024, 5, 1, &c), local(2024, 6, 1, &c))));
        assert_eq!(range("received:thisyear", &c), range("received:2024", &c));
        assert_eq!(range("received:lastyear", &c), range("received:2023", &c));
    }
    assert_eq!(range("received:today", &monday), Some((local(2024, 6, 10, &monday), local(2024, 6, 11, &monday))));
    assert_eq!(range("received: yesterday", &sunday), Some((local(2024, 6, 15, &sunday), local(2024, 6, 16, &sunday))));
    let january = berlin(1_704_200_000); // 2024-01-02
    assert_eq!(range("received:lastmonth", &january), range("received:2023-12", &january));
    // Weeks from Sunday (issue #444): Sunday the 16th starts this week, the 9th last week.
    let c = sunday.weeks_from(6);
    assert_eq!(range("received:thisweek", &c), Some((local(2024, 6, 16, &c), local(2024, 6, 23, &c))));
    assert_eq!(range("received:lastweek", &c), Some((local(2024, 6, 9, &c), local(2024, 6, 16, &c))));
}

/// A date that isn't one is left out and said, never searched as words.
#[test]
fn junk_dates_are_problems() {
    for junk in [
        "received:2024-13",
        "received:2024-02-30",
        "received:99999999999",
        "received:..",
        "received:>",
        "received:1969",
        "received:yesterdays",
        "after:2024-00-10",
        "before:>=2024",
        "received:2024-01-01..2024-99",
        "received:24",
    ] {
        let query = Query::parse(junk);
        assert!(query.clauses.is_empty(), "{junk}: {:?}", query.clauses);
        assert_eq!(query.problems, [Problem::Date(junk.to_string())], "{junk}");
    }
    let query = Query::parse("budget -received:2024-13 from:ana");
    assert_eq!(
        (query.clauses.len(), query.problems, Query::parse("received:2024").problems),
        (2, vec![Problem::Date("received:2024-13".into())], vec![])
    );
    // A value not meant as a date is still the words typed (the problem said all the same):
    // these weren't fields before, and prose after them was searched whole.
    for (typed, words) in [
        ("budget before: launch", vec!["budget", "before", "launch"]),
        ("meeting date: friday", vec!["meeting", "date", "friday"]),
        ("sent: from the phone", vec!["sent", "from", "the", "phone"]),
        ("after:party", vec!["after", "party"]),
        ("received:soon", vec!["received", "soon"]),
    ] {
        let query = Query::parse(typed);
        let found: Vec<String> = query
            .clauses
            .iter()
            .flat_map(|c| match &c.term {
                Term::Words(Field::Any, ws) => ws.clone(),
                other => panic!("{typed}: {other:?}"),
            })
            .collect();
        assert_eq!((found, query.problems.len()), (words.iter().map(|w| w.to_string()).collect(), 1), "{typed}");
    }
    let mut m = sample();
    m.subject = "After party photos".into();
    assert!(q("after:party", &m));
    // Leap days are days.
    assert!(Query::parse("received:2024-02-29").problems.is_empty() && !Query::parse("received:2023-02-29").problems.is_empty());
    assert!(dates::is_day("2024-03-15") && dates::is_day("2024/3/5") && !dates::is_day("2024-03") && !dates::is_day("today"));
    // Clocks at the ends of time place them without a crash.
    for now in [i64::MIN, -1, 0, i64::MAX] {
        for q in ["received:today", "received:lastmonth", "received:lastyear", "received:2024", "before:thisweek"] {
            let _ = range(q, &Clock::new(now, 14 * 3600));
            let _ = range(q, &berlin(now));
        }
    }
}

/// A size or a yes or no that isn't one is left out, and said: the search found more than was
/// asked, and nothing told why. So is what's past the most terms a search takes, or the most a
/// list does.
#[test]
fn terms_left_out_are_said() {
    let query = Query::parse("budget larger:abc -isread:x hasattachments:maybe isflagged:yes smaller:2MB");
    assert_eq!(query.clauses.len(), 3, "{:?}", query.clauses);
    assert_eq!(
        query.problems,
        [Problem::Value("larger:abc".into()), Problem::Value("isread:x".into()), Problem::Value("hasattachments:maybe".into())]
    );
    let many: String = (0..70).map(|i| format!("w{i} ")).collect();
    let query = Query::parse(&many);
    assert_eq!((query.clauses.len(), query.problems), (64, vec![Problem::TooLong]));
    let senders: Vec<String> = (0..60).map(|i| format!("p{i}")).collect();
    let query = Query::parse(&format!("from:{} to:{}", senders.join(","), senders.join(",")));
    assert_eq!(query.problems, [Problem::TooLong], "said once");
    assert!(Query::parse(&format!("from:{}", senders[..50].join(","))).problems.is_empty());
    assert!(Query::parse(&"w ".repeat(64)).problems.is_empty());
}

/// A word that folds to nothing (a combining mark alone, which Unicode counts a word) asks the
/// index for nothing: as an empty prefix it offered every message, and matched them all.
#[test]
fn a_word_folding_to_nothing_is_no_word() {
    for typed in ["\u{345}", "\u{301}\u{345}", "body:\u{345}", "from:\u{345},\u{301}"] {
        let query = Query::parse(typed);
        assert_eq!(query.text_words(), [], "{typed}: no word, not an empty one");
        let m = Summary { subject: "x".into(), ..Default::default() };
        assert_ne!(eval(&query, &m, &"anything"), Tri::Yes, "{typed}");
    }
    // Beside other words it's no word at all: they alone narrow and decide.
    let query = Query::parse("beta \u{345}");
    assert_eq!(query.text_words(), [(TextField::Body, "beta".to_string(), false), (TextField::Names, "beta".to_string(), false)]);
    let m = Summary { subject: "Beta\u{345} notes".into(), ..Default::default() };
    assert_eq!(eval(&Query::parse("beta\u{345}"), &m, &""), Tri::Yes);
}

/// UAX #29 keeps "site.word" one word: its parts are indexed and found too (`word` and `site`),
/// in a whole text and in a summary, and the whole as typed still finds it (the store's index:
/// its own tests). A phrase isn't found across the parts kept after a summary's words, and one
/// letter isn't a part.
#[test]
fn the_parts_of_a_dotted_word_are_words() {
    let words: Vec<String> = placed_tokens("See xx.word and l'avion, snake_case. Don't")
        .filter_map(|p| match p {
            Placed::Word(_, w) => Some(w.into_owned()),
            Placed::Part(_, w) => Some(w),
            Placed::Long(_) => None,
        })
        .collect();
    for w in ["xx", "word", "xx.word", "avion", "l'avion", "snake", "case", "snake_case", "don't"] {
        assert!(words.iter().any(|x| x == w), "{w} in {words:?}");
    }
    assert!(!words.iter().any(|x| x == "l" || x == "t"), "{words:?}");
    assert_eq!(parts("plain").count(), 0);
    let m = sample();
    let doc = IndexDoc { text: "Report at site.word today".into(), has_text: true, ..Default::default() };
    let t = |q: &str| eval(&Query::parse(q), &m, &doc);
    assert_eq!((t("word"), t("site"), t("site.word"), t("-word")), (Tri::Yes, Tri::Yes, Tri::Yes, Tri::No));
    let mut subject = sample();
    subject.subject = "Notes on xx.word today".into();
    let st = SummaryText::of(&subject);
    let empty = IndexDoc { has_text: true, ..Default::default() };
    let s = |q: &str| Query::parse(q).eval(&Doc { summary: &subject, summary_text: &st, awaiting: false, files: None, text: &empty });
    assert_eq!((s("subject:word"), s("subject:xx.word"), s("\"xx.word today\"")), (Tri::Yes, Tri::Yes, Tri::Yes));
    assert_eq!(s("\"today xx\""), Tri::No, "not across the parts");
}

/// A text folded once and kept says of a phrase what the text itself says, whatever is asked:
/// the folded form is what a search checks again without reading the text.
#[test]
fn a_text_folded_once_says_what_it_says() {
    let text = "Thank you for the UPDATE, Zürich team.\nThe q3 Plan.pdf is at site.word; 東京 next 10,000 times";
    let folded = fold_all(text);
    for phrase in [
        "thank you",
        "you for the update",
        "zurich team",
        "team the",
        "q3 plan",
        "q3 pl",
        "site.word",
        "site word",
        "東京 next",
        "10,000 times",
        "you the",
        "updat",
    ] {
        let words: Vec<String> = tokens(phrase).map(|w| w.into_owned()).collect();
        assert_eq!(folded_has_phrase(&folded, &words), text.phrase(TextField::Body, &words, phrase) == Tri::Yes, "{phrase}");
    }
}

/// A phrase found where an earlier match of it overlaps the one that starts a word: "the the" in
/// "you.the the the" (the first match starts inside "you.the"), and a word that overlaps itself.
#[test]
fn a_phrase_is_found_past_an_overlapping_match() {
    let words = |p: &str| -> Vec<String> { tokens(p).map(|w| w.into_owned()).collect() };
    assert_eq!("thank you.the the the".phrase(TextField::Body, &words("the the"), "the the"), Tri::Yes);
    assert_eq!("you.the the".phrase(TextField::Body, &words("the the"), "the the"), Tri::No);
    assert_eq!("baa aa".word(TextField::Body, "aa"), Tri::Yes);
    assert_eq!("b.aaa".phrase(TextField::Body, &words("aa"), "aa"), Tri::No);
    assert_eq!("東京.東京 東京".phrase(TextField::Body, &words("東京 東京"), "東京 東京"), Tri::Yes);
}
