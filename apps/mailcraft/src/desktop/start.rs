//! What MailCraft starts with: its session, made on the `data-open` thread once the data files
//! are open (`boot.rs`), and the `--cmd` commands run at start-up.

use mailcraft_ui_egui::backstage::{Backstage, Page};

use super::*;

/// What a session is made with, besides its store.
#[derive(Clone)]
pub(crate) struct Made {
    pub(crate) clock: Clock,
    /// MailCraft is portable (`portable.rs`): passwords and sign-ins are kept in memory only.
    pub(crate) portable: bool,
    /// A release build's commit, so File › About can tell its test build from a later one.
    pub(crate) build_sha: Option<String>,
}

/// The session over `store`, as MailCraft opens with it (made on the `data-open` thread).
pub(crate) fn session(store: Option<Store>, Made { clock, portable, build_sha }: Made) -> Session {
    let mut session = Session::open(store, clock);
    session.oauth_available = mailcraft_net::oauth::available();
    // S/MIME signers are trusted through the roots this computer trusts.
    session.set_trust_roots(mailcraft_net::trust_roots());
    session.set_card_modules(mailcraft_net::card_modules());
    session.portable = portable;
    session.build_sha = build_sha;
    // Here there's a keychain to forget them in.
    session.forget_feed_passwords_left();
    // A build of a release checks for releases only (File › About too).
    session.updates_stable_only = crate::self_update::stable();
    session
}

/// Run the `--cmd` commands MailCraft was started with (`ui.*` ones open that page or dialog).
/// Params that aren't JSON are said, and that command isn't run, whichever it is.
pub(crate) fn commands(app: &mut MailApp, args: &[String]) {
    // They run before the first frame, which is where the window's language was set: a reply
    // or meeting mail they wrote was in English whatever the language.
    let _ = app.settle_language();
    for c in args.windows(2).filter(|w| w.first().is_some_and(|a| a == "--cmd")).filter_map(|w| w.get(1)) {
        let (id, params) = c.split_once('=').unwrap_or((c.as_str(), "{}"));
        let p: serde_json::Value = match serde_json::from_str(params) {
            Ok(p) => p,
            Err(e) => {
                say(&format!("--cmd {id}: bad JSON: {e}"));
                continue;
            }
        };
        match id {
            "ui.addAccount" => {
                let mut d = mailcraft_ui_egui::Dialog::add_account_with(
                    p.get("email").and_then(|v| v.as_str()).unwrap_or_default(),
                    p.get("advanced").and_then(|v| v.as_bool()).unwrap_or(false),
                );
                if let mailcraft_ui_egui::Dialog::AddAccount(f) = &mut d {
                    let flag = |name: &str| p.get(name).and_then(|v| v.as_bool()).unwrap_or(false);
                    if flag("graph") {
                        f.kind = mailcraft_ui_egui::AccountKind::Graph;
                    } else if flag("pop") {
                        f.kind = mailcraft_ui_egui::AccountKind::Pop;
                    }
                    f.calendar_only = flag("calendarOnly");
                }
                app.ui.dialog = Some(d);
            }
            "ui.file" | "ui.settings" => app.ui.backstage = Some(Backstage::new(Page::Info)),
            "ui.options" => app.ui.backstage = Some(Backstage::new(Page::Options)),
            "ui.openExport" => app.ui.backstage = Some(Backstage::new(Page::Open)),
            "ui.about" => app.ui.backstage = Some(Backstage::new(Page::About)),
            "ui.newEvent" => app.ui.dialog = Some(mailcraft_ui_egui::Dialog::new_event(&app.session, None)),
            "ui.newContact" => app.ui.dialog = Some(mailcraft_ui_egui::Dialog::new_contact()),
            "ui.newTask" => app.ui.dialog = Some(mailcraft_ui_egui::Dialog::new_task(&app.session, None)),
            // A task's form, by its uid (`{"uid": …}`).
            "ui.openTask" => {
                app.ui.dialog = mailcraft_ui_egui::Dialog::open_task(&app.session, p.get("uid").and_then(|v| v.as_str()).unwrap_or_default());
            }
            // A contact's form, by its uid (`{"uid": …}`).
            "ui.openContact" => {
                let uid = p.get("uid").and_then(|v| v.as_str()).unwrap_or_default();
                app.ui.dialog = app.session.find_person(uid).map(|x| mailcraft_ui_egui::Dialog::edit_contact(x.card));
            }
            // Someone's details in People, by their uid (`{"uid": …}`), as a click on them shows.
            "ui.showPerson" => {
                app.ui.person = p.get("uid").and_then(|v| v.as_str()).map(str::to_string);
                app.run("view.module", serde_json::json!({"name": "people"}));
            }
            // An event's form, by its uid (`{"uid": …}`): the whole of it, at its first start.
            "ui.openEvent" => {
                let uid = p.get("uid").and_then(|v| v.as_str()).unwrap_or_default();
                let start = app.session.find_event(uid).map(|(_, e)| e.event.start);
                app.ui.dialog = start.and_then(|at| mailcraft_ui_egui::Dialog::open_event(&app.session, uid, at));
            }
            "ui.signature" => app.ui.dialog = mailcraft_ui_egui::Dialog::signature(&app.session),
            // Everything with a person (`{"email": …}`, issue #178).
            "ui.person" => {
                let email = p.get("email").and_then(|v| v.as_str()).unwrap_or_default();
                app.ui.dialog = Some(mailcraft_ui_egui::Dialog::person(&mut app.session, email));
            }
            "ui.categories" => app.ui.dialog = Some(mailcraft_ui_egui::Dialog::Categories),
            // The Activity panel open, as its button opens it.
            "ui.activity" => app.open_activity(),
            "ui.nameKeyword" => {
                let k = p.get("keyword").and_then(|v| v.as_str()).unwrap_or_default();
                app.ui.dialog = Some(mailcraft_ui_egui::Dialog::name_keyword(k));
            }
            // Every dialog, one by one, for screenshots: a build with the `screens` feature only.
            #[cfg(feature = "screens")]
            "screens.dialog" => {
                let i = p.get("i").and_then(serde_json::Value::as_u64).and_then(|i| usize::try_from(i).ok()).unwrap_or(usize::MAX);
                app.ui.dialog = mailcraft_ui_egui::screens::dialog(app, i);
            }
            _ => app.run(id, p),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> MailApp {
        let session = Session::open(None, Clock::new(1_700_000_000, 0));
        MailApp::new(session, Box::new(mailcraft_ui_egui::NullBackend), Box::new(mailcraft_ui_egui::NullServices(1_700_000_000)))
    }

    fn cmd(app: &mut MailApp, c: &str) {
        commands(app, &["--cmd".to_string(), c.to_string()]);
    }

    /// A feed's password the command line was to forget, with no keychain there, is forgotten as
    /// MailCraft opens, once.
    #[test]
    fn passwords_the_command_line_left_are_forgotten() {
        use mailcraft_engine::model::{Job, feed::FeedSource};
        let dir = std::env::temp_dir().join(format!("mailcraft-start-passwords-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let feed = FeedSource { id: "f1".into(), url: "https://site.example/".into(), user: "robin".into(), ..Default::default() };
        let opened = || {
            let store = mailcraft_engine::store::Store::open(dir.clone()).expect("a store");
            session(Some(store), Made { clock: Clock::new(1_700_000_000, 0), portable: false, build_sha: None })
        };
        let first = opened();
        for _ in 0..2 {
            first.leave_feed_passwords(vec![feed.clone()]).expect("kept");
        }
        drop(first);
        for times in [1, 0] {
            let forgotten = |j: &Job| matches!(j, Job::FeedPassword { feed: f, password, .. } if *f == feed && password.0.is_empty());
            assert_eq!(opened().take_jobs().into_iter().filter(forgotten).count(), times);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `--cmd mail.reply` in a German window writes its header over the original in German, as
    /// a click on Reply does: the commands ran before the first frame set the language, and it
    /// was in English.
    #[test]
    fn start_up_commands_write_in_the_windows_language() {
        let dir = std::env::temp_dir().join(format!("mailcraft-start-language-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = mailcraft_engine::store::Store::open(dir.clone()).expect("a store");
        mailcraft_engine::sample::seed_if_empty(&store, 1_700_000_000).expect("the sample");
        let session = Session::open(Some(store), Clock::new(1_700_000_000, 0));
        let mut a = MailApp::new(session, Box::new(mailcraft_ui_egui::NullBackend), Box::new(mailcraft_ui_egui::NullServices(1_700_000_000)));
        a.ui.language = "de".into();
        commands(&mut a, &["--cmd".into(), r#"list.open={"key":"sample:1:1:INBOX"}"#.into(), "--cmd".into(), "mail.reply".into()]);
        let body = a.session.compose.as_ref().map(|c| c.body.clone()).unwrap_or_default();
        a.ui.language = "en".into();
        let _ = a.settle_language();
        drop(a);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(body.contains("\nVon: ") && body.contains("\nBetreff: ") && !body.contains("From:"), "{body:?}");
    }

    /// Found in audit (#232): `--cmd ui.addAccount={bad` opened the dialog empty without a word,
    /// where `--cmd mail.new={bad` said its JSON was bad. Bad JSON is said for every command,
    /// and that one isn't run; good JSON, or none, is as before.
    #[test]
    fn bad_json_is_refused_for_every_command() {
        let mut a = app();
        for bad in ["ui.addAccount={bad", "ui.openTask={\"uid\":", "ui.nameKeyword=x", "ui.about=", "mail.new={bad"] {
            cmd(&mut a, bad);
            assert!(a.ui.dialog.is_none() && a.ui.backstage.is_none(), "{bad} was run");
        }
        cmd(&mut a, "ui.addAccount={\"email\":\"zoe@example.com\",\"pop\":true}");
        let Some(mailcraft_ui_egui::Dialog::AddAccount(f)) = &a.ui.dialog else { panic!("no Add account dialog") };
        assert_eq!(f.kind, mailcraft_ui_egui::AccountKind::Pop);
        cmd(&mut a, "ui.about");
        assert!(a.ui.backstage.is_some(), "no params: as `{{}}`");
    }
}
