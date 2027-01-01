//! The session: My templates (issue #327), as Outlook has them: pieces of text with a title,
//! formatted as the message editor formats them, kept for the person on this computer and put
//! into a message being written where its cursor is. An organisation's profile may give some
//! (#245), listed first, which can't be changed here.
//!
//! Kept in `templates.json` as their text and, when formatted, their HTML (as signatures keep
//! theirs), without pictures: a template is words to reuse, and pictures written into a file of
//! settings would make it megabytes.

use mime::rich::{self, PICTURE, Styles};

use super::*;

/// Where the person's templates are kept.
pub(crate) const TEMPLATES_DOC: &str = "templates.json";
/// The most templates kept, the longest title, and the longest text and HTML: far past any piece
/// of text kept to reuse (a page of legal text is some 4,000 characters).
pub(crate) const TEMPLATES_MAX: usize = 500;
pub const TEMPLATE_TITLE_MAX: usize = 200;
pub(crate) const TEMPLATE_TEXT_MAX: usize = 100_000;
const TEMPLATE_HTML_MAX: usize = 1 << 20;

/// A template: its title, its text, and its look as HTML when it has one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Template {
    pub title: String,
    pub text: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub html: String,
    /// The organisation's (its profile's): it can't be changed or deleted here.
    #[serde(skip)]
    pub organisation: bool,
}

impl Template {
    /// A template from its title and its text with its look (`styles`; plain when it has none),
    /// pictures left out; `None` with no title or no text.
    pub fn new(title: &str, text: &str, styles: &Styles) -> Option<Template> {
        let title = template_title(title)?;
        let (text, mut styles) = without_pictures(text, styles);
        let text: String = text.trim_end().chars().take(TEMPLATE_TEXT_MAX).collect();
        if text.trim().is_empty() {
            return None;
        }
        styles.fit(&text);
        let html = if styles.is_plain() { String::new() } else { rich::to_html(&text, &styles) };
        Some(Template { title, text, html, organisation: false })
    }

    /// A template's HTML as text and styles: as it was written, when MailCraft wrote it, else as
    /// anyone's is read (an organisation's, or one given to a command).
    pub(crate) fn read(html: &str) -> (String, Styles) {
        rich::read_back(html).unwrap_or_else(|| {
            let (text, styles, _) = mime::signature_html(html);
            (text, styles)
        })
    }

    /// Its text and look, to put into a message: from its HTML when it has one (pictures left
    /// out), else its text as it is.
    pub fn parts(&self) -> (String, Styles) {
        if !self.html.trim().is_empty() {
            let (text, styles) = Template::read(&self.html);
            let (text, mut styles) = without_pictures(&text, &styles);
            let text: String = text.trim_end().chars().take(TEMPLATE_TEXT_MAX).collect();
            if !text.trim().is_empty() {
                styles.fit(&text);
                return (text, styles);
            }
        }
        let text: String = self.text.chars().filter(|c| *c != PICTURE).take(TEMPLATE_TEXT_MAX).collect();
        let styles = Styles::plain(&text);
        (text, styles)
    }

    /// The template as read from a file, if it can be one: a title on one line, some text, each
    /// kept to its length.
    pub(crate) fn sound(self) -> Option<Template> {
        let title = template_title(&self.title)?;
        let text: String = self.text.chars().filter(|c| *c != PICTURE).take(TEMPLATE_TEXT_MAX).collect();
        let html = if self.html.len() > TEMPLATE_HTML_MAX { String::new() } else { self.html };
        if text.trim().is_empty() && html.trim().is_empty() {
            return None;
        }
        Some(Template { title, text, html, organisation: self.organisation })
    }
}

/// A title as kept: on one line, trimmed, at most [`TEMPLATE_TITLE_MAX`] characters; `None` when
/// that leaves nothing.
fn template_title(title: &str) -> Option<String> {
    let one: Vec<&str> = title.split(['\r', '\n']).map(str::trim).filter(|l| !l.is_empty()).collect();
    let one: String = one.join(" ").chars().filter(|c| !c.is_control()).take(TEMPLATE_TITLE_MAX).collect();
    let one = one.trim().to_string();
    (!one.is_empty()).then_some(one)
}

/// `text` and its `styles` without the pictures in it (each [`PICTURE`] and what it stands for).
fn without_pictures(text: &str, styles: &Styles) -> (String, Styles) {
    let mut styles = styles.clone();
    styles.fit(text);
    let n = text.chars().count();
    let (mut out, mut out_styles) = (String::new(), Styles::default());
    let mut from = 0;
    for (i, ch) in text.chars().enumerate().chain(std::iter::once((n, PICTURE))) {
        if ch != PICTURE {
            continue;
        }
        if i > from {
            let (part, part_styles) = rich::slice(text, &styles, from..i);
            rich::append(&mut out, &mut out_styles, &part, &part_styles);
        }
        from = i + 1;
    }
    for s in &mut out_styles.palette {
        (s.picture, s.picture_width) = (None, None);
    }
    out_styles.fit(&out);
    (out, out_styles)
}

/// The templates read from the disk that can be ones, at most [`TEMPLATES_MAX`], each title once.
pub(crate) fn sound_templates(read: Vec<Template>) -> Vec<Template> {
    let mut out: Vec<Template> = Vec::new();
    for t in read.into_iter().filter_map(Template::sound) {
        if out.len() < TEMPLATES_MAX && !out.iter().any(|o| o.title.eq_ignore_ascii_case(&t.title)) {
            out.push(Template { organisation: false, ..t });
        }
    }
    out
}

impl Session {
    /// The templates to pick from: the organisation's (its profile's, for the person's accounts'
    /// domains), then the person's own, in their order, each title once.
    pub fn templates(&self) -> Arc<Vec<Template>> {
        Arc::clone(&self.templates_shown)
    }

    /// [`Session::templates`] made again, the person's or the organisation's having changed.
    pub(crate) fn templates_changed(&mut self) {
        let org: Vec<Template> = self
            .org
            .templates
            .iter()
            .filter_map(|t| Template { title: t.title.clone(), text: t.text.clone(), html: t.html.clone(), organisation: true }.sound())
            .collect();
        let mut all = org;
        for t in self.templates.iter() {
            if !all.iter().any(|o| o.title.eq_ignore_ascii_case(&t.title)) {
                all.push(t.clone());
            }
        }
        self.templates_shown = Arc::new(all);
    }

    /// The template titled `title` (any case), the organisation's first.
    pub fn template(&self, title: &str) -> Option<Template> {
        let title = template_title(title)?;
        self.templates_shown.iter().find(|t| t.title.eq_ignore_ascii_case(&title)).cloned()
    }

    /// The person's own template `set_template` would put another titled `title` in the place
    /// of: the one titled `was` (renamed), else the one with its title.
    pub(crate) fn own_template(&self, was: Option<&str>, title: &str) -> Option<Template> {
        let at = |t: &str| self.templates.iter().find(|o| o.title.eq_ignore_ascii_case(t.trim()));
        was.and_then(at).or_else(|| at(title)).cloned()
    }

    /// Whether the organisation gives a template titled `title`: one of the person's can't take
    /// its title, nor can it be changed.
    fn organisations(&self, title: &str) -> bool {
        self.templates_shown.iter().any(|t| t.organisation && t.title.eq_ignore_ascii_case(title.trim()))
    }

    /// Keep `t` among the person's templates: in the place of the one titled `was` (renamed), or
    /// of one with its title, else at the end. Renamed to another one's title, it's refused.
    pub fn set_template(&mut self, t: Template, was: Option<&str>) -> CmdResult {
        if self.organisations(&t.title) || was.is_some_and(|w| self.organisations(w)) {
            return Err(CmdError::Params("your organisation's template has that title, and can't be changed".into()));
        }
        let at = |s: &Self, title: &str| s.templates.iter().position(|o| o.title.eq_ignore_ascii_case(title.trim()));
        let mine = was.and_then(|w| at(self, w));
        if mine.is_some() && at(self, &t.title).is_some_and(|other| Some(other) != mine) {
            return Err(CmdError::Params("another template has that title".into()));
        }
        let title = t.title.clone();
        let place = mine.or_else(|| at(self, &title));
        if place.is_none() && self.templates.len() >= TEMPLATES_MAX {
            return Err(CmdError::Params(format!("there are {TEMPLATES_MAX} templates, the most kept: delete one first")));
        }
        let all = Arc::make_mut(&mut self.templates);
        match place.and_then(|i| all.get_mut(i)) {
            Some(slot) => *slot = t,
            None => all.push(t),
        }
        self.save_templates()?;
        Ok(serde_json::json!({ "title": title }))
    }

    /// Delete the person's template titled `title`.
    pub fn remove_template(&mut self, title: &str) -> CmdResult {
        let before = self.templates.len();
        Arc::make_mut(&mut self.templates).retain(|t| !t.title.eq_ignore_ascii_case(title.trim()));
        if self.templates.len() == before {
            let why = if self.organisations(title) { "your organisation's template can't be deleted" } else { "no template has that title" };
            return Err(CmdError::Params(why.into()));
        }
        self.save_templates()?;
        Ok(serde_json::json!({ "removed": title.trim() }))
    }

    /// Put template `title` into the message being written at character `at` (default: its
    /// start, where a reply's words go): its look too, unless the message goes as plain text.
    /// Where it ends.
    pub fn insert_template(&mut self, title: &str, at: Option<usize>) -> CmdResult {
        let t = self.template(title).ok_or_else(|| CmdError::Params("no template has that title".into()))?;
        let c = self.compose.as_mut().ok_or_else(|| CmdError::Disabled("no message is being written".into()))?;
        let (text, styles) = t.parts();
        let at = c.clear_of_tables(at.unwrap_or(0).min(c.body.chars().count()));
        let styles = if c.plain { Styles::plain(&text) } else { styles };
        c.styles.fit(&c.body);
        c.settle_signature();
        rich::splice(&mut c.body, &mut c.styles, at..at, &text, &styles);
        Ok(serde_json::json!({ "end": c.part_tables(at.saturating_add(text.chars().count())) }))
    }

    /// The person's templates written to the disk, and listed again.
    fn save_templates(&mut self) -> Result<(), CmdError> {
        self.templates_changed();
        // What couldn't be read isn't written over.
        if self.docs_unread.contains(TEMPLATES_DOC) {
            return Err(CmdError::Failed("your templates couldn't be read, so changes to them can't be kept".into()));
        }
        let Some(store) = &self.store else { return Ok(()) };
        store.save_doc(TEMPLATES_DOC, self.templates.as_slice()).map_err(|e| CmdError::Failed(format!("your templates couldn't be kept: {e}")))
    }
}
