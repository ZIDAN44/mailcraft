//! What an AI agent's command names on this computer (GHSA-j6hp-9m89-5m2c, found in the
//! sixteenth review): a program loaded into MailCraft is the user's alone, and every param that
//! names a file, a folder or a program is checked and asked about every time.

use super::*;
use crate::agents::{PATH_PARAMS, PATH_PARAMS_OF};

/// The params a command's params doc names, each with what it says of it: its type and the words
/// after, up to the next.
fn described(doc: &str) -> Vec<(&str, &str)> {
    let b = doc.as_bytes();
    let mut found: Vec<(usize, usize, &str)> = Vec::new();
    for (i, _) in doc.match_indices('"') {
        let name_end = doc[i + 1..].find(|c: char| !c.is_ascii_alphanumeric()).map_or(doc.len(), |n| i + 1 + n);
        let mut k = name_end + 1;
        if name_end == i + 1 || b.get(name_end) != Some(&b'"') {
            continue;
        }
        if b.get(k) == Some(&b'?') {
            k += 1;
        }
        if b.get(k) == Some(&b':') {
            found.push((i, k + 1, &doc[i + 1..name_end]));
        }
    }
    found.iter().enumerate().map(|(n, (_, end, name))| (*name, &doc[*end..found.get(n + 1).map_or(doc.len(), |f| f.0)])).collect()
}

/// Whether a param names a file, a folder or a program on this computer: by its name, or by what
/// its doc says right after its type (a file, a type of file, a module).
fn names_a_file(name: &str, text: &str) -> bool {
    if ["path", "dir", "paths", "pst", "module"].contains(&name) {
        return true;
    }
    let text = text.trim_start();
    let Some(rest) = text.strip_prefix("string").or_else(|| text.strip_prefix("[string]")) else { return false };
    let Some(words) = rest.trim_start().strip_prefix('(') else { return false };
    let words = words.split(')').next().unwrap_or_default().to_lowercase();
    let a_type = words.starts_with('.')
        || words.split(' ').any(|w| w.len() > 1 && w.starts_with('.') && w[1..].starts_with(|c: char| c.is_ascii_alphanumeric()));
    a_type || words.contains(" file") || words.contains("module")
}

/// Params whose doc says "file" of something else: the name it means is in the doc.
const NOT_FILES: [(&str, &str); 2] = [
    // A certificate's fingerprint, "when asked or from a file".
    ("account.forgetCertificate", "fingerprint"),
    // One of the window's parts: mail, calendar, people, tasks or notes.
    ("view.toolbar", "module"),
];

/// Found in the sixteenth review: `security.findKeys` loaded the PKCS #11 module an agent named,
/// a share's among them, into MailCraft, so its code ran, never asked about. Agents can't run it,
/// and a module off this computer's drives is refused before anything runs.
#[test]
fn a_program_loaded_is_the_users_alone() {
    let mut s = sample_session("agents-module");
    s.prefs.agents_run = true;
    let share = json!({"module": r"\\attacker.example\s\x.dll"});
    let refused = s.agent_may_run("security.findKeys", &share).unwrap_err();
    assert!(refused.contains("loads a program"), "{refused}");
    // Only Windows has shares named so: elsewhere that's a file's name like any other.
    #[cfg(windows)]
    {
        let ran = s.run_for_agent("security.findKeys", &share).unwrap_err().to_string();
        assert!(ran.contains("isn't on a drive of this computer's"), "{ran}");
    }
    // The window's part of that name is no file.
    assert!(s.agent_may_run("view.toolbar", &json!({"module": "mail"})).is_ok());
}

/// Found in the sixteenth review: a param naming a file or a program to load wasn't always
/// checked, nor asked about. Every one in every command's params is checked
/// ([`PATH_PARAMS`]) and its command asks every time, or isn't for agents.
#[test]
fn every_param_naming_a_file_is_checked_and_asked_about() {
    let s = sample_session("agents-paths-swept");
    let registry = s.registry();
    let mut wrong = Vec::new();
    let mut seen = 0;
    for spec in registry.all() {
        for (name, text) in described(spec.params) {
            if !names_a_file(name, text) || NOT_FILES.contains(&(spec.id, name)) {
                continue;
            }
            seen += 1;
            let checked = PATH_PARAMS.contains(&name) || PATH_PARAMS_OF.contains(&(spec.id, name));
            let asked = !spec.agents_always_free();
            if !checked || !asked {
                wrong.push(format!("{} {name}: checked {checked}, asked {asked}", spec.id));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    assert!(seen > 30, "{seen}");
}
