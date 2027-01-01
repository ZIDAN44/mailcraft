//! A part of a message with a table or its signature in it, cut or copied and pasted back: the
//! clipboard has its text alone, which came back as lines with tabs in them, and no signature.
//! What was copied last is kept beside it, and stands in for that text while the clipboard still
//! has it.

use std::sync::Arc;

use mailcraft_engine::CopiedText;

use super::*;

/// What was copied last with a table or the signature in it.
#[derive(Clone)]
struct Kept {
    /// The message it's from.
    of: u64,
    /// Its text, as the clipboard has it.
    clipboard: String,
    copied: Arc<CopiedText>,
}

fn place() -> egui::Id {
    egui::Id::unique("copied-with-tables")
}

/// The characters `sel` of `c` are copied (or cut), as `clipboard`: kept when a table or the
/// signature is among them, `after` them what else was copied with them.
pub(crate) fn keep(ctx: &egui::Context, c: &Compose, sel: Range<usize>, clipboard: String, after: &str) {
    let kept = c.copied(sel).map(|part| Kept { of: c.id, clipboard, copied: Arc::new(part.then(after)) });
    ctx.data_mut(|d| match kept {
        Some(kept) => drop(d.insert_temp(place(), kept)),
        None => d.remove::<Kept>(place()),
    });
}

/// Before the text box takes them: Ctrl+C or Ctrl+X in the text.
pub(super) fn keys(ui: &Ui, ed: &Editor, c: &Compose) {
    if ed.tables && !ed.sel.is_empty() && ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy | egui::Event::Cut))) {
        keep(ui.ctx(), c, ed.sel.clone(), chars_in(&c.body, ed.sel.clone()).collect(), "");
    }
}

/// What was copied, when it's what is pasted now. Pictures stay with the message they're in.
pub(super) fn pasted(ui: &Ui, ed: &Editor, c: &Compose) -> Option<Arc<CopiedText>> {
    let kept = ui.data(|d| d.get_temp::<Kept>(place())).filter(|_| ed.tables)?;
    let same = |t: &str| t == kept.clipboard || t.replace("\r\n", "\n") == kept.clipboard;
    let now = ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Paste(t) if same(t))));
    (now && (kept.of == c.id || !kept.copied.has_pictures())).then_some(kept.copied)
}
