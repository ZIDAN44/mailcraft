//! The message form's tests: what it reads from the session on every frame.

use super::*;

/// A shared mailbox the account opens is one of From's choices too, named by its address
/// alone (its name isn't known here); its other addresses by theirs, with the name each has.
#[test]
fn a_shared_mailbox_is_a_choice_of_from() {
    let (mut a, _) = crate::tests::app("compose-from-shared");
    a.session.oauth_available = vec!["microsoft".into()];
    a.run("account.add", json!({"email": "riley@contoso.example", "graph": true}));
    let id = a.session.accounts.last().unwrap().config.id.clone();
    a.run("account.addSharedMailbox", json!({"account": id, "address": "Sales <sales@contoso.example>"}));
    a.run("account.setAddress", json!({"account": id, "address": "shop@contoso.example", "name": "The Shop"}));
    let choices = addresses::from_choices(&a.session).into_iter().filter(|(acc, _, _)| *acc == id).collect::<Vec<_>>();
    let want = vec![
        (id.clone(), String::new(), "riley <riley@contoso.example>".into()),
        (id.clone(), "shop@contoso.example".into(), "The Shop <shop@contoso.example>".into()),
        (id, "sales@contoso.example".into(), "sales@contoso.example".into()),
    ];
    assert_eq!(choices, want, "{choices:?}");
}

/// The median time of `f`, run many times.
fn median(mut f: impl FnMut()) -> std::time::Duration {
    for _ in 0..50 {
        f();
    }
    let mut times: Vec<std::time::Duration> = (0..400)
        .map(|_| {
            let start = std::time::Instant::now();
            f();
            start.elapsed()
        })
        .collect();
    times.sort();
    times.get(times.len() / 2).copied().unwrap_or_default()
}

/// What a frame of the message form reads from the session besides the message: From's
/// choices, and the pictures from the web the reader was shown (400, as many as are kept).
#[test]
#[ignore = "a measurement: run in release"]
fn measure_what_the_form_reads_on_every_frame() {
    let (mut a, _) = crate::tests::app("measure-form");
    a.run("mail.new", json!({}));
    for n in 0..400 {
        let url = format!("https://pictures.newsletter.example/2026/11/issue-{n}/header-image.png");
        a.session.pictures.insert(url, mailcraft_engine::Picture::Ready(std::sync::Arc::new(vec![0u8; 64])));
    }
    let ctx = egui::Context::default();
    let choices = median(|| {
        std::hint::black_box(addresses::from_choices(&a.session));
    });
    let web = median(|| rich_edit::web_loaded(&ctx, &a.session.pictures));
    println!("MEASURE From's choices: median {choices:?}; the web pictures, 400 loaded: median {web:?}");
}
