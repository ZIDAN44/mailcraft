//! A web address written out in a message opens with a click, as in Outlook (it did nothing):
//! in plain and formatted mail, in either direction, in the reading pane and in a message's own
//! window; and the text is still selected and copied as one.

use egui::text::CCursor;

use super::*;

const SIZE: egui::Vec2 = egui::vec2(1280.0, 800.0);

fn message(kind: &str, body: &str) -> Vec<u8> {
    format!("From: Sam <sam@studio.example>\r\nSubject: Where\r\nContent-Type: text/{kind}; charset=utf-8\r\nContent-Transfer-Encoding: 8bit\r\n\r\n{body}\r\n")
        .into_bytes()
}

/// A message of `kind` open in the reading pane, and the pages opened from it.
fn opened(name: &str, kind: &str, body: &str) -> (MailApp, egui::Context, Opens) {
    let (mut a, _) = app(name);
    let opens = Opens::default();
    a.services = Box::new(opens.clone());
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    let key = with_raw(&mut a, 9981, &message(kind, body));
    a.run("list.open", json!({"key": key.to_id()}));
    for _ in 0..5 {
        frame(&ctx, &mut a, vec![]);
    }
    (a, ctx, opens)
}

/// Where the second letter of `what` is drawn, in the last text drawn that has it (a message's
/// own window is over the reading pane, and that after the list).
fn letter(ctx: &egui::Context, a: &mut MailApp, what: &str) -> egui::Pos2 {
    let out = sized_frame(ctx, a, SIZE, vec![]);
    let found = out.shapes.iter().rev().find_map(|s| {
        let egui::Shape::Text(t) = &s.shape else { return None };
        let text = t.galley.text();
        let at = text.get(..text.find(what)?)?.chars().count();
        let (from, to) = (t.galley.pos_from_cursor(CCursor::new(at + 1)), t.galley.pos_from_cursor(CCursor::new(at + 2)));
        Some(t.pos + from.center().lerp(to.center(), 0.5).to_vec2())
    });
    found.unwrap_or_else(|| panic!("{what} isn't drawn"))
}

fn click_on(ctx: &egui::Context, a: &mut MailApp, what: &str) {
    let at = letter(ctx, a, what);
    click(ctx, a, at);
    frame(ctx, a, vec![]);
}

fn pages(opens: &Opens) -> Vec<String> {
    std::mem::take(&mut *opens.0.lock().unwrap())
}

#[test]
fn an_address_written_out_opens_with_a_click() {
    let hebrew = "\u{5e9}\u{5dc}\u{5d5}\u{5dd}";
    let plan = "https://studio.example/plan";
    let cases = [
        ("plain", format!("Hello,\r\n\r\nThe plan: {plan}. Bye"), plan, plan),
        ("plain", "At www.studio.example today".to_string(), "www.", "http://www.studio.example"),
        ("plain", format!("{hebrew} {plan} {hebrew}\r\n{hebrew}"), plan, plan),
        ("html", format!("<p style=\"color:#000\">The plan: {plan}. Bye</p>"), plan, plan),
        // In two runs, from either.
        ("html", "<p>https://studio.example/<b>plan</b>, then</p>".to_string(), "https", plan),
        ("html", "<p>https://studio.example/<b>plan</b>, then</p>".to_string(), "plan", plan),
        ("html", format!("<p dir=rtl>{hebrew} {plan} {hebrew}</p>"), plan, plan),
        // A link in a right-to-left line showed as one, and opened nothing.
        ("html", format!("<p dir=rtl>{hebrew} <a href=\"{plan}\">here it is</a> {hebrew}</p>"), "here it is", plan),
    ];
    for (i, (kind, body, on, page)) in cases.iter().enumerate() {
        let (mut a, ctx, opens) = opened(&format!("written-link-{i}"), kind, body);
        click_on(&ctx, &mut a, on);
        assert_eq!(pages(&opens), [page.to_string()], "{body}");
        // Beside it, text is text.
        let beside = if body.contains(hebrew) { hebrew } else { "Bye" };
        if body.contains(beside) {
            click_on(&ctx, &mut a, beside);
            assert!(pages(&opens).is_empty(), "{body}");
        }
    }
}

/// With a search on (its hit cuts the address in pieces), and in the message's own window.
#[test]
fn an_address_opens_from_a_search_and_from_a_window() {
    let (mut a, ctx, opens) = opened("written-link-search", "plain", "The plan: https://studio.example/zebra today");
    a.run("search.run", json!({"query": "zebra"}));
    for _ in 0..200 {
        frame(&ctx, &mut a, vec![]);
    }
    let key = a.session.list.first().map(|m| m.key.clone()).expect("found");
    a.run("list.open", json!({"key": key.to_id()}));
    frame(&ctx, &mut a, vec![]);
    click_on(&ctx, &mut a, "zebra");
    assert_eq!(pages(&opens), ["https://studio.example/zebra"]);
    a.run("search.clear", json!({}));
    a.run("message.popOut", json!({"key": key.to_id()}));
    for _ in 0..10 {
        frame(&ctx, &mut a, vec![]);
    }
    assert_eq!(a.session.windows.len(), 1);
    a.session.reading = None;
    click_on(&ctx, &mut a, "https://studio");
    assert_eq!(pages(&opens), ["https://studio.example/zebra"]);
}

/// An address wrapped over rows, and cut between two of a long text's chunks, opens whole from
/// each part; it's one link to the keyboard and a screen reader.
#[test]
fn a_long_address_opens_whole_from_each_row() {
    let long = format!("https://studio.example/{}/end", "abcdefghi/".repeat(60));
    let (mut a, ctx, opens) = opened("written-link-rows", "plain", &format!("See {long} now"));
    for on in ["https", "/end"] {
        click_on(&ctx, &mut a, on);
        assert_eq!(pages(&opens), [long.as_str()], "{on}");
    }
    ctx.enable_accesskit();
    let links: Vec<_> = named(&ctx, &mut a, SIZE).into_iter().filter(|n| n.role == egui::accesskit::Role::Link && n.name() == Some(&long)).collect();
    assert_eq!(links.len(), 1);

    // The first chunk ends inside the address (narrow letters: it's all in view).
    let address = "https://studio.example/in-two-chunks";
    let before = format!("{} ", "i".repeat(crate::reading::CHUNK - 12));
    let body = format!("{before}{address} {}", "more words\r\n".repeat(2_000));
    let (mut a, ctx, opens) = opened("written-link-chunks", "plain", &body);
    for on in ["https://st", "chunks more"] {
        click_on(&ctx, &mut a, on);
        assert_eq!(pages(&opens), [address], "{on}");
    }
}

/// A drag from an address selects text and opens nothing; a right-click on one has the text's
/// menu; and a copy has the text as written.
#[test]
fn an_address_is_selected_and_copied_as_text() {
    let (mut a, ctx, opens) = opened("written-link-select", "plain", "One\r\n\r\n\r\nThe plan: https://studio.example/plan today\r\nBye now");
    let text = a.session.reading.as_ref().and_then(|r| r.parsed.as_ref()).map(|p| p.text.clone()).unwrap();
    let (from, to) = (letter(&ctx, &mut a, "studio.example/plan"), letter(&ctx, &mut a, "Bye now"));
    let press = |pos, pressed| Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    frame(&ctx, &mut a, vec![Event::PointerMoved(from)]);
    frame(&ctx, &mut a, vec![press(from, true)]);
    frame(&ctx, &mut a, vec![Event::PointerMoved(to)]);
    frame(&ctx, &mut a, vec![press(to, false)]);
    let got = copied(&ctx, &mut a, vec![Event::Copy]).expect("copied");
    assert!(got.contains("udio.example/plan today\nB"), "{got:?}");
    assert!(pages(&opens).is_empty(), "a drag opens nothing");
    click_at(&ctx, &mut a, from, egui::PointerButton::Secondary, Modifiers::NONE);
    frame(&ctx, &mut a, vec![]);
    assert!(drawn_strings(&ctx, &mut a, SIZE).iter().any(|t| t == "Select all"), "the text's menu");
    assert!(pages(&opens).is_empty(), "nor a right-click");
    frame(&ctx, &mut a, vec![key(Key::Escape, Modifiers::NONE)]);
    click_on(&ctx, &mut a, "Bye now");
    frame(&ctx, &mut a, vec![key(Key::A, Modifiers::COMMAND)]);
    assert_eq!(copied(&ctx, &mut a, vec![Event::Copy]).as_deref(), Some(text.as_str()));
}

/// Read on whatever it's on: a dark box in the light theme (the accent was hard to see there).
#[test]
fn an_address_on_a_dark_box_can_be_read() {
    let body = "<table bgcolor=\"#203050\"><tr><td style=\"color:#fff\">Visit www.studio.example today</td></tr></table>";
    let (mut a, ctx, _) = opened("written-link-box", "html", body);
    a.ui.dark = Some(false);
    frame(&ctx, &mut a, vec![]);
    let out = sized_frame(&ctx, &mut a, SIZE, vec![]);
    let color = out.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text() == "www.studio.example" => t.galley.job.sections.first().map(|s| s.format.color),
        _ => None,
    });
    let c = color.expect("the address is drawn");
    assert!(crate::theme::contrast([c.r(), c.g(), c.b()], [0x20, 0x30, 0x50]) >= 3.0, "{c:?}");
}

/// A mail address written out starts a message to it, all of it.
#[test]
fn a_mail_address_written_out_starts_a_message() {
    let hebrew = "\u{5e9}\u{5dc}\u{5d5}\u{5dd}";
    let cases = [
        ("plain", "Ask zoe.o'brien@studio.example.".to_string()),
        ("html", "<p>Ask <b>zoe.o'brien</b>@studio.example.</p>".to_string()),
        ("plain", format!("{hebrew} zoe.o'brien@studio.example {hebrew}")),
    ];
    for (i, (kind, body)) in cases.iter().enumerate() {
        let (mut a, ctx, opens) = opened(&format!("written-mail-{i}"), kind, body);
        assert!(a.session.compose.is_none());
        click_on(&ctx, &mut a, "brien");
        assert_eq!(a.session.compose.as_ref().map(|c| c.to.as_str()), Some("zoe.o'brien@studio.example"), "{body}");
        assert!(pages(&opens).is_empty(), "no web page");
    }
}

/// A link in text the sender set in black, or in white on a dark box, is in the colour of links
/// and can be read there (it looked like the words beside it).
#[test]
fn a_link_in_coloured_text_looks_like_a_link() {
    let link = "<a href=\"https://studio.example/x\">the plan</a>";
    let cases = [
        (format!("<p style=\"color:#000\">See {link} today</p>"), [255, 255, 255]),
        (format!("<table bgcolor=\"#203050\"><tr><td style=\"color:#fff\">See {link} today</td></tr></table>"), [0x20, 0x30, 0x50]),
    ];
    for (i, (body, page)) in cases.iter().enumerate() {
        let (mut a, ctx, _) = opened(&format!("link-color-{i}"), "html", body);
        a.ui.dark = Some(false);
        frame(&ctx, &mut a, vec![]);
        let out = sized_frame(&ctx, &mut a, SIZE, vec![]);
        let color = |what: &str| {
            let found = out.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text().trim() == what => t.galley.job.sections.first().map(|s| s.format.color),
                _ => None,
            });
            found.unwrap_or_else(|| panic!("{what} isn't drawn"))
        };
        let c = color("the plan");
        assert_ne!(c, color("today"), "{body}");
        assert!(crate::theme::contrast([c.r(), c.g(), c.b()], *page) >= 3.0, "{c:?} in {body}");
    }
}
