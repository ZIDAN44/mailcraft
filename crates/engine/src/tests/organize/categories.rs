//! Engine tests: categories' keywords, as other programs make and read them (issue #28).

use super::*;

/// New categories get the keyword Thunderbird gives a tag of the same name; the five defaults
/// keep theirs; a keyword can be given (`$label6`, as SOGo numbers them) and is checked.
#[test]
fn new_categories_take_thunderbirds_keywords() {
    let mut s = sample_session("cat-keys");
    let kw =
        |s: &mut Session, name: &str| s.run("category.create", &json!({"name": name})).map(|r| r["keyword"].as_str().unwrap_or_default().to_string());
    assert_eq!(kw(&mut s, "Rückfrage").unwrap(), "r=c3=bcckfrage");
    assert_eq!(kw(&mut s, "Vertraulich").unwrap(), "vertraulich");
    assert_eq!(kw(&mut s, "Team task").unwrap(), "team=20task");
    assert_eq!(s.category("To do").map(|c| c.keyword.as_str()), Some("$label4"), "the defaults keep Thunderbird's own");
    // A name whose key another category has: numbered, as Thunderbird does.
    s.run("category.edit", &json!({"name": "Vertraulich", "keyword": "geheim"})).unwrap();
    assert_eq!(kw(&mut s, "Geheim").unwrap(), "geheim_1");
    assert_eq!(s.category("Vertraulich").map(|c| c.keyword.as_str()), Some("geheim"), "never re-keyed");

    // Given keywords.
    let r = s.run("category.create", &json!({"name": "Projekt", "keyword": "$label6", "color": 5})).unwrap();
    assert_eq!((r["keyword"].as_str(), r["color"].as_u64()), (Some("$label6"), Some(5)));
    for bad in ["two words", "a(b", "$Junk", "NonJunk", "\\Seen", "ü", &"x".repeat(51)] {
        assert!(s.run("category.create", &json!({"name": "Bad", "keyword": bad})).is_err(), "{bad}");
    }
    let taken = s.run("category.create", &json!({"name": "Other", "keyword": "$LABEL6"})).unwrap_err().to_string();
    assert!(taken.contains("Projekt"), "{taken}");
    assert!(s.run("category.create", &json!({"name": "  "})).is_err());
    assert!(s.run("category.create", &json!({"name": "a\u{7}b"})).is_err());
    assert!(s.run("category.create", &json!({"name": "x".repeat(61)})).is_err());
}

/// Keywords on mail that aren't in the list (a colleague's Thunderbird or SOGo tag) show as
/// categories, named from the keyword; system keywords don't; adding one to the list keeps
/// its keyword.
#[test]
fn keywords_not_in_the_list_show_as_categories() {
    let mut s = sample_session("cat-unlisted");
    let k = key_of(&s, "Character turnarounds");
    s.run("list.select", &k).unwrap();
    let key = mailcraft_model::MessageKey::from_id(k["key"].as_str().unwrap()).unwrap();
    // As a colleague's Thunderbird and SOGo would leave them, with junk marks and a receipt.
    for kw in ["r=c3=bcckfrage", "$label6", "to=20do", "$Junk", "NonJunk", "$MDNSent", "$label2"] {
        s.apply_op("sample", mailcraft_model::Op::SetKeyword { keys: vec![key.clone()], keyword: kw.into(), on: true });
    }
    let m = s.selected()[0].clone();
    let shown: Vec<(String, String)> = s.categories_of(&m).into_iter().map(|c| (c.name, c.keyword)).collect();
    assert_eq!(
        shown,
        [("Work", "$label2"), ("$label6", "$label6"), ("rückfrage", "r=c3=bcckfrage"), ("to do", "to=20do")]
            .map(|(a, b)| (a.to_string(), b.to_string()))
    );
    assert!(s.is_categorized(&m));
    let unlisted = s.run("category.unlisted", &json!({})).unwrap();
    let names: Vec<&str> = unlisted.as_array().unwrap().iter().filter_map(|v| v["name"].as_str()).collect();
    assert_eq!(names, ["$label6", "rückfrage", "to do"]);
    // Filter and search find them too.
    s.run("list.filter", &json!({"value": "categorized"})).unwrap();
    assert!(s.list.iter().any(|x| x.key == m.key));
    s.run("list.filter", &json!({"value": "all"})).unwrap();
    assert_eq!(s.run("search.run", &json!({"query": "category:rückfrage"})).unwrap()["results"], 1);
    s.run("search.clear", &json!({})).unwrap();

    // Taken off by its keyword, put back the same way.
    s.run("list.select", &k).unwrap();
    s.run("mail.categorize", &json!({"keyword": "to=20do", "on": false})).unwrap();
    assert!(!s.selected()[0].flags.has("to=20do"));
    s.run("mail.categorize", &json!({"keyword": "to=20do"})).unwrap();
    assert!(s.selected()[0].flags.has("to=20do"));
    assert!(s.run("mail.categorize", &json!({"keyword": "$Junk"})).is_err(), "not a category's keyword");
    assert!(s.run("mail.categorize", &json!({"keyword": "a b"})).is_err());
    assert!(s.run("mail.categorize", &json!({})).is_err());

    // Named and coloured: in the list with the same keyword, its name instead of the keyword's.
    s.run("category.create", &json!({"name": "Rückfrage", "keyword": "r=c3=bcckfrage", "color": 6})).unwrap();
    let m = s.selected()[0].clone();
    let c = s.categories_of(&m).into_iter().find(|c| c.keyword == "r=c3=bcckfrage").unwrap();
    assert_eq!((c.name.as_str(), c.color), ("Rückfrage", 6));
    // Deleted from the list: the mail still shows it, as one not in the list.
    s.run("category.delete", &json!({"name": "Rückfrage"})).unwrap();
    assert!(s.categories_of(&m).iter().any(|c| c.name == "rückfrage"));
}

/// Renaming keeps the keyword and takes rules and Quick Steps along; a new keyword is checked;
/// the list goes to a file and comes back on another computer with the same keywords.
#[test]
fn categories_edit_export_and_import() {
    let mut s = sample_session("cat-edit");
    s.run("category.create", &json!({"name": "Clients"})).unwrap();
    s.run("rules.add", &json!({"rule": {"name": "Print", "conditions": [{"if": "from", "value": "printshop"}], "actions": [{"do": "categorize", "value": "Clients"}]}}))
        .unwrap();
    s.run("quickStep.create", &json!({"name": "Client", "actions": [{"do": "categorize", "value": "clients"}]})).unwrap();
    let r = s.run("category.edit", &json!({"name": "clients", "newName": "Kunden", "color": 3})).unwrap();
    assert_eq!((r["keyword"].as_str(), r["followed"].as_u64()), (Some("clients"), Some(2)), "{r}");
    assert!(s.category("Clients").is_none() && s.category("Kunden").is_some_and(|c| c.color == 3 && c.keyword == "clients"));
    assert_eq!(s.rules[0].actions, [mailcraft_model::organize::RuleAction::Categorize("Kunden".into())]);
    assert_eq!(s.prefs.quick_steps[0].actions, [mailcraft_model::organize::RuleAction::Categorize("Kunden".into())]);
    assert!(s.run("category.edit", &json!({"name": "Kunden", "newName": "work"})).is_err(), "taken");
    assert!(s.run("category.edit", &json!({"name": "Kunden", "keyword": "$label1"})).is_err(), "Important's");
    assert!(s.run("category.edit", &json!({"name": "Kunden", "keyword": "bad word"})).is_err());
    assert!(s.run("category.edit", &json!({"name": "Nope", "color": 1})).is_err());
    s.run("category.edit", &json!({"name": "Kunden", "keyword": "$label6"})).unwrap();
    s.run("category.edit", &json!({"name": "Kunden", "keyword": "$LABEL6"})).unwrap();
    // The same name in another case is a rename, not a clash.
    s.run("category.edit", &json!({"name": "Kunden", "newName": "KUNDEN"})).unwrap();

    let file = s.store.as_ref().unwrap().root().join("team.json");
    s.run("category.export", &json!({"path": file.to_string_lossy()})).unwrap();
    let mut other = sample_session("cat-edit-2");
    other.run("category.edit", &json!({"name": "Work", "color": 7})).unwrap();
    other.run("category.create", &json!({"name": "Mine", "keyword": "$label6"})).unwrap();
    let r = other.run("category.import", &json!({"path": file.to_string_lossy()})).unwrap();
    assert_eq!((r["added"].as_u64(), r["changed"].as_u64()), (Some(0), Some(1)), "{r}");
    assert_eq!(r["skipped"], json!(["KUNDEN"]), "its keyword is another's here");
    other.run("category.delete", &json!({"name": "Mine"})).unwrap();
    let r = other.run("category.import", &json!({"path": file.to_string_lossy()})).unwrap();
    assert_eq!(r["added"].as_u64(), Some(1));
    assert_eq!(other.category("kunden").map(|c| c.keyword.as_str()), Some("$label6"));
    assert_eq!(other.category("Work").map(|c| c.color), Some(1), "the file's colour");

    // Not a categories file, a broken one, a huge one.
    std::fs::write(&file, b"{\"rules\": []}").unwrap();
    assert!(other.run("category.import", &json!({"path": file.to_string_lossy()})).is_err());
    std::fs::write(&file, b"\xEF\xBB\xBF{\"mailcraftCategories\": 1, \"categories\": [{\"name\": 5}, {\"name\": \"\", \"keyword\": \"x\"}, {\"name\": \"Ok\", \"keyword\": \"a b\"}]}").unwrap();
    let r = other.run("category.import", &json!({"path": file.to_string_lossy()})).unwrap();
    assert_eq!((r["added"].as_u64(), r["skipped"].as_array().map(Vec::len)), (Some(0), Some(3)));
    std::fs::write(&file, vec![b' '; 2 << 20]).unwrap();
    assert!(other.run("category.import", &json!({"path": file.to_string_lossy()})).is_err());
}

/// A rules file carries the keywords of the categories its rules use: another computer makes a
/// missing one with the same keyword (not one made again from the name).
#[test]
fn rules_files_carry_their_categories_keywords() {
    let mut s = sample_session("cat-rules");
    s.run("category.create", &json!({"name": "Team", "keyword": "$label7", "color": 2})).unwrap();
    s.run(
        "rules.add",
        &json!({"rule": {"name": "T", "conditions": [{"if": "from", "value": "team@"}], "actions": [{"do": "categorize", "value": "Team"}]}}),
    )
    .unwrap();
    let file = s.store.as_ref().unwrap().root().join("rules.json");
    s.run("rules.export", &json!({"path": file.to_string_lossy()})).unwrap();
    let mut other = sample_session("cat-rules-2");
    other.run("rules.import", &json!({"path": file.to_string_lossy()})).unwrap();
    assert_eq!(other.category("Team").map(|c| (c.keyword.as_str(), c.color)), Some(("$label7", 2)));
    // Its keyword taken here: the category is still made, with one from its name.
    let mut third = sample_session("cat-rules-3");
    third.run("category.create", &json!({"name": "Mine", "keyword": "$label7"})).unwrap();
    third.run("rules.import", &json!({"path": file.to_string_lossy()})).unwrap();
    assert_eq!(third.category("Team").map(|c| c.keyword.as_str()), Some("team"));
}

/// A long list with many keywords: the dialog's list of those not in the category list holds
/// at most 100, most used first, any case counted as one.
#[test]
fn many_unlisted_keywords_are_counted_and_capped() {
    let mut s = sample_session("cat-many");
    let base = s.list[0].clone();
    s.list = (0..20_000u32)
        .map(|i| {
            let mut m = mailcraft_model::Summary::clone(&base);
            m.key.uid = i + 1;
            let kws: Vec<String> = (0..30).map(|j| format!("k{}", (i + j) % 400)).chain(["$Junk".into(), "Common".into()]).collect();
            m.flags = mailcraft_model::Flags::from_imap(kws.iter().map(String::as_str).chain(if i % 2 == 0 { Some("COMMON") } else { None }));
            m.into()
        })
        .collect();
    let found = s.unlisted_keywords();
    assert_eq!(found.len(), 100);
    assert_eq!(found[0], ("Common".to_string(), 20_000), "one keyword whatever its case");
    assert!(!found.iter().any(|(k, _)| k == "$Junk"));
}

/// A server knows keywords, not category names: its search asks `category:Work` as the Work
/// category's keyword, a name not in the list as the keyword Thunderbird makes of it, and the
/// answers, which name the query asked, still show (issue #28).
#[test]
fn the_server_is_asked_for_categories_by_keyword() {
    let mut s = sample_session("cat-server-search");
    assert_eq!(s.server_query("category:Work report"), "keyword:$label2 report");
    assert_eq!(s.server_query("-category:\"To do\""), "-keyword:$label4");
    assert_eq!(s.server_query("tag:Rückfrage"), "keyword:r=c3=bcckfrage");
    assert_eq!(s.server_query("category:$label6"), "category:$label6", "a keyword already");
    assert_eq!(s.server_query("from:ana  quarterly"), "from:ana  quarterly", "untouched");
    let q = "category:Work";
    s.search = Some((q.into(), SearchScope::All));
    s.server_search = Some(crate::ServerSearch { id: 1, query: q.into(), sent: "keyword:$label2".into(), pending: 1, ..Default::default() });
    s.apply(Event::ServerSearched { account: "sample".into(), query: "keyword:$label2".into(), keys: Vec::new(), error: None, done: true });
    assert_eq!(s.server_search.as_ref().map(|ss| ss.pending), Some(0), "the answer counted");
}

/// Rules that can't come in make no categories: a file whose second rule is broken, or one that
/// would take the rules past 500, leaves the category list as it was.
#[test]
fn a_refused_rules_import_makes_no_categories() {
    let mut s = sample_session("cat-rules-refused");
    let before = s.prefs.categories.clone();
    let file = s.store.as_ref().unwrap().root().join("rules.json");
    let rule =
        |n: usize, action: Value| json!({"name": format!("R{n}"), "conditions": [{"if": "from", "value": format!("x{n}@")}], "actions": [action]});
    let brand_new = json!({"do": "categorize", "value": "Brand New"});
    let known = json!([{"name": "Brand New", "keyword": "brandnew", "color": 3}]);
    let import = |s: &mut Session, rules: Value| {
        std::fs::write(&file, serde_json::to_vec(&json!({"mailcraftRules": 1, "rules": rules, "categories": known})).unwrap()).unwrap();
        s.run("rules.import", &json!({"path": file.to_string_lossy()}))
    };
    // The first rule files mail under a new category; the second is broken.
    assert!(import(&mut s, json!([rule(1, brand_new.clone()), {"name": 3}])).is_err());
    assert_eq!(s.prefs.categories, before, "no category made");
    // 500 rules here already: one more is refused, and its category isn't made.
    s.rules = (0..500).map(|n| serde_json::from_value(rule(n, json!({"do": "flag"}))).unwrap()).collect();
    assert!(import(&mut s, json!([rule(900, brand_new.clone())])).is_err());
    assert_eq!(s.prefs.categories, before, "no category made");
    // Room for it: the rule comes in with its category.
    s.rules.clear();
    import(&mut s, json!([rule(1, brand_new)])).unwrap();
    assert_eq!(s.category("Brand New").map(|c| c.keyword.as_str()), Some("brandnew"));
}

/// A category made `at` a place in the list goes there (a deleted one put back by Undo, where it
/// was); past the end, or with none given, at the end.
#[test]
fn a_category_can_be_made_at_its_place() {
    let mut s = sample_session("cat-at");
    let names = |s: &Session| s.prefs.categories.iter().map(|c| c.name.clone()).collect::<Vec<_>>();
    let first = names(&s);
    s.run("category.delete", &json!({"name": first[1]})).unwrap();
    s.run("category.create", &json!({"name": first[1], "at": 1})).unwrap();
    assert_eq!(names(&s), first, "back where it was");
    s.run("category.create", &json!({"name": "Last", "at": 999})).unwrap();
    s.run("category.create", &json!({"name": "End"})).unwrap();
    assert_eq!(names(&s).iter().rev().take(2).map(String::as_str).collect::<Vec<_>>(), ["End", "Last"]);
    assert!(s.run("category.create", &json!({"name": "Bad place", "at": "first"})).is_err(), "a number, or nothing");
}

/// Issue #456: the list arranged by categories, as Outlook's: a heading for each message's
/// categories together, A to Z, those with none last under **No category**; the other way round
/// with Reverse sort. Mail categorized meanwhile moves under its heading, a category renamed
/// renames its heading, and the Categories column's header arranges the list so.
#[test]
fn the_list_is_arranged_by_categories() {
    let mut s = sample_session("cat-arrange");
    let headings = |s: &Session| -> Vec<String> {
        s.rows()
            .iter()
            .filter_map(|r| match r {
                crate::Row::Header(h) => Some(h.to_string()),
                crate::Row::Group(g) => Some(g.clone()),
                _ => None,
            })
            .collect()
    };
    let tag = |s: &mut Session, subject: &str, keyword: &str| {
        let k = key_of(s, subject);
        let key = mailcraft_model::MessageKey::from_id(k["key"].as_str().unwrap()).unwrap();
        s.apply_op("sample", mailcraft_model::Op::SetKeyword { keys: vec![key], keyword: keyword.into(), on: true });
    };
    tag(&mut s, "Character turnarounds", "$label2");
    tag(&mut s, "Character turnarounds", "$label1");
    tag(&mut s, "Sound mix, version 3", "$label2");
    // A keyword not in the list, as another program left it.
    tag(&mut s, "Open call: winter group show", "r=c3=bcckfrage");
    let others = s.list.iter().filter(|m| !s.is_categorized(m)).count();
    assert!(others > 0, "the sample has mail with no category");
    s.run("view.arrange", &json!({"by": "categories"})).unwrap();
    assert_eq!(headings(&s), ["Important, Work", "rückfrage", "Work", "No category"]);
    let first: Vec<&str> = s.list.iter().take(3).map(|m| m.subject.as_str()).collect();
    assert_eq!(first, ["Character turnarounds", "Open call: winter group show", "Sound mix, version 3"]);
    assert_eq!(s.list.iter().skip(3).filter(|m| s.is_categorized(m)).count(), 0, "the rest have none");

    // Categorized meanwhile: under its heading at once.
    tag(&mut s, "Your proof for the festival poster is ready", "$label2");
    let work: Vec<&str> = s.list.iter().skip(2).take(2).map(|m| m.subject.as_str()).collect();
    assert_eq!(work.len(), 2);
    assert!(work.contains(&"Your proof for the festival poster is ready"), "{work:?}");
    // A category renamed: its heading too.
    s.run("category.edit", &json!({"name": "Work", "newName": "Studio"})).unwrap();
    assert_eq!(headings(&s), ["Important, Studio", "rückfrage", "Studio", "No category"]);
    // The other way round.
    s.run("view.reverseSort", &json!({"on": true})).unwrap();
    assert_eq!(headings(&s), ["No category", "Studio", "rückfrage", "Important, Studio"]);
    // The Categories column's header arranges by them.
    assert_eq!(crate::ListColumn::Categories.arrange(), Some(crate::Arrange::Categories));
}

/// Issue #568: Exchange and Microsoft 365 keep mail's categories by name, so they're told the
/// user's list, again when it changes; their own list's come into it once each.
#[test]
fn a_servers_categories_come_in_once_and_ours_are_told() {
    let mut s = sample_session("cat-server");
    let told = |s: &mut Session| {
        s.take_jobs()
            .into_iter()
            .filter_map(|j| if let mailcraft_model::Job::Categories { list } = j { Some(list.len()) } else { None })
            .collect::<Vec<_>>()
    };
    assert!(told(&mut s).is_empty(), "no server keeps them by name");
    s.accounts[0].config.graph = Some("https://graph.microsoft.com/v1.0".into());
    let n = s.prefs.categories.len();
    assert_eq!(told(&mut s), [n]);
    assert!(told(&mut s).is_empty(), "as they have it");

    let own = s.prefs.categories[0].clone();
    let theirs = || {
        let list = vec![
            mailcraft_model::organize::Category::new(&own.name.to_uppercase(), 6),
            mailcraft_model::organize::Category::new("Client & Co", 7),
            mailcraft_model::organize::Category::new("a\u{7}b", 1),
        ];
        mailcraft_model::Event::CategoriesRead { account: "sample".into(), list }
    };
    s.apply(theirs());
    assert_eq!(s.prefs.categories.len(), n + 1);
    assert_eq!(s.prefs.categories[0], own, "one here by its name stays as it is");
    assert_eq!(s.category("Client & Co").map(|c| c.color), Some(7));
    assert_eq!(told(&mut s), [n + 1]);
    // Deleted here, and read again with the next sync: it stays deleted.
    s.run("category.delete", &json!({"name": "Client & Co"})).unwrap();
    s.apply(theirs());
    assert!(s.category("Client & Co").is_none());
}

/// A default category renamed (its keyword isn't made from its name): its mail on Exchange and
/// Microsoft 365, which has the old name, gets the new one, told by the new list.
#[test]
fn a_renamed_categorys_mail_has_its_new_name_on_the_server() {
    let mut s = sample_session("cat-rename-server");
    s.accounts[0].config.graph = Some("https://graph.microsoft.com/v1.0".into());
    let k = key_of(&s, "Character turnarounds");
    s.run("list.select", &k).unwrap();
    let old = s.prefs.categories.iter().find(|c| c.keyword == "$label2").cloned().unwrap();
    s.run("mail.categorize", &json!({"category": old.name, "on": true})).unwrap();
    s.take_jobs();
    s.run("category.edit", &json!({"name": old.name, "newName": "Client"})).unwrap();
    let jobs: Vec<Job> = s.take_jobs();
    let list = jobs.iter().position(|j| matches!(j, Job::Categories { list } if list.iter().any(|c| c.name == "Client"))).unwrap();
    let sent = |keyword: &str, on: bool| {
        jobs.iter().position(|j| matches!(j, Job::Apply { op: Op::SetKeyword { keyword: k, on: o, .. }, .. } if k == keyword && *o == on))
    };
    let (off, on) = (sent(&mailcraft_model::keyword_for(&old.name), false).unwrap(), sent("$label2", true).unwrap());
    assert!(list < off && off < on, "{jobs:?}");
}

/// Found in review of #568: a category deleted or renamed before the server's list was read again
/// came back from it; and mail in a default category, put there before the interface's language
/// was chosen, had the English name on the server, no longer any category's.
#[test]
fn a_category_gone_here_stays_gone_and_a_default_one_keeps_its_english_name_too() {
    let mut s = sample_session("cat-server-back");
    s.accounts[0].config.graph = Some("https://graph.microsoft.com/v1.0".into());
    for name in ["Harbour", "Quay"] {
        s.run("category.create", &json!({"name": name})).unwrap();
    }
    s.run("category.delete", &json!({"name": "Harbour"})).unwrap();
    s.run("category.edit", &json!({"name": "Quay", "newName": "Pier"})).unwrap();
    let n = s.prefs.categories.len();
    let list = ["Harbour", "Quay"].map(|n| mailcraft_model::organize::Category::new(n, 1)).to_vec();
    s.apply(mailcraft_model::Event::CategoriesRead { account: "sample".into(), list });
    assert_eq!(s.prefs.categories.len(), n);

    let told = |s: &mut Session| {
        let mut list = None;
        for j in s.take_jobs() {
            if let mailcraft_model::Job::Categories { list: l } = j {
                list = Some(l);
            }
        }
        list.map(|l| l.into_iter().filter(|c| c.keyword == "$label2").map(|c| c.name).collect::<Vec<_>>())
    };
    assert_eq!(told(&mut s), Some(vec!["Work".to_string()]));
    s.prefs.categories = mailcraft_model::organize::default_categories();
    s.mail_words.categories = ["Wichtig", "Arbeit", "Privat", "Zu erledigen", "Später"].map(String::from);
    assert!(s.name_default_categories());
    assert_eq!(told(&mut s), Some(vec!["Arbeit".to_string(), "Work".to_string()]));
    assert_eq!(told(&mut s), None);
    // The server's list has the English name, put there from here: no category of its own.
    let read = |s: &mut Session| {
        let list = vec![mailcraft_model::organize::Category::new("Work", 1)];
        s.apply(mailcraft_model::Event::CategoriesRead { account: "sample".into(), list });
        s.prefs.categories.iter().any(|c| c.name == "Work")
    };
    assert!(!read(&mut s));
    assert_eq!(told(&mut s), None);
    // With a category of the user's own of that name, it isn't.
    s.run("category.create", &json!({"name": "work"})).unwrap();
    assert_eq!(told(&mut s), Some(vec!["Arbeit".to_string()]));
    s.run("category.delete", &json!({"name": "work"})).unwrap();
    s.take_jobs();
    // Renamed, mail is taken out of it under both names, and neither comes back.
    let key = s.list[0].key.to_id();
    s.run("mail.categorize", &json!({"keys": [key], "category": "Arbeit", "on": true})).unwrap();
    s.take_jobs();
    s.run("category.edit", &json!({"name": "Arbeit", "newName": "Job"})).unwrap();
    let off: Vec<String> = s
        .take_jobs()
        .into_iter()
        .filter_map(|j| match j {
            mailcraft_model::Job::Apply { op: mailcraft_model::Op::SetKeyword { keyword, on: false, .. }, .. } => Some(keyword),
            _ => None,
        })
        .collect();
    assert_eq!(off, ["arbeit", "work"]);
    assert!(!read(&mut s));
}
