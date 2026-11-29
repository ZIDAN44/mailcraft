//! @mentions (issue #313), as Outlook's: `@` and the start of a name typed in the message's text
//! suggest people, as To does (the address book, then the directory); ↑/↓ choose, Enter or Tab
//! takes the one highlighted, a click takes any, Escape puts them away. The one taken is put in
//! the text, `@` and their name, a link to their address, and added to To when they aren't among
//! the message's people.

use mailcraft_engine::Session;
use mailcraft_engine::model::EmailAddress;
use mailcraft_engine::model::contacts::Contact;

use super::*;

/// The most people suggested.
const SHOWN: usize = 6;
/// The longest name looked for after `@` (past it, it's no mention).
const QUERY_MAX: usize = 40;

/// What the editor keeps of a mention being typed.
#[derive(Default)]
pub(crate) struct Mentioning {
    /// The mention at the cursor: where its `@` is, and what's typed after it.
    found: Option<(usize, String)>,
    /// The people suggested for it, and what they were made for (its text, the address book's
    /// and the directory's counts).
    people: Vec<Contact>,
    made_for: Option<(String, (Option<u64>, u64, i64))>,
    /// The one highlighted.
    index: usize,
    /// The `@` Escape put the suggestions away for.
    dismissed: Option<usize>,
}

/// The mention being typed at `cursor` in `text`: where its `@` is, and the name typed after it
/// (one space in it at most, as a first name and the start of the last). An `@` in a word (an
/// address) starts none, nor one already a link (a mention put in).
pub(crate) fn query(text: &str, styles: &Styles, cursor: usize) -> Option<(usize, String)> {
    // Only the characters just before the cursor are looked at (it's asked every frame).
    let end = text.char_indices().nth(cursor).map_or(text.len(), |(b, _)| b);
    let at_cursor = text.get(..end)?.chars().count();
    let back: Vec<char> = text.get(..end)?.chars().rev().take(QUERY_MAX + 2).collect();
    let mut spaces = 0;
    for (k, &c) in back.iter().enumerate() {
        if c == '@' {
            let starts = back.get(k + 1).is_none_or(|p| p.is_whitespace() || matches!(p, '(' | '[' | '"' | '\''));
            let q: String = back.get(..k)?.iter().rev().collect();
            let at = at_cursor - k - 1;
            let ok = starts && !q.is_empty() && !q.ends_with(' ') && styles.style(at).link.is_none();
            return ok.then_some((at, q));
        }
        if k >= QUERY_MAX || c == '\n' || (c.is_whitespace() && c != ' ') {
            return None;
        }
        if c == ' ' {
            spaces += 1;
            if spaces > 1 {
                return None;
            }
        } else if !(c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | '\'')) {
            return None;
        }
    }
    None
}

impl Editor {
    /// What's typed after the `@` of a mention at the cursor, while people are wanted for it.
    pub(crate) fn mention_query(&self) -> Option<&str> {
        let m = &self.mention;
        m.found.as_ref().filter(|(at, _)| m.dismissed != Some(*at)).map(|(_, q)| q.as_str())
    }
}

/// The people to suggest for the mention being typed in `ed`'s text (before it's drawn: drawing
/// can't change the session): made again when what's typed or what they're made of changes.
pub(crate) fn refresh(ed: &mut Editor, s: &mut Session) {
    let Some(q) = ed.mention_query().map(str::to_string) else {
        ed.mention.people.clear();
        ed.mention.made_for = None;
        return;
    };
    let made_for = (q.clone(), s.suggestions_rev());
    if ed.mention.made_for.as_ref() == Some(&made_for) {
        return;
    }
    ed.mention.people = s.suggest_contacts(&q, SHOWN);
    ed.mention.index = ed.mention.index.min(ed.mention.people.len().saturating_sub(1));
    ed.mention.made_for = Some(made_for);
}

/// The people shown for the mention at the cursor (none when there's none, or Escape put them
/// away).
fn shown(ed: &Editor) -> &[Contact] {
    if ed.mention_query().is_some() { &ed.mention.people } else { &[] }
}

/// Whether people are suggested for a mention now.
pub(super) fn open(ed: &Editor) -> bool {
    !shown(ed).is_empty()
}

/// The keys on the suggestions, before the text box sees them: ↑/↓ move the highlight, Enter or
/// Tab takes it, Escape puts them away.
pub(super) fn keys(ui: &mut Ui, ed: &mut Editor, c: &mut Compose) {
    let n = shown(ed).len();
    if n == 0 {
        return;
    }
    let (mut take, mut index) = (None, ed.mention.index.min(n - 1));
    ui.input_mut(|i| {
        if i.consume_key(Modifiers::NONE, Key::ArrowDown) {
            index = (index + 1) % n;
        }
        if i.consume_key(Modifiers::NONE, Key::ArrowUp) {
            index = (index + n - 1) % n;
        }
        if i.consume_key(Modifiers::NONE, Key::Enter) || i.consume_key(Modifiers::NONE, Key::Tab) {
            take = Some(index);
        }
        if i.consume_key(Modifiers::NONE, Key::Escape) {
            ed.mention.dismissed = ed.mention.found.as_ref().map(|(at, _)| *at);
        }
    });
    ed.mention.index = index;
    if let Some(i) = take {
        pick(ui.ctx(), ed, c, i);
    }
}

/// After the text box: the mention at the cursor found again, and the people suggested for it
/// shown under its `@`; one clicked is taken.
pub(super) fn follow(ui: &mut Ui, t: &Tokens, ed: &mut Editor, c: &mut Compose, out: &egui::text_edit::TextEditOutput) {
    // Kept through the press on a suggestion, which takes the keyboard from the text as it's made.
    let pressing = !shown(ed).is_empty() && ui.input(|i| i.pointer.any_pressed());
    let typing = (out.response.has_focus() || pressing) && ed.sel.is_empty() && c.id != SIGNATURE_ID;
    let found = if typing { query(&c.body, &c.styles, ed.sel.end) } else { None };
    if found.as_ref().map(|(at, _)| *at) != ed.mention.found.as_ref().map(|(at, _)| *at) {
        ed.mention.index = 0;
        ed.mention.dismissed = None;
    }
    ed.mention.found = found;
    let (people, Some((at, _))) = (shown(ed).to_vec(), ed.mention.found.clone()) else { return };
    if people.is_empty() {
        return;
    }
    let row = out.galley.pos_from_cursor(CCursor::new(at)).translate(out.galley_pos.to_vec2());
    let width = (out.response.rect.right() - row.left()).max(200.0);
    if let Some(i) = crate::look::people_box::shown(ui, t, body_id(c).with("mention"), row.left_bottom(), width, &people, ed.mention.index) {
        pick(ui.ctx(), ed, c, i);
        ui.memory_mut(|m| m.request_focus(body_id(c)));
    }
}

/// The person suggested `i`th put in place of the mention being typed: `@` and their name, a
/// link to their address (text alone in a message in plain text), a space after it; added to To
/// when they aren't among the message's people. One step to undo.
fn pick(ctx: &egui::Context, ed: &mut Editor, c: &mut Compose, i: usize) {
    let (Some((at, _)), Some(person)) = (ed.mention.found.clone(), shown(ed).get(i).map(|p| p.address.clone())) else { return };
    let end = ed.sel.end.max(at);
    let cursor = put(ed, c, at..end, &person);
    set_selection(ctx, body_id(c), cursor..cursor);
    ed.mention = Mentioning::default();
    ctx.request_repaint();
}

/// `person` mentioned in place of `range` of the text: the cursor after it.
pub(crate) fn put(ed: &mut Editor, c: &mut Compose, range: Range<usize>, person: &EmailAddress) -> usize {
    c.styles.fit(&c.body);
    ed.remember(c, range.end);
    // One line (an address book's name may have a break in it).
    let line = |s: &str| s.chars().map(|ch| if ch.is_control() { ' ' } else { ch }).collect::<String>().trim().to_string();
    let person = &EmailAddress { name: line(&person.name), email: line(&person.email) };
    let words = format!("@{}", person.display());
    let after_space = c.body.chars().nth(range.end).is_some_and(char::is_whitespace);
    let add = if after_space { words.clone() } else { format!("{words} ") };
    let typing = typing_style(&c.body, &c.styles, range.start);
    let plain = Style { link: None, ..typing.clone() };
    let linked = Style { link: (!c.plain).then(|| format!("mailto:{}", person.email.trim())), ..typing };
    let mut add_styles = Styles::plain(&add);
    let n = words.chars().count();
    add_styles.restyle(&add, 0..add.chars().count(), |_| plain.clone());
    add_styles.restyle(&add, 0..n, |_| linked.clone());
    rich::splice(&mut c.body, &mut c.styles, range.clone(), &add, &add_styles);
    let cursor = range.start + n + 1;
    ed.sel = cursor..cursor;
    ed.typing = None;
    // To, unless they're among the message's people already.
    let email = person.email.trim().to_lowercase();
    let among = [&c.to, &c.cc, &c.bcc].iter().any(|f| mailcraft_engine::model::addr::parse_valid(f).iter().any(|x| x.email.to_lowercase() == email));
    if !email.is_empty() && !among {
        crate::dialogs::add_to(&mut c.to, person);
    }
    cursor
}
