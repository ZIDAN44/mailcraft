//! Messages of a hundred kilobytes or two, made to be slow to read: for the window, and for an AI
//! agent. Each took from seven seconds to a minute, in a release build.

use std::time::{Duration, Instant};

/// How long `html` takes to read for the window and for an agent, whether the agent is told that
/// something hidden may be left in it, and the text each has.
fn read(html: &str) -> (Duration, bool, [String; 2]) {
    let raw = format!("Subject: x\r\nMIME-Version: 1.0\r\nContent-Type: text/html; charset=utf-8\r\n\r\n{html}");
    let began = Instant::now();
    let shown = crate::parse(raw.as_bytes()).unwrap();
    let seen = crate::parse_seen(raw.as_bytes()).unwrap().1;
    (began.elapsed(), seen.unsure, [shown.text, seen.text])
}

fn rules(n: usize, rule: impl Fn(usize) -> String) -> String {
    format!("<style>{}</style>", (0..n).map(rule).collect::<String>())
}

fn runs(n: usize, deep: usize) -> String {
    format!("{}x{}", "<b>".repeat(deep), "</b>".repeat(deep)).repeat(n)
}

/// What each says is still read, and what isn't followed to its end is told of.
#[test]
fn a_message_made_to_be_slow_is_read_soon() {
    let mut cases = Vec::new();
    let mut check = |what: &'static str, html: String, followed: bool| cases.push((what, html, followed));
    // Parts asked of elements with no class cost as much as any other.
    check("chains", rules(1_900, |i| format!("a{i}>b b>b b>b b>b b{{opacity:0}}")) + &runs(60, 250), false);
    check("any element", rules(2_000, |i| format!(".q{i} *{{opacity:0}}")) + &runs(40, 250), false);
    // Each with a style of its own, which its rules' are put into.
    let own = (0..8_000).map(|i| format!("<b style=left:{i}px>x</b>")).collect::<String>();
    check("own styles", rules(2_000, |_| "*{all:unset}".into()) + &own, true);
    // Three declarations of each rule's own, all of them written into every element.
    check("written", rules(2_000, |i| format!("b{{x{i}:1;y{i}:2;z{i}:3}}")) + &"<b>x</b>".repeat(20_000), true);
    let classes = (0..20_000).map(|i| format!("c{i} ")).collect::<String>();
    check("classes", rules(1_900, |i| format!(".q{i} b{{color:red}}")) + &format!("<div class='{classes}'>{}</div>", "<b>x</b>".repeat(4_000)), true);
    // Left open, one in another; and with ends of what was never opened.
    check("left open", "<b>x".repeat(30_000), true);
    check("ends", "<b>".repeat(15_000) + &"</i>".repeat(15_000), true);
    let reopened = (0..5_000).map(|i| format!("<p><b id=z{i}>x</p>")).collect::<String>();
    check("opened again", reopened, true);
    // Which of its parent's elements each is, counted anew for each.
    check("counted", rules(300, |_| "div *:nth-child(2n+1){color:red}".into()) + &"<p>x</p>".repeat(8_000), true);
    // The sheet read again for each cell's text.
    let cells = "<tr><td>a</td><td>b</td></tr>".repeat(600);
    check("cells", rules(2_000, |i| format!("a{i} .k{i}{{color:red;margin:0}}")) + &format!("<table>{cells}</table>"), true);
    // (All at once: one after another they're the longest test there is.)
    std::thread::scope(|s| {
        for (what, html, followed) in &cases {
            s.spawn(move || {
                let (took, unsure, texts) = read(&format!("<p>Dear Ana</p>{html}<p>Kind regards</p>"));
                // (A debug build: a tenth of that in the program, or less.)
                assert!(took < Duration::from_secs(60), "{what}: {took:?}");
                assert!(*followed || unsure, "{what}");
                assert!(texts.iter().all(|t| t.contains("Dear Ana") && t.contains("Kind regards")), "{what}");
            });
        }
    });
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
