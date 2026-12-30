//! Messages of a hundred kilobytes or two, made to be slow to read: for the window, and for an AI
//! agent. Each took from seven seconds to a minute, in a release build.

use std::time::{Duration, Instant};

fn raw(html: &str) -> Vec<u8> {
    format!("Subject: x\r\nMIME-Version: 1.0\r\nContent-Type: text/html; charset=utf-8\r\n\r\n{html}").into_bytes()
}

/// How long an ordinary message takes to read here and now, for the window and for an agent: a
/// table of three hundred rows.
fn ordinary() -> Duration {
    let row = |i: usize| {
        let cell = format!("<td class=a style=\"padding:4px;color:#333\">Row {i} of the table</td>");
        format!("<tr>{cell}<td class=b><b>{i}</b> and <a href=\"https://x.example/{i}\">a link</a></td></tr>")
    };
    let rows = (0..300).map(row).collect::<String>();
    let raw = raw(&format!("<style>.a{{color:red}}.b{{margin:0}}</style><table>{rows}</table>"));
    let began = Instant::now();
    assert!(crate::parse(&raw).is_some() && crate::parse_seen(&raw).is_some());
    began.elapsed()
}

/// What `read` says, which takes no longer than reading an ordinary message `times` over. Never so
/// many seconds: a debug build on a machine of a few cores, all of them at work, takes six times
/// what it does elsewhere.
pub(in crate::html) fn soon<T>(what: &str, times: u32, read: impl FnOnce() -> T) -> T {
    let before = ordinary();
    let began = Instant::now();
    let said = read();
    let took = began.elapsed();
    let one = before.max(ordinary());
    println!("MEASURE {what}: {} ms, {:.1} times an ordinary message", took.as_millis(), took.as_secs_f64() / one.as_secs_f64());
    assert!(took < one * times, "{what}: {took:?}, where an ordinary message takes {one:?}");
    said
}

fn rules(n: usize, rule: impl Fn(usize) -> String) -> String {
    format!("<style>{}</style>", (0..n).map(rule).collect::<String>())
}

fn runs(n: usize, deep: usize) -> String {
    format!("{}x{}", "<b>".repeat(deep), "</b>".repeat(deep)).repeat(n)
}

/// Whether `html`, made to be slow, is read within `times` an ordinary message for the window and
/// for an agent; what it says is still read, and what isn't `followed` to its end is told of.
fn read_soon(times: u32, followed: bool, html: &str) {
    let raw = raw(&format!("<p>Dear Ana</p>{html}<p>Kind regards</p>"));
    let what = html.get(..40).unwrap_or(html);
    let (shown, seen) = soon(what, times, || (crate::parse(&raw).unwrap(), crate::parse_seen(&raw).unwrap().1));
    assert!(followed || seen.unsure, "{what}");
    assert!([shown.text, seen.text].iter().all(|t| t.contains("Dear Ana") && t.contains("Kind regards")), "{what}");
}

// (Each a test of its own: one waits for no other, and they're the longest there are.)

/// Parts asked of elements with no class cost as much as any other.
#[test]
fn chains_of_parts_are_read_soon() {
    read_soon(110, false, &(rules(1_900, |i| format!("a{i}>b b>b b>b b>b b{{opacity:0}}")) + &runs(60, 250)));
}

#[test]
fn rules_for_any_element_are_read_soon() {
    read_soon(260, false, &(rules(2_000, |i| format!(".q{i} *{{opacity:0}}")) + &runs(40, 250)));
}

/// Each with a style of its own, which its rules' are put into.
#[test]
fn elements_with_their_own_styles_are_read_soon() {
    let own = (0..8_000).map(|i| format!("<b style=left:{i}px>x</b>")).collect::<String>();
    read_soon(160, true, &(rules(2_000, |_| "*{all:unset}".into()) + &own));
}

/// Three declarations of each rule's own, all of them written into every element.
#[test]
fn styles_written_into_every_element_are_read_soon() {
    read_soon(230, true, &(rules(2_000, |i| format!("b{{x{i}:1;y{i}:2;z{i}:3}}")) + &"<b>x</b>".repeat(20_000)));
}

#[test]
fn thousands_of_classes_are_read_soon() {
    let classes = (0..20_000).map(|i| format!("c{i} ")).collect::<String>();
    let html = format!("<div class='{classes}'>{}</div>", "<b>x</b>".repeat(4_000));
    read_soon(125, true, &(rules(1_900, |i| format!(".q{i} b{{color:red}}")) + &html));
}

/// Left open, one in another; and with ends of what was never opened.
#[test]
fn elements_left_open_are_read_soon() {
    read_soon(8, true, &"<b>x".repeat(30_000));
    read_soon(8, true, &("<b>".repeat(15_000) + &"</i>".repeat(15_000)));
    read_soon(16, true, &(0..5_000).map(|i| format!("<p><b id=z{i}>x</p>")).collect::<String>());
}

/// Which of its parent's elements each is, counted anew for each.
#[test]
fn elements_counted_for_each_are_read_soon() {
    read_soon(16, true, &(rules(300, |_| "div *:nth-child(2n+1){color:red}".into()) + &"<p>x</p>".repeat(8_000)));
}

/// The sheet read again for each cell's text.
#[test]
fn a_sheet_for_each_cell_is_read_soon() {
    let cells = "<tr><td>a</td><td>b</td></tr>".repeat(600);
    read_soon(32, true, &(rules(2_000, |i| format!("a{i} .k{i}{{color:red;margin:0}}")) + &format!("<table>{cells}</table>")));
}

/// A class no element has is looked for among each one's all the same.
#[test]
fn a_class_thats_nowhere_is_counted() {
    let classes = |n: usize| (0..n).map(|i| format!("c{i} ")).collect::<String>();
    let sheet = rules(500, |i| (0..50).map(|l| format!(".k{}", i * 50 + l)).collect::<Vec<_>>().join(",") + "{color:red}");
    let slow = |n: usize| crate::html::slow_sheets(&format!("{sheet}<div class='{}'>x</div>", classes(n)));
    assert_eq!((slow(20_000), slow(20)), (true, false));
}

/// Elements left open past what's gone through keep how their words look.
#[test]
fn what_is_left_open_keeps_its_looks() {
    let read = crate::html::html_to_rich(&format!("<a href='https://x.example/a'>link</a> {}<i>and</i> end", "<b>x".repeat(5_000)));
    let spans: Vec<_> = read.iter().flatten().collect();
    assert!(spans.iter().any(|s| s.link.as_deref() == Some("https://x.example/a") && !s.bold));
    assert!(spans.iter().any(|s| s.text.contains("and") && s.bold && s.italic));
    assert!(spans.iter().any(|s| s.text.contains("end") && s.bold && !s.italic));
}
