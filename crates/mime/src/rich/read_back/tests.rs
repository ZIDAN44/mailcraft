use proptest::prelude::*;

use super::*;

/// Whether two texts read and look the same (their palettes may be laid out differently; of a
/// picture, the picture alone is written, and MailCraft's own size is none).
fn same((a, sa): &(String, Styles), (b, sb): &(String, Styles)) -> bool {
    let look = |s: Style| {
        if s.picture.is_some() {
            Style { picture: s.picture, picture_width: s.picture_width, ..Default::default() }
        } else {
            Style { size: s.size.filter(|z| *z != DEFAULT_SIZE), ..s }
        }
    };
    a == b && sa.paras == sb.paras && (0..a.chars().count()).all(|i| look(sa.style(i)) == look(sb.style(i)))
}

fn para() -> impl Strategy<Value = Para> {
    let list = prop_oneof![3 => Just(List::None), 2 => Just(List::Bullet), 2 => Just(List::Number)];
    let align = prop_oneof![3 => Just(Align::Left), 1 => Just(Align::Center), 1 => Just(Align::Right)];
    (list, 0..=MAX_INDENT, align, any::<bool>()).prop_map(|(list, indent, align, quote)| Para { list, indent, align, quote, rule: false })
}

fn style() -> impl Strategy<Value = Style> {
    let color = || proptest::option::of(any::<[u8; 3]>());
    let link =
        prop_oneof![3 => Just(None), 1 => Just(Some("https://a.example/?a=1&b=2".to_string())), 1 => Just(Some("mailto:ann@x.example".to_string()))];
    let font = prop_oneof![3 => Just(None), 1 => Just(Some("Courier New".to_string())), 1 => Just(Some("Aptos".to_string()))];
    let size = prop_oneof![3 => Just(None), 2 => proptest::sample::select(&SIZES[..]).prop_map(Some)];
    (any::<[bool; 5]>(), size, font, color(), color(), link).prop_map(
        |([bold, italic, underline, strike, mono], size, font, color, highlight, link)| Style {
            bold,
            italic,
            underline,
            strike,
            mono,
            size,
            font,
            color,
            highlight,
            link,
            ..Default::default()
        },
    )
}

/// A message's lines, each in runs of one look, and how each is laid out.
pub(in crate::rich) fn message() -> impl Strategy<Value = (String, Styles)> {
    let run = ("[a-c <>&;\"'\t\u{a0}é•1.-]{0,8}", style());
    let line = (para(), proptest::collection::vec(run, 0..4), any::<bool>(), proptest::bool::weighted(0.1));
    proptest::collection::vec(line, 1..8).prop_map(|lines| {
        let (mut text, mut looks, mut paras) = (String::new(), Vec::new(), Vec::new());
        for (n, (para, runs, picture, rule)) in lines.into_iter().enumerate() {
            if n > 0 {
                text.push('\n');
                looks.push(Style::default());
            }
            // A rule has no words, and of how it's laid out only its list is written.
            if rule {
                let indent = if para.list == List::None { 0 } else { para.indent };
                paras.push(Para { rule, indent, align: Align::Left, ..para });
                continue;
            }
            for (words, look) in runs {
                looks.extend(words.chars().map(|_| look.clone()));
                text.push_str(&words);
            }
            if picture {
                text.push(PICTURE);
                looks.push(Style { picture: Some("p1@x".into()), picture_width: Some(240), ..Default::default() });
            }
            paras.push(para);
        }
        let mut styles = Styles::plain(&text);
        styles.chars = looks.into_iter().map(|s| styles.intern(s)).collect();
        styles.paras = paras;
        (text, styles)
    })
}

proptest! {
    /// Whatever is written comes back as it was: written again it's the same HTML, and read again
    /// the same text and styles. As it was written too, but that the message's own typeface and
    /// size are said on each word.
    #[test]
    fn what_is_written_reads_back((text, styles) in message(), font in proptest::option::of(Just("Georgia")), size in proptest::option::of(Just(14u8))) {
        let html = to_html_in(&text, &styles, font, size);
        let back = read_back(&html).expect("MailCraft's own");
        prop_assert_eq!(&back.0, &text);
        prop_assert_eq!(&back.1.paras, &styles.paras);
        prop_assert_eq!(&to_html_in(&back.0, &back.1, font, size), &html);
        // Saved again as a draft opened again is, with no font of its own, it's the same again.
        let again = read_back(&to_html(&back.0, &back.1)).expect("MailCraft's own");
        prop_assert!(same(&again, &back), "{:?}\n{:?}", again, back);
        // Through a server that ends lines as mail does.
        let sent = html.replace('\n', "\r\n");
        prop_assert!(read_back(&sent).is_some_and(|b| same(&b, &back)));
    }

    /// Mail is anyone's: any change to it is read, or not, without a fault.
    #[test]
    fn any_piece_is_harmless((text, styles) in message(), from in 0usize..600, len in 0usize..40, put in "[<>/&;\"'a-z= -]{0,12}") {
        let mut html = to_html(&text, &styles);
        let (from, to) = (from.min(html.len()), (from + len).min(html.len()));
        if html.is_char_boundary(from) && html.is_char_boundary(to) {
            html.replace_range(from..to, &put);
        }
        if let Some((text, styles)) = read_back(&html) {
            prop_assert_eq!(styles.chars.len(), text.chars().count());
            prop_assert_eq!(styles.paras.len(), text.split('\n').count());
        }
    }
}

/// Two spaces, one at the start and a tab show as written to who gets them, in any mail program: as
/// HTML shows them, two are one. A space at a line's end, as after "-- ", stays a space.
#[test]
fn spaces_show_as_written() {
    let text = "a  b   c\n d\te\n-- \n\u{a0}f";
    let mut s = Styles::plain(text);
    s.restyle(text, 2..3, |x| Style { bold: true, ..x.clone() });
    let html = to_html(text, &s);
    for line in [
        "<div>a&nbsp;<b> </b>b&nbsp;&nbsp; c</div>",
        "<div>&nbsp;d<span style=\"white-space:pre\">\t</span>e</div>",
        "<div>-- </div>",
        "<div><span style=\"white-space:pre\">\u{a0}</span>f</div>",
    ] {
        assert!(html.contains(line), "{line} in {html}");
    }
    let said: Vec<String> = crate::html_to_rich(&html).iter().map(|l| l.iter().map(|s| s.text.as_str()).collect::<String>()).collect();
    let shown = |l: &str| l.replace('\u{a0}', " ");
    assert_eq!(shown(&said[0]), "a  b   c", "{said:?}");
    assert!(shown(&said[1]).starts_with(" d") && said[1].ends_with('e') && said[1].chars().count() >= 4, "{said:?}");
    assert_eq!(read_back(&html).unwrap().0, text);
}

/// A rule, and a word's look in a message with a font of its own.
#[test]
fn rules_and_the_messages_own_font_come_back() {
    let text = "Hi\n\nFrom: Zoe";
    let mut s = Styles::plain(text);
    s.paras[1].rule = true;
    let (t, back) = read_back(&to_html(text, &s)).unwrap();
    assert_eq!((t.as_str(), &back.paras), (text, &s.paras));
    assert!(same(&(t, back), &(text.into(), s.clone())), "MailCraft's own font isn't said on a word");
    let (_, back) = read_back(&to_html_in(text, &s, Some("Georgia"), Some(14))).unwrap();
    assert_eq!((back.style(0).font.as_deref(), back.style(0).size), (Some("Georgia"), Some(14)));
}

/// What says how a word looks is read as the reader of received mail reads it: a draft opened again
/// looks as it did, whichever reads it.
#[test]
fn words_look_as_the_other_reader_has_them() {
    let text = "bold both small red link";
    let mut s = Styles::plain(text);
    s.restyle(text, 0..4, |x| Style { bold: true, underline: true, ..x.clone() });
    s.restyle(text, 5..9, |x| Style { italic: true, highlight: Some([255, 255, 0]), ..x.clone() });
    s.restyle(text, 10..15, |x| Style { size: Some(8), font: Some("Tahoma".into()), ..x.clone() });
    s.restyle(text, 16..19, |x| Style { color: Some([200, 0, 0]), ..x.clone() });
    s.restyle(text, 20..24, |x| Style { link: Some("https://a.example/".into()), ..x.clone() });
    let html = to_html_in(text, &s, Some("Georgia"), Some(14));
    let (one, other) = (read_back(&html).unwrap(), from_written(&crate::written_rich(&html)));
    assert_eq!(one.0, other.0);
    for (i, _) in text.char_indices().filter(|(_, c)| *c != ' ') {
        // (Which reads no underline, and has a link's colour said on it; struck words had a mark
        // after each letter in it, and the space beside a word that looks its own, no look.)
        let look = |s: &Styles| Style { underline: false, color: s.style(i).color.filter(|_| i < 20), ..s.style(i) };
        assert_eq!(look(&one.1), look(&other.1), "{i}");
    }
}

/// A server's page around it (Exchange writes one), its typefaces' quotes and no-break spaces as
/// it writes them, leave it MailCraft's.
#[test]
fn a_servers_page_around_it_is_read_past() {
    let text = "one  two\n10\u{a0}000 three";
    let mut s = Styles::plain(text);
    s.paras[0].list = List::Bullet;
    s.paras[1].align = Align::Right;
    let html = to_html(text, &s).replace('\u{a0}', "&nbsp;").replace("'Segoe UI'", "&quot;Segoe UI&quot;");
    let page = format!(
        "<html><head>\r\n<meta http-equiv=\"Content-Type\" content=\"text/html; charset=utf-8\"></head><body>\r\n{html}</body>\r\n</html>\r\n"
    );
    let (t, back) = read_back(&page).expect("MailCraft's still");
    assert_eq!((t.as_str(), &back.paras), (text, &s.paras));
}

/// Anything MailCraft doesn't write is for the reader of received mail, all of it.
#[test]
fn another_programs_html_is_not_read() {
    let ours = to_html("Hi", &Styles::plain("Hi"));
    assert!(read_back(&ours).is_some());
    let div = "<div>Hi</div>";
    for (what, theirs) in [
        ("nothing", String::new()),
        ("a paragraph alone", div.to_string()),
        ("a word after it", format!("{ours}Sent from my phone")),
        ("a part after it", format!("{ours}{div}")),
        ("two of them", format!("{ours}{ours}")),
        ("cut short", ours.replace("</div>\n</div>", "</div>")),
        ("another font", ours.replace("Aptos, ", "Verdana, ")),
        ("a colour on it all", ours.replace("11pt\"", "11pt; color: red\"")),
        ("a table", ours.replace(div, "<table><tr><td>Hi</td></tr></table>")),
        ("a heading", ours.replace(div, "<h1>Hi</h1>")),
        ("a class", ours.replace("<div>", "<div class=\"x\">")),
        ("a quote's name", ours.replace(div, &format!("<blockquote class=\"{}\" id=\"x\">{div}</blockquote>", cited::CITE_CLASS))),
        ("hidden words", ours.replace("<div>", "<div style=\"display:none\">")),
        ("a line in a line", ours.replace("Hi", "Hi<br>there")),
        ("a script", ours.replace("Hi", "<script>x</script>")),
        ("a comment", ours.replace("Hi", "<!-- x -->Hi")),
        ("a link that runs", ours.replace("Hi", "<a href=\"javascript:x\">Hi</a>")),
        ("a picture of a file's", ours.replace("Hi", "<img src=\"file:///x.png\">")),
        ("another character", ours.replace("Hi", "caf&eacute;")),
        ("an item in no list", ours.replace(div, "<li>Hi</li>")),
        ("marks that cross", ours.replace("Hi", "<b><i>Hi</b></i>")),
        ("a word's style", ours.replace("Hi", "<b style=\"color:red\">Hi</b>")),
        ("a link's style", ours.replace("Hi", "<a href=\"https://a.example/\" style=\"color:red\">Hi</a>")),
        ("another indent", ours.replace("<div>", "<div style=\"margin-left:40px\">")),
    ] {
        assert_ne!(theirs, ours, "{what}");
        assert!(read_back(&theirs).is_none(), "{what}: {theirs}");
    }
}

/// A long message is read in time that grows as it does: every word a colour of its own.
#[test]
fn a_long_message_is_read_at_once() {
    let words = |n: u32| {
        let word = |i: u32| format!("<div><span style=\"color:{}\">x</span></div>\n", crate::css::hex([(i >> 16) as u8, (i >> 8) as u8, i as u8]));
        written::open(None, None) + &(1..=n).map(word).collect::<String>() + "</div>\n"
    };
    let time = |html: &str| {
        let start = std::time::Instant::now();
        assert!(read_back(html).is_some());
        start.elapsed()
    };
    let (few, many) = (words(2_000), words(70_000));
    let ordinary = time(&few);
    let took = time(&many);
    assert!(took < ordinary * 35 * 8 + std::time::Duration::from_millis(200), "{took:?}, {ordinary:?} for a 35th of it");
}

/// A long link around thousands of marks isn't copied for each of them (a megabyte of it took ten
/// seconds); one as long as links get, in as many looks as a message has, is read.
#[test]
fn a_long_link_is_not_copied_without_end() {
    let html = |link: usize, marks: usize| {
        let link = format!("https://a.example/{}", "x".repeat(link));
        format!("{}<div><a href=\"{link}\">{}</a></div>\n</div>\n", written::open(None, None), "<b>a</b>x".repeat(marks))
    };
    assert!(read_back(&html(500_000, 50_000)).is_none());
    assert!(read_back(&html(4_000, 1_000)).is_some());
}

/// Copied, spaces in a row are spaces again, and a no-break one between words stays one.
#[test]
fn copied_text_has_its_spaces() {
    let html = to_html("one  two\n three 10\u{a0}000", &Styles::plain("one  two\n three 10\u{a0}000"));
    let shown: Vec<String> = crate::html_to_rich(&html).iter().map(|l| l.iter().map(|s| s.text.as_str()).collect()).collect();
    let shown = shown.join("\n");
    assert_eq!(super::spaces_typed(&shown), "one  two\n three 10\u{a0}000");
    assert_eq!(super::spaces_typed("plain  text"), "plain  text");
}
