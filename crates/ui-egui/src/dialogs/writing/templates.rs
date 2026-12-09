//! Dialogs: My templates (issue #327): the person's templates to pick, make, rename and delete,
//! each formatted in a message editor of its own, as a signature is. Opened from a message's
//! ribbon, a new one may start with the text selected there.

use mailcraft_engine::Template;
use mailcraft_engine::mime::rich::{self, Styles};
use serde_json::Value;

use super::signatures::SignatureEditor;
use super::*;

/// The person's templates, the one being edited in an editor of its own.
#[derive(Clone, Debug)]
pub struct TemplatesForm {
    /// The person's templates' titles, as saved.
    pub titles: Vec<String>,
    /// The organisation's (issue #245), which the person's can't take the title of.
    org_titles: Vec<String>,
    /// The one being edited, by its title as saved (`None`: a new one).
    pub editing: Option<String>,
    /// Its title as typed.
    pub title: String,
    pub compose: Compose,
    pub(crate) editor: SignatureEditor,
    /// What saving it as it was opened would send: changed from that, it's saved on switching.
    loaded: Value,
    /// The templates as the dialog opened: what Cancel puts back.
    before: Vec<Template>,
}

impl TemplatesForm {
    /// The person's templates: a new one being edited (with `text`, what was selected in the
    /// message, when given), or (`new` false) the first.
    pub fn new(s: &Session, new: bool, text: Option<(String, Styles)>) -> TemplatesForm {
        let all = s.templates();
        let before: Vec<Template> = all.iter().filter(|t| !t.organisation).cloned().collect();
        let mut f = TemplatesForm {
            titles: before.iter().map(|t| t.title.clone()).collect(),
            org_titles: all.iter().filter(|t| t.organisation).map(|t| t.title.clone()).collect(),
            editing: None,
            title: String::new(),
            compose: Compose::default(),
            editor: SignatureEditor(crate::rich_edit::Editor::new(crate::rich_edit::TEMPLATE_ID)),
            loaded: Value::Null,
            before,
        };
        let first = f.titles.first().cloned().filter(|_| !new && text.is_none());
        f.load(s, first.as_deref());
        if let Some((body, styles)) = text {
            // Without the pictures in it, which a template doesn't keep.
            let (body, styles) = Template::new("-", &body, &styles).map(|t| t.parts()).unwrap_or_default();
            f.compose.body = body;
            f.compose.styles = styles;
        }
        f
    }

    /// Edit template `title` (`None`: a new one).
    pub fn load(&mut self, s: &Session, title: Option<&str>) {
        let t = title.and_then(|n| s.template(n)).filter(|t| !t.organisation);
        let (body, styles) = t.as_ref().map(Template::parts).unwrap_or_default();
        self.editing = t.as_ref().map(|t| t.title.clone());
        self.title = t.map(|t| t.title).unwrap_or_default();
        // Its text with no font of its own shows in the font for new messages, as it goes in them.
        let font = s.prefs.compose_font.clone();
        self.compose = Compose { id: crate::rich_edit::TEMPLATE_ID, body, styles, font, ..Default::default() };
        self.editor = SignatureEditor(crate::rich_edit::Editor::new(crate::rich_edit::TEMPLATE_ID));
        self.loaded = self.params();
    }

    /// The one being edited as `templates.save` takes it.
    pub fn params(&self) -> Value {
        let text = self.compose.body.trim_end().to_string();
        let mut styles = self.compose.styles.clone();
        styles.fit(&text);
        let mut v = json!({"title": self.title.trim(), "text": text, "was": self.editing});
        if !styles.is_plain() {
            v["html"] = json!(rich::to_html(&text, &styles));
        }
        v
    }

    /// Whether there's nothing in the one being edited.
    fn is_empty(&self) -> bool {
        self.title.trim().is_empty() && self.compose.body.trim().is_empty()
    }

    /// What's wrong with its title, said under it: another template's (the person's, or the
    /// organisation's).
    pub fn title_problem(&self) -> Option<String> {
        let title = self.title.trim();
        let mine = |n: &str| self.editing.as_deref().is_some_and(|e| e.eq_ignore_ascii_case(n));
        let taken =
            self.titles.iter().any(|n| n.eq_ignore_ascii_case(title) && !mine(n)) || self.org_titles.iter().any(|n| n.eq_ignore_ascii_case(title));
        taken.then(|| tl!("Another template has that title.").to_string())
    }

    /// Whether the one being edited can be saved: a title of its own and some text. Either left
    /// empty is said by Save being off, nothing more, as a folder's or a category's name is: a
    /// new one from the selection has no title yet, and that's no mistake.
    fn ready(&self) -> bool {
        !self.title.trim().is_empty() && !self.compose.body.trim().is_empty() && self.title_problem().is_none()
    }

    /// Save the one being edited, if it changed: the list then names it as saved.
    fn save(&mut self, acts: &mut Vec<Action>) {
        let params = self.params();
        if params == self.loaded {
            return;
        }
        acts.push(Action::Run("templates.save", params));
        let title = self.title.trim().to_string();
        if let Some(was) = self.editing.take() {
            self.titles.retain(|n| !n.eq_ignore_ascii_case(&was));
        }
        self.titles.retain(|n| !n.eq_ignore_ascii_case(&title));
        self.titles.push(title.clone());
        self.editing = Some(title);
        self.loaded = self.params();
    }

    /// Put the templates back as they were when the dialog opened (Cancel): those made since go,
    /// those changed or deleted come back as they were.
    fn put_back(&self, s: &Session, acts: &mut Vec<Action>) {
        let now: Vec<Template> = s.templates().iter().filter(|t| !t.organisation).cloned().collect();
        let had = |title: &str| self.before.iter().any(|b| b.title.eq_ignore_ascii_case(title));
        for t in now.iter().filter(|t| !had(&t.title)) {
            acts.push(Action::Run("templates.remove", json!({"title": t.title})));
        }
        for b in self.before.iter().filter(|b| !now.contains(b)) {
            acts.push(Action::Run("templates.save", json!({"title": b.title, "text": b.text, "html": b.html})));
        }
    }
}

pub(super) fn draw(ui: &mut Ui, f: &mut TemplatesForm, s: &Session, t: &Tokens, acts: &mut Vec<Action>) -> bool {
    ui.set_width(crate::sizes::DIALOG_L);
    title(ui, t, "My templates");
    // Which one: picked from the templates (the one being edited saved first), a new one, or
    // this one deleted.
    let mut pick: Option<Option<String>> = None;
    ui.horizontal(|ui| {
        let shown = if f.editing.is_some() { f.title.clone() } else { tl!("New template").to_string() };
        let r = egui::ComboBox::from_id_salt("template-pick")
            .width(260.0)
            .height(360.0)
            .selected_text(shown)
            .truncate()
            .show_choices(ui, |ui| {
                for n in &f.titles {
                    let on = f.editing.as_deref().is_some_and(|e| e.eq_ignore_ascii_case(n));
                    if ui.selectable_label(on, n.as_str()).clicked() && !on {
                        pick = Some(Some(n.clone()));
                    }
                }
            })
            .response
            // Which template is being edited: no label sits beside it.
            .accessible_name(tl!("Template"));
        let was = f.editing.as_deref().and_then(|e| f.titles.iter().position(|n| e.eq_ignore_ascii_case(n)));
        let mut at = was;
        let all: Vec<Option<usize>> = (0..f.titles.len()).map(Some).collect();
        crate::drop_down::keys(ui, &r, &mut at, &all);
        if at != was
            && let Some(n) = at.and_then(|i| f.titles.get(i))
        {
            pick = Some(Some(n.clone()));
        }
        if ui.button(tl!("New")).clicked() {
            pick = Some(None);
        }
        if ui.add_enabled(f.editing.is_some(), egui::Button::new(tl!("Delete"))).clicked()
            && let Some(title) = f.editing.take()
        {
            acts.push(Action::Run("templates.remove", json!({"title": title})));
            f.titles.retain(|n| !n.eq_ignore_ascii_case(&title));
            let next = f.titles.first().cloned();
            f.load(s, next.as_deref());
        }
    });
    // Saved first; one that can't be (its title, its text) stays, to be put right.
    if let Some(next) = pick.filter(|_| f.is_empty() || f.ready()) {
        if !f.is_empty() {
            f.save(acts);
        }
        f.load(s, next.as_deref());
    }
    ui.add_space(6.0);
    label_over(ui, t, "Title");
    ui.add(crate::widgets::line_edit(&mut f.title).desired_width(f32::INFINITY).char_limit(mailcraft_engine::TEMPLATE_TITLE_MAX));
    // What's wrong with it, under it (it was under the text, a field away).
    if let Some(p) = f.title_problem() {
        field_error(ui, t, &p);
    }
    ui.add_space(6.0);
    label_over(ui, t, "Text");
    ui.label(RichText::new(tl!("Formatted as in a message: bold, colours, lists and links are kept, pictures aren't")).color(t.dim).small());
    let TemplatesForm { compose, editor, .. } = f;
    crate::rich_edit::template_bar(ui, t, &mut editor.0, compose, acts);
    egui::Frame::new().stroke(egui::Stroke::new(1.0, t.border)).inner_margin(egui::Margin::same(6)).show(ui, |ui| {
        egui::ScrollArea::vertical().id_salt("template-text").max_height(220.0).auto_shrink([false, false]).show(ui, |ui| {
            ui.set_min_height(220.0);
            crate::rich_edit::body(ui, t, &mut editor.0, compose, None, acts);
            crate::rich_edit::link_dialog(ui, t, &mut editor.0, compose);
        });
    });
    let (ok, cancel) = buttons(ui, t, "Save", f.is_empty() || f.ready());
    if ok {
        if !f.is_empty() {
            f.save(acts);
        }
        return false;
    }
    // Cancel: nothing changed, what was saved on switching or deleted here included.
    if cancel {
        f.put_back(s, acts);
    }
    !cancel
}
