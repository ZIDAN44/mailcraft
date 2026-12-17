//! Keyboard shortcuts of the user's own (issue #348): `keymap.json` beside the account list,
//! read as MailCraft starts, and again when its window comes forward after a change to it
//! (issue #414). A key, or two keys one after the other (`G I`), runs a command by
//! its id, with its params when given; `null` takes a key's own command away. Every key the file
//! doesn't name keeps MailCraft's shortcut. A file that can't be read leaves them all as they
//! are, and an entry that can't be used is left out, said once and in the log: never a start
//! that fails.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use egui::{Key, Modifiers};
use mailcraft_engine::Registry;
use serde_json::Value;

/// The file's name, in the folder of the account list and settings.
pub(crate) const FILE: &str = "keymap.json";
/// The most of it read: a larger file is no list of keys (and a key looks through what's kept).
const LARGEST: u64 = 256 * 1024;
/// The most entries taken from it.
const MOST: usize = 500;
/// How long the second of two keys is waited for, in seconds.
pub(crate) const SECOND_KEY_WAIT: f64 = 2.0;
/// The commands MailCraft asks about before doing them, as they can't be undone: never run from
/// a key unasked.
const ASKED_FIRST: &[&str] = &["account.remove", "contact.delete", "folder.delete", "folder.empty"];

/// What a key does by the file.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Bound {
    /// A command, with the params the file gives it (else those the key would give).
    Run { id: &'static str, params: Option<Value> },
    /// Nothing: the key's own command taken away.
    Off,
}

/// The keys the file binds, by their shortcuts as the registry writes them (`Mod+Shift+R`).
#[derive(Default, Debug)]
pub(crate) struct Keymap {
    keys: HashMap<String, Bound>,
    /// Two keys one after the other: the first, then the second.
    pairs: HashMap<(String, String), Bound>,
    /// The folder it was read from (none in the browser), and the file as it was then.
    folder: Option<PathBuf>,
    stamp: Stamp,
}

/// When the file was last written and how long it is; `None` when there's none.
type Stamp = Option<(Option<std::time::SystemTime>, u64)>;

fn stamp(folder: &Path) -> Stamp {
    std::fs::metadata(folder.join(FILE)).ok().map(|m| (m.modified().ok(), m.len()))
}

impl Keymap {
    /// The file again, when it has changed since it was read, as [`Keymap::read`] gives it.
    pub(crate) fn read_again(&self, reg: &Registry) -> Option<(Keymap, Option<String>)> {
        let folder = self.folder.as_deref()?;
        (stamp(folder) != self.stamp).then(|| Keymap::read(folder, reg))
    }

    /// Every entry: its key, or two keys with a space between, and what it does.
    pub(crate) fn entries(&self) -> impl Iterator<Item = (String, &Bound)> {
        let pairs = self.pairs.iter().map(|((first, second), b)| (format!("{first} {second}"), b));
        self.keys.iter().map(|(k, b)| (k.clone(), b)).chain(pairs)
    }

    /// The file in `folder`, read: its keys, and what to tell of it (it couldn't be read, or
    /// entries were left out). No file: no keys of its own, nothing to tell.
    pub(crate) fn read(folder: &Path, reg: &Registry) -> (Keymap, Option<String>) {
        // Looked at first: one changed while it's read is read again.
        let stamp = stamp(folder);
        let (map, said) = Keymap::read_file(folder, reg);
        (Keymap { folder: Some(folder.to_path_buf()), stamp, ..map }, said)
    }

    fn read_file(folder: &Path, reg: &Registry) -> (Keymap, Option<String>) {
        let mut text = String::new();
        let read = std::fs::File::open(folder.join(FILE)).and_then(|f| f.take(LARGEST.saturating_add(1)).read_to_string(&mut text));
        let parsed = match read {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Keymap::default(), None),
            Err(e) => Err(e.to_string()),
            Ok(n) if u64::try_from(n).unwrap_or(u64::MAX) > LARGEST => Err(format!("it's larger than {} KB", LARGEST / 1024)),
            Ok(_) => Keymap::parse(&text, reg),
        };
        match parsed {
            Ok((map, left_out)) => {
                for (keys, why) in &left_out {
                    log::warn!("{FILE}: “{keys}” left out: {why}");
                }
                let names: Vec<&str> = left_out.iter().map(|(k, _)| k.as_str()).collect();
                let said = (!names.is_empty()).then(|| tf!("Some keys in {file} were left out: {keys}", file = FILE, keys = names.join(", ")));
                (map, said)
            }
            Err(e) => {
                log::warn!("{FILE} couldn't be read: {e}");
                (
                    Keymap::default(),
                    Some(tf!("Your keyboard shortcuts in {file} couldn't be read, so MailCraft's own are used: {error}", file = FILE, error = e)),
                )
            }
        }
    }

    /// The file's text: its keys, and those left out with why; an error when it isn't a JSON
    /// object of keys.
    pub(crate) fn parse(text: &str, reg: &Registry) -> Result<(Keymap, Vec<(String, &'static str)>), String> {
        // A file saved with a byte order mark (Notepad's "UTF-8 with BOM", PowerShell 5.1's
        // `Out-File`) is read as without one; serde_json refused it whole (as SoundCraft found).
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let Value::Object(entries) = serde_json::from_str::<Value>(text).map_err(|e| e.to_string())? else {
            return Err("it isn't a JSON object of keys and commands".into());
        };
        let mut map = Keymap::default();
        let mut left_out = Vec::new();
        for (keys, what) in entries.iter().take(MOST) {
            let bound = match bound(what, reg) {
                Ok(b) => b,
                Err(why) => {
                    left_out.push((keys.clone(), why));
                    continue;
                }
            };
            match keys.split_whitespace().map(combo).collect::<Option<Vec<String>>>().as_deref() {
                Some([one]) => {
                    map.keys.insert(one.clone(), bound);
                }
                Some([first, second]) => {
                    map.pairs.insert((first.clone(), second.clone()), bound);
                }
                Some(_) => left_out.push((keys.clone(), "one key, or two one after the other")),
                None => left_out.push((keys.clone(), "a key it doesn't know")),
            }
        }
        if entries.len() > MOST {
            left_out.push(("…".into(), "more than 500 keys"));
        }
        // A key that begins two keys waits for the second: it can't run a command alone too.
        let firsts: Vec<String> = map.pairs.keys().map(|(first, _)| first.clone()).collect();
        for first in firsts {
            if map.keys.remove(&first).is_some() {
                left_out.push((first, "it begins two keys too"));
            }
        }
        Ok((map, left_out))
    }

    /// What a key does alone by the file (`None`: what MailCraft has it do).
    pub(crate) fn key(&self, combo: &str) -> Option<&Bound> {
        self.keys.get(combo)
    }

    /// What two keys one after the other do by the file.
    pub(crate) fn pair(&self, first: &str, second: &str) -> Option<&Bound> {
        self.pairs.get(&(first.to_string(), second.to_string()))
    }

    /// Whether a key begins two keys.
    pub(crate) fn begins_pair(&self, combo: &str) -> bool {
        self.pairs.keys().any(|(first, _)| first == combo)
    }

    /// Whether a key is one of two keys: each press of it goes alone, not as a run of them.
    pub(crate) fn in_pair(&self, combo: &str) -> bool {
        self.pairs.keys().any(|(first, second)| first == combo || second == combo)
    }
}

/// An entry's command: an id, `{"command": id, "params": {…}}`, or `null` for none.
fn bound(what: &Value, reg: &Registry) -> Result<Bound, &'static str> {
    let (id, params) = match what {
        Value::Null => return Ok(Bound::Off),
        Value::String(id) => (id.as_str(), None),
        Value::Object(o) => {
            let Some(id) = o.get("command").and_then(Value::as_str) else { return Err("it names no \"command\"") };
            let params = match o.get("params") {
                None | Some(Value::Null) => None,
                Some(p @ Value::Object(_)) => Some(p.clone()),
                Some(_) => return Err("its \"params\" aren't an object"),
            };
            (id, params)
        }
        _ => return Err("it isn't a command's id"),
    };
    let Some(spec) = reg.get(id) else { return Err("no command has that id") };
    // Keeping or confirming a key is the user's own look, never a shortcut's (found in the
    // seventh review: `keymap.json`, written by anyone, could bind one with its params).
    if mailcraft_engine::agents::USERS_ONLY.contains(&spec.id) {
        return Err("only its own button does that");
    }
    // Deleting for good is asked about first wherever it's asked for.
    if ASKED_FIRST.contains(&spec.id) || params.as_ref().is_some_and(|p| p.get("permanent").is_some()) {
        return Err("MailCraft asks before doing that");
    }
    Ok(Bound::Run { id: spec.id, params })
}

/// A key as the file writes it (`Ctrl+Shift+R`, `g`, `Ctrl++`), as the registry writes shortcuts
/// (`Mod+Shift+R`, `G`, `Mod+Plus`): Ctrl and Cmd are both `Mod`, letters either case, names
/// of keys as egui's. `None` for one it doesn't know.
pub(crate) fn combo(text: &str) -> Option<String> {
    let (mods, name) = if text == "+" {
        ("", "+")
    } else if let Some(mods) = text.strip_suffix("++") {
        (mods, "+")
    } else {
        text.rsplit_once('+').unwrap_or(("", text))
    };
    let mut m = Modifiers::NONE;
    for part in mods.split('+') {
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" | "cmd" | "command" | "mod" => m.ctrl = true,
            "alt" | "option" => m.alt = true,
            "shift" => m.shift = true,
            "" if mods.is_empty() => {}
            _ => return None,
        }
    }
    let key = Key::from_name(name).or_else(|| Key::ALL.iter().copied().find(|k| k.name().eq_ignore_ascii_case(name)))?;
    Some(super::combo_of(key, m))
}

#[cfg(test)]
mod tests;
