//! The Quick Step form: who a step forwards the mail chosen to, what it does to it, and where it
//! moves it.

use super::*;

/// Where a Quick Step moves mail: nowhere, a folder with a role, or a folder by its path.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum StepMove {
    #[default]
    Stay,
    Role(FolderRole),
    Folder(String),
}

#[derive(Clone, Debug, Default)]
pub struct QuickStepForm {
    /// The name it had (`None`: a new one).
    pub original: Option<String>,
    pub name: String,
    /// Who each message is forwarded to (empty: it isn't), and words after its subject (#405).
    pub forward_to: String,
    pub add_to_subject: String,
    pub read: bool,
    pub flag: bool,
    pub pin: bool,
    /// A category to add (empty: none).
    pub category: String,
    pub move_to: StepMove,
    /// The folders to offer: each account's own, by path, once, in the order of their names.
    pub folders: Vec<String>,
    pub error: Option<String>,
}

impl QuickStepForm {
    pub(crate) fn folders(s: &Session) -> Vec<String> {
        let mut v: Vec<String> = s
            .accounts
            .iter()
            .flat_map(|a| a.folders.iter())
            .filter(|f| matches!(f.role, FolderRole::Other | FolderRole::Inbox) && f.mailbox.is_none())
            .map(|f| f.path.clone())
            .collect();
        v.sort();
        v.dedup();
        v.sort_by_cached_key(|p| folder_path_label(s, p).to_lowercase());
        v.truncate(500);
        v
    }

    /// A new one: marked read and moved to Archive, as Outlook's "Done".
    pub fn new(s: &Session) -> QuickStepForm {
        QuickStepForm { read: true, move_to: StepMove::Role(FolderRole::Archive), folders: Self::folders(s), ..Default::default() }
    }

    pub fn edit(s: &Session, q: &mailcraft_engine::QuickStep) -> QuickStepForm {
        use mailcraft_engine::model::organize::RuleAction;
        let mut f = QuickStepForm { original: Some(q.name.clone()), name: q.name.clone(), folders: Self::folders(s), ..Default::default() };
        if let Some(fw) = &q.forward {
            f.forward_to = fw.to.clone();
            f.add_to_subject = fw.add_to_subject.clone();
        }
        for a in &q.actions {
            match a {
                RuleAction::MarkRead => f.read = true,
                RuleAction::Flag => f.flag = true,
                RuleAction::Pin => f.pin = true,
                RuleAction::Categorize(c) => f.category = c.clone(),
                // Another account's folder (made by a command: the form offers its own account's):
                // shown by its path.
                RuleAction::MoveTo(p) | RuleAction::MoveToAccount { folder: p, .. } => f.move_to = StepMove::Folder(p.clone()),
                // None is made with one.
                RuleAction::CopyTo { .. } => {}
                RuleAction::MoveToRole(r) => f.move_to = StepMove::Role(*r),
                RuleAction::Delete => f.move_to = StepMove::Role(FolderRole::Trash),
            }
        }
        f
    }

    /// Its actions as `quickStep.create` takes them.
    pub fn actions(&self) -> Vec<serde_json::Value> {
        let mut v = Vec::new();
        if self.read {
            v.push(json!({"do": "markRead"}));
        }
        if self.flag {
            v.push(json!({"do": "flag"}));
        }
        if self.pin {
            v.push(json!({"do": "pin"}));
        }
        if !self.category.is_empty() {
            v.push(json!({"do": "categorize", "value": self.category}));
        }
        match &self.move_to {
            StepMove::Stay => {}
            StepMove::Role(FolderRole::Trash) => v.push(json!({"do": "delete"})),
            StepMove::Role(r) => v.push(json!({"do": "moveToRole", "value": r.code()})),
            StepMove::Folder(p) => v.push(json!({"do": "moveTo", "value": p})),
        }
        v
    }

    /// Its forward as `quickStep.create` takes it: `null` when it forwards nothing.
    pub fn forward(&self) -> serde_json::Value {
        if self.forward_to.trim().is_empty() {
            serde_json::Value::Null
        } else {
            json!({"to": self.forward_to.trim(), "addToSubject": self.add_to_subject.trim()})
        }
    }

    /// The first of the people to forward to that isn't an email address, as written.
    pub(crate) fn forward_bad(&self) -> Option<String> {
        let to = self.forward_to.trim();
        if to.is_empty() { None } else { mailcraft_engine::model::addr::parse_list(to).err() }
    }

    /// Something for it to do: forward, mark or move.
    pub fn does_something(&self) -> bool {
        !self.forward_to.trim().is_empty() || !self.actions().is_empty()
    }

    /// What **Then move to** calls it.
    pub(crate) fn move_label(s: &Session, m: &StepMove) -> String {
        match m {
            StepMove::Stay => tl!("Don't move").to_string(),
            // As the folder pane names it: the Archive folder, not the Archive command.
            StepMove::Role(r) => crate::i18n::tc("folder", r.label().unwrap_or("")).to_string(),
            StepMove::Folder(p) => folder_path_label(s, p),
        }
    }
}

/// The form's forward (issue #405): who each message goes to, and the words put after its
/// subject.
pub(crate) fn forward_fields(ui: &mut Ui, t: &Tokens, f: &mut QuickStepForm) {
    ui.label(RichText::new(tl!("Forward to")).color(t.dim).small());
    let r = ui.add(crate::widgets::line_edit(&mut f.forward_to).hint_text("name@example.com").desired_width(f32::INFINITY));
    // Under the field, once it's left, as To says it (half an address is fine while typing).
    if !r.has_focus()
        && let Some(bad) = f.forward_bad()
    {
        ui.add(egui::Label::new(RichText::new(tf!("Not an email address: {address}", address = bad)).color(t.danger).small()).wrap());
    }
    if !f.forward_to.trim().is_empty() {
        ui.add_space(6.0);
        ui.label(RichText::new(tl!("Add to the subject")).color(t.dim).small());
        ui.add(crate::widgets::line_edit(&mut f.add_to_subject).desired_width(f32::INFINITY));
        ui.add(egui::Label::new(RichText::new(tl!("Each message is forwarded to them, then the rest is done.")).color(t.dim).small()).wrap());
    }
    ui.add_space(6.0);
}
