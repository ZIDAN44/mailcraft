//! A toast as MailCraft shows it: its title and text, and the `mailcraft:` link a click starts
//! when one reaches this MailCraft (`link.rs`), else its click event, waited for while it shows.
//! notify-rust's toasts can't carry a link (issue #273).

use std::sync::mpsc;

use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::TypedEventHandler;
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
use windows::core::HSTRING;

use super::sound::{self, Sound};

/// The id PowerShell's toasts go out under: Windows shows a toast only for an id it knows, and a
/// portable copy where MailCraft was never installed has none of its own.
pub const POWERSHELL: &str = r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe";

/// The longest a toast without a link is waited on: a banner stays seconds, a minute at most.
const WAIT: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// Show a toast under `app_id`, carrying `link` when there is one (Windows starts it when it's
/// clicked), playing `sound` ([`sound::for_toast`]: the file Windows' Sounds settings chose,
/// issue #308). Without a link, the toast's own click event is waited for while it shows:
/// whether it was clicked.
pub fn show(app_id: &str, title: &str, body: &str, link: Option<&str>, sound: &Sound) -> Result<bool, String> {
    log::info!(
        "notification sound: {}",
        match sound {
            Sound::Silent => "none",
            Sound::Event(_) => "Windows' own for the event",
            Sound::File(_) => "the file Windows' Sounds settings chose",
        }
    );
    let doc = XmlDocument::new().map_err(|e| e.to_string())?;
    doc.LoadXml(&HSTRING::from(toast_xml(title, body, link, sound))).map_err(|e| e.to_string())?;
    let toast = ToastNotification::CreateToastNotification(&doc).map_err(|e| e.to_string())?;
    let (tx, rx) = mpsc::channel::<bool>();
    if link.is_none() {
        let (clicked, gone, failed) = (tx.clone(), tx.clone(), tx);
        toast
            .Activated(&TypedEventHandler::new(move |_, _| {
                let _ = clicked.send(true);
                Ok(())
            }))
            .map_err(|e| e.to_string())?;
        toast
            .Dismissed(&TypedEventHandler::new(move |_, _| {
                let _ = gone.send(false);
                Ok(())
            }))
            .map_err(|e| e.to_string())?;
        toast
            .Failed(&TypedEventHandler::new(move |_, _| {
                let _ = failed.send(false);
                Ok(())
            }))
            .map_err(|e| e.to_string())?;
    }
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(app_id)).and_then(|n| n.Show(&toast)).map_err(|e| e.to_string())?;
    if link.is_some() {
        return Ok(false);
    }
    // The toast is kept while it's waited on: its events come only while it lives.
    let clicked = rx.recv_timeout(WAIT).unwrap_or(false);
    drop(toast);
    Ok(clicked)
}

/// A toast's XML: its title and text, and the link a click starts (`activationType="protocol"`)
/// when there's one; and its sound: a file by its address, Windows' sound for an event (new
/// mail came silent whatever Windows was set to play, issue #308), or none.
pub fn toast_xml(title: &str, body: &str, link: Option<&str>, sound: &Sound) -> String {
    let launch = link.map_or_else(String::new, |l| format!(" launch=\"{}\" activationType=\"protocol\"", xml_text(l)));
    let audio = match sound {
        Sound::File(path) => format!("<audio src=\"{}\"/>", xml_text(&sound::file_uri(path))),
        Sound::Event(event) => format!("<audio src=\"ms-winsoundevent:{event}\"/>"),
        Sound::Silent => r#"<audio silent="true"/>"#.to_string(),
    };
    format!(
        "<toast{launch}><visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text></binding></visual>{audio}</toast>",
        xml_text(title),
        xml_text(body)
    )
}

/// Text as XML holds it: its markup characters escaped, and the characters XML can't hold (a
/// subject's control characters) left out, as Windows refuses a toast with them.
fn xml_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\t' | '\n' | '\r' => out.push(c),
            c if c < ' ' || matches!(c, '\u{fffe}' | '\u{ffff}') => {}
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_toast_carries_its_link_and_holds_any_text() {
        let xml =
            toast_xml("New mail: <Ana> & \"Bo\"", "Re: 'plans'\u{7}\u{0}\nnext", Some("mailcraft:show?key=a%3A1%3A2%3AINBOX&x=1"), &Sound::Silent);
        assert!(xml.starts_with("<toast launch=\"mailcraft:show?key=a%3A1%3A2%3AINBOX&amp;x=1\" activationType=\"protocol\">"), "{xml}");
        assert!(xml.contains("<text>New mail: &lt;Ana&gt; &amp; &quot;Bo&quot;</text><text>Re: &apos;plans&apos;\nnext</text>"), "{xml}");
        assert!(xml.contains(r#"<audio silent="true"/>"#), "silent when asked");
        assert!(!toast_xml("a", "b", None, &Sound::Silent).contains("launch"));
    }

    /// Issue #308: new mail sounds Windows' New Mail Notification sound when nothing else is
    /// chosen (it came silent, whatever Windows was set to play); a reminder its reminder sound
    /// (#239: the second of two came silent).
    #[test]
    fn new_mail_and_reminders_sound_windows_own_sounds() {
        let xml = toast_xml("Ana Lima", "Sound mix, version 3", None, &Sound::Event("Notification.Mail"));
        assert!(xml.contains(r#"<audio src="ms-winsoundevent:Notification.Mail"/>"#) && !xml.contains("silent"), "{xml}");
        let xml = toast_xml("Standup", "09:00", None, &Sound::Event("Notification.Reminder"));
        assert!(xml.contains(r#"<audio src="ms-winsoundevent:Notification.Reminder"/>"#) && !xml.contains("silent"), "{xml}");
    }

    /// Issue #308: a sound file chosen in Windows' Sounds settings is the toast's, by its
    /// `file:///` address, which Windows plays (it played its own sound for the event instead).
    #[test]
    fn a_chosen_sound_file_is_named_by_its_address() {
        let sound = Sound::File(std::path::PathBuf::from(r"C:\Musik\Glöckchen & Co.wav"));
        let xml = toast_xml("Ana Lima", "Sound mix", None, &sound);
        assert!(xml.contains(r#"<audio src="file:///C:/Musik/Gl%C3%B6ckchen%20%26%20Co.wav"/>"#), "{xml}");
    }

    /// Windows reads the XML (a control character in a subject made it refuse the toast).
    #[test]
    fn windows_reads_every_toast() {
        for (title, body) in [("New mail", "Ana: plans"), ("a\u{1}b", "\u{0}<&>\u{fffe}"), ("", "")] {
            let file = Sound::File(std::path::PathBuf::from(r#"C:\Users\Ana\Music\Glöckchen <1> & "2" #50%.wav"#));
            for sound in [Sound::Silent, Sound::Event("Notification.Mail"), Sound::Event("Notification.Reminder"), file] {
                let doc = XmlDocument::new().unwrap();
                doc.LoadXml(&HSTRING::from(toast_xml(title, body, Some("mailcraft:show"), &sound))).unwrap();
                assert!(ToastNotification::CreateToastNotification(&doc).is_ok(), "{title:?}");
            }
        }
    }
}
