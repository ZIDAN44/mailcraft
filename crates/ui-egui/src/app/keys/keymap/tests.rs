use serde_json::json;

use super::*;

fn parse(text: &str) -> (Keymap, Vec<(String, &'static str)>) {
    Keymap::parse(text, &mailcraft_engine::cmd::registry()).unwrap()
}

/// Keys as people write them, as the registry writes shortcuts.
#[test]
fn keys_are_read_as_the_registry_writes_them() {
    assert_eq!(combo("g").as_deref(), Some("G"));
    assert_eq!(combo("Ctrl+Shift+r").as_deref(), Some("Mod+Shift+R"));
    assert_eq!(combo("cmd+alt+Down").as_deref(), Some("Mod+Alt+Down"));
    assert_eq!(combo("ArrowDown").as_deref(), Some("Down"));
    assert_eq!(combo("shift+enter").as_deref(), Some("Shift+Enter"));
    assert_eq!(combo("Ctrl++").as_deref(), Some("Mod+Plus"));
    assert_eq!(combo("F9").as_deref(), Some("F9"));
    assert_eq!(combo("Hyper+G"), None);
    assert_eq!(combo("Ctrl+Nothing"), None);
    assert_eq!(combo("Ctrl+"), None);
    assert_eq!(combo(""), None);
}

/// One key, two one after the other, a command with params and a key taken away; what can't be
/// used is left out with why, the rest kept.
#[test]
fn a_file_binds_keys_and_pairs_and_leaves_out_what_it_cant_use() {
    let (map, left_out) = parse(
        r#"{
            "j": "list.next",
            "g i": {"command": "folder.unified", "params": {"role": "inbox"}},
            "Ctrl+R": null,
            "q": "no.such.command",
            "x": {"command": "mail.delete", "params": {"permanent": true}},
            "e": "folder.empty",
            "a b c": "mail.new",
            "Hyper+Q": "mail.new",
            "w": 7
        }"#,
    );
    assert_eq!(map.key("J"), Some(&Bound::Run { id: "list.next", params: None }));
    assert_eq!(map.pair("G", "I"), Some(&Bound::Run { id: "folder.unified", params: Some(json!({"role": "inbox"})) }));
    assert_eq!(map.key("Mod+R"), Some(&Bound::Off));
    assert!(map.begins_pair("G") && map.in_pair("I") && !map.in_pair("J"));
    assert_eq!(map.key("G"), None);
    let mut out: Vec<&str> = left_out.iter().map(|(k, _)| k.as_str()).collect();
    out.sort_unstable();
    assert_eq!(out, ["Hyper+Q", "a b c", "e", "q", "w", "x"]);
    for k in ["q", "x", "e", "w"] {
        assert_eq!(map.key(&k.to_ascii_uppercase()), None, "{k}");
    }
}

/// A key bound alone that begins two keys too waits for the second: left out alone.
#[test]
fn a_key_beginning_two_keys_does_nothing_alone() {
    let (map, left_out) = parse(r#"{"g": "mail.new", "g i": "folder.unified"}"#);
    assert_eq!(map.key("G"), None);
    assert!(map.pair("G", "I").is_some());
    assert_eq!(left_out, [("G".to_string(), "it begins two keys too")]);
}

/// A file saved with a byte order mark, as Notepad and PowerShell 5.1 save one, is read.
#[test]
fn a_file_with_a_byte_order_mark_is_read() {
    let (map, left_out) = parse("\u{feff}{\"j\": \"list.next\"}");
    assert_eq!((map.key("J"), left_out.len()), (Some(&Bound::Run { id: "list.next", params: None }), 0));
}

/// A file that isn't an object of keys is an error (said, and MailCraft's keys kept).
#[test]
fn a_file_that_isnt_keys_is_an_error() {
    let reg = mailcraft_engine::cmd::registry();
    assert!(Keymap::parse("[1, 2]", &reg).is_err());
    assert!(Keymap::parse("{\"j\": ", &reg).is_err());
    assert!(Keymap::parse("", &reg).is_err());
}

/// The file in a folder: none is no keys and nothing said; one that can't be read is said;
/// one too large isn't read.
#[test]
fn the_file_is_read_from_the_data_folder() {
    let reg = mailcraft_engine::cmd::registry();
    let dir = crate::tests::scratch("keymap");
    std::fs::create_dir_all(&dir).unwrap();
    let (map, said) = Keymap::read(&dir, &reg);
    assert!(map.key("J").is_none() && said.is_none());
    std::fs::write(dir.join(FILE), r#"{"j": "list.prev", "z": "nothing.here"}"#).unwrap();
    let (map, said) = Keymap::read(&dir, &reg);
    assert_eq!(map.key("J"), Some(&Bound::Run { id: "list.prev", params: None }));
    assert!(said.is_some_and(|s| s.contains('z')));
    std::fs::write(dir.join(FILE), "not json").unwrap();
    let (map, said) = Keymap::read(&dir, &reg);
    assert!(map.key("J").is_none() && said.is_some());
    std::fs::write(dir.join(FILE), vec![b' '; 300 * 1024]).unwrap();
    let (_, said) = Keymap::read(&dir, &reg);
    assert!(said.is_some_and(|s| s.contains("KB")));
}

/// Found in the seventh review: `keymap.json`, which anything able to write a file can change,
/// bound a key to keeping someone's key or the user's own, with its params: one press imported
/// a key as trusted. What's the user's own alone (`agents::USERS_ONLY`) is never a shortcut's.
#[test]
fn keeping_or_confirming_a_key_is_never_a_shortcut() {
    for id in mailcraft_engine::agents::USERS_ONLY {
        let (map, left_out) = parse(&format!(r#"{{"k": {{"command": "{id}", "params": {{"path": "C:/key.asc"}}}}, "ctrl+shift+k": "{id}"}}"#));
        assert!(map.key("K").is_none() && map.key("Mod+Shift+K").is_none(), "{id}");
        assert_eq!(left_out.iter().filter(|(_, why)| *why == "only its own button does that").count(), 2, "{id}: {left_out:?}");
    }
}
