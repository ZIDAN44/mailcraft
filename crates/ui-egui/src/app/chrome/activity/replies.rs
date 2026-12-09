//! Automatic replies being sent now (issue #330): said in the bar over the panes, as Outlook says
//! while they're on, with Turn off; they're easily forgotten, answering everyone till then.

use mailcraft_engine::model::dates::Clock;
use mailcraft_engine::model::job::Vacation;

use super::*;

/// The bar's words for an account's replies, and Turn off where they're MailCraft's (another
/// program's are turned off there).
pub(super) fn problem(a: &mailcraft_engine::AccountState, v: &Vacation, clock: &Clock) -> Problem {
    let detail = match crate::dialogs::mailbox::shown_when(v, clock).1 {
        Some(when) => tf!("{account}: until {when}", account = a.config.email, when = when),
        None => a.config.email.clone(),
    };
    let action = v.sent_by.is_none().then(|| {
        let exchange = a.config.ews.is_some() || a.config.graph.is_some();
        let mut params = match Dialog::vacation(&a.config.id, v, exchange, clock) {
            Dialog::Vacation(f) => f.params(),
            _ => serde_json::Value::Null,
        };
        params["enabled"] = json!(false);
        ("Turn off", Do::RepliesOff(params))
    });
    Problem {
        key: format!("replies:{}", a.config.id),
        icon: Icon::Reply,
        title: tl!("Automatic replies are on").into(),
        detail,
        severity: Severity::Warning,
        action,
    }
}
