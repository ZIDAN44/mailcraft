//! Printing (issue #329): a PDF handed to the system's printing, a message's and what Calendar,
//! People and Tasks print (an event, a contact, a task, the people and tasks listed, the
//! calendar's days).

use crate::*;

/// Something of Calendar, People or Tasks to print.
#[derive(Clone, Debug, PartialEq)]
pub enum PrintWhat {
    /// An event as its form has it, saved or not (the form's params, as event.update takes
    /// them): Outlook prints what the open form shows.
    Event(Value),
    /// A contact, as contact.update's params give it (a `uid` alone: as it's kept).
    Contact(Value),
    /// People as a list, in this order.
    People(Vec<String>),
    /// A task as its form has it, saved or not (task.update's params).
    Task(Value),
    /// The task list as it's listed: its search.
    Tasks(String),
    /// The calendar's days on screen: as the view shows them, or as a list.
    Calendar { shown: bool },
}

/// Where something printed goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PrintTo {
    /// The system's print dialog (Print).
    Dialog,
    /// The default printer, at once (Quick print).
    Quick,
    /// The PDF viewer, to look it over as it prints (Print preview, issue #323).
    Preview,
}

/// A text field of a form's params, when it says something.
fn text_of(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty()).map(str::to_string)
}

impl MailApp {
    /// What `what` is printed as: its file's name, and the command that writes it with its params.
    fn print_command(&self, what: &PrintWhat) -> (String, &'static str, Value) {
        let s = &self.session;
        match what {
            PrintWhat::Event(form) => {
                let uid = form.get("uid").and_then(Value::as_str).unwrap_or_default();
                let saved = || s.find_event(uid).map(|(_, e)| e.event.summary.clone());
                (text_of(form, "summary").or_else(saved).unwrap_or_default(), "event.exportPdf", form.clone())
            }
            PrintWhat::Contact(card) => {
                let uid = card.get("uid").and_then(Value::as_str).unwrap_or_default();
                let saved = || s.find_person(uid).map(|p| p.card.display());
                (text_of(card, "name").or_else(saved).unwrap_or_default(), "contact.exportPdf", card.clone())
            }
            PrintWhat::People(uids) => (tl!("Contacts").to_string(), "people.exportPdf", json!({"uids": uids})),
            PrintWhat::Task(form) => {
                let uid = form.get("uid").and_then(Value::as_str).unwrap_or_default();
                let saved = || s.find_task(uid).map(|r| r.task.title);
                (text_of(form, "title").or_else(saved).unwrap_or_default(), "task.exportPdf", form.clone())
            }
            PrintWhat::Tasks(query) => (tl!("Tasks").to_string(), "tasks.exportPdf", json!({"query": query})),
            PrintWhat::Calendar { shown } => {
                let (from, to) = s.cal_days();
                let style = if *shown { "shown" } else { "list" };
                let day = mailcraft_engine::model::dates::day_string;
                let days = json!({"from": day(from), "to": day(to - 1), "style": style});
                (tl!("Calendar").to_string(), "calendar.exportPdf", days)
            }
        }
    }

    /// PDFs on the system's paper (issue #329: always A4, Letter's users' pages scaled down),
    /// asked for as the first is made.
    pub(super) fn paper_for_pdfs(&mut self) {
        if !self.ui.paper_asked {
            self.ui.paper_asked = true;
            if let Some(p) = self.services.paper() {
                self.session.print_paper = p;
            }
        }
    }

    /// `what` printed through the system's print dialog, as Print prints a message; in the
    /// browser, downloaded as a PDF.
    pub(super) fn print_item(&mut self, what: &PrintWhat) {
        self.paper_for_pdfs();
        let (name, id, params) = self.print_command(what);
        let name: String = name.chars().take(80).collect();
        let name = if name.trim().is_empty() { "MailCraft".to_string() } else { name };
        if self.services.downloads() {
            let s = &self.session;
            let doc = match what {
                PrintWhat::Event(form) => s.event_doc(form),
                PrintWhat::Contact(card) => s.contact_doc(card),
                PrintWhat::People(uids) => Ok(s.people_doc(uids)),
                PrintWhat::Task(form) => s.task_doc(form),
                PrintWhat::Tasks(query) => Ok(s.tasks_doc(query)),
                PrintWhat::Calendar { shown } => {
                    let (from, to) = s.cal_days();
                    Ok(s.calendar_doc(from, to, *shown))
                }
            };
            match doc {
                Ok(d) => {
                    let bytes = s.pdf_of(&d);
                    self.services.download(&mailcraft_engine::mime::sanitize_filename(&format!("{name}.pdf")), &bytes);
                }
                Err(e) => self.session.notice(e.to_string(), true),
            }
            return;
        }
        self.print_with(&name, id, params, PrintTo::Dialog);
    }

    /// The PDF at `path` (`title` its name) handed to the system's printing: its print dialog,
    /// or the default printer at once (Quick print). Where the system has no way to print it
    /// from here, and for Print preview, it's opened in the PDF viewer, to look over and print
    /// from there (as Print did before, issue #97).
    pub(super) fn hand_to_printer(&mut self, path: &std::path::Path, title: &str, to: PrintTo) {
        let printed = match to {
            PrintTo::Preview => Ok(Printed::NotHere),
            PrintTo::Dialog | PrintTo::Quick => self.services.print_pdf(path, title, to == PrintTo::Quick),
        };
        match printed {
            Ok(Printed::Sent) => self.session.notice(tl!("Sent to the printer"), false),
            Ok(Printed::Asked) => {}
            Ok(Printed::NotHere) => match self.services.open_path(path) {
                Ok(()) => self.session.notice(tl!("Opened as a PDF: print it from the viewer"), false),
                Err(e) => self.session.notice(tf!("The PDF couldn't be opened: {error}", error = e), true),
            },
            Err(e) => self.session.notice(tf!("It couldn't be printed: {error}", error = e), true),
        }
    }
}
