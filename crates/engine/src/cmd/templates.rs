//! Commands: My templates (issue #327), pieces of text with a title kept for the person, and
//! putting one into the message being written.

use mailcraft_mime::rich::Styles;

use crate::session::Template;

use super::*;

pub(super) fn commands() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("templates.list", "My templates", "Message › My templates", |s, _| {
            let list: Vec<Value> = s
                .templates()
                .iter()
                .map(|t| json!({"title": t.title, "text": t.text, "formatted": !t.html.is_empty(), "organisation": t.organisation}))
                .collect();
            Ok(json!({ "templates": list }))
        }).agents_free(READS),
        CommandSpec::new("templates.save", "Save template", "Message › My templates", save_template)
            .params(
                r#"{"title": string, "text": string, "html"?: string (its look: bold, colours, links; the text then comes from it; pictures are left out), "was"?: string (its title before, renamed)}"#,
            )
            // One in another's place is gone, with no Undo: an agent's is asked about (found in
            // the eighteenth review: unasked).
            .asks(),
        CommandSpec::new("templates.remove", "Delete template", "Message › My templates", |s, v| s.remove_template(p::req_str(v, "title")?))
            .params(r#"{"title": string}"#)
            // Gone for good: no Undo (found in the eighteenth review: unasked).
            .asks(),
        CommandSpec::new("compose.insertTemplate", "Insert template", "Message › My templates", |s, v| {
            let at = p::u64(v, "at").and_then(|n| usize::try_from(n).ok());
            s.insert_template(p::req_str(v, "title")?, at)
        })
        .params(r#"{"title": string, "at"?: number (the character it goes at; default the message's start)}"#)
        .when(has_compose)
        // Into the user's own message, which then goes with it: asked (found in the
        // twenty-fifth review: unasked).
        .agents_free_when(own_message, OWN),
    ]
}

/// Longest text and HTML taken (a template keeps less).
const TAKEN_MAX: usize = 1 << 21;

/// The template `templates.save`'s params make.
fn template_of(v: &Value) -> Result<Template, CmdError> {
    let title = p::req_str(v, "title")?;
    let text: String = p::req_str(v, "text")?.chars().take(TAKEN_MAX).collect();
    let (text, styles) = match p::str(v, "html").filter(|h| !h.trim().is_empty()) {
        Some(html) => {
            let html: String = html.chars().take(TAKEN_MAX).collect();
            let (t, st, _) = mailcraft_mime::signature_html(&html);
            if t.trim().is_empty() { (text.clone(), Styles::plain(&text)) } else { (t, st) }
        }
        None => (text.clone(), Styles::plain(&text)),
    };
    if title.trim().is_empty() {
        return Err(CmdError::Params("a template needs a title".into()));
    }
    Template::new(title, &text, &styles).ok_or_else(|| CmdError::Params("a template needs some text".into()))
}

fn save_template(s: &mut Session, v: &Value) -> CmdResult {
    let t = template_of(v)?;
    s.set_template(t, p::str(v, "was"))
}

impl Session {
    /// The person's template `templates.save` with `params` would put another in the place of,
    /// and that other: what's asked about (found in the eighteenth review: one replaced with no
    /// question, and no Undo). `None`: it adds one.
    pub fn template_replaced(&self, params: &Value) -> Option<(Template, Template)> {
        let after = template_of(params).ok()?;
        let before = self.own_template(p::str(params, "was"), &after.title)?;
        Some((before, after))
    }
}
