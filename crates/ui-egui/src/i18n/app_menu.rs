//! The words of the Mac's menu bar MailCraft puts in place (its application menu, File, and the
//! Edit menu a file dialog has), in the window's language: they were English whatever the window's
//! (WordCraft found its own About stayed English, 9e68fdb7). The desktop app builds the menu and
//! asks for them here.

/// A menu bar item, in the window's language: `english` as the desktop app names it (one this
/// doesn't know comes back as it is).
pub fn app_menu_word(english: &str) -> String {
    let word = match english {
        "About MailCraft" => tl!("About MailCraft"),
        "Services" => tl!("Services"),
        "Hide MailCraft" => tl!("Hide MailCraft"),
        "Hide others" => tl!("Hide others"),
        "Show all" => tl!("Show all"),
        "Quit MailCraft" => tl!("Quit MailCraft"),
        "File" => tl!("File"),
        "Close" => tl!("Close"),
        "Edit" => tl!("Edit"),
        "Undo" => tl!("Undo"),
        "Redo" => tl!("Redo"),
        "Cut" => tl!("Cut"),
        "Copy" => tl!("Copy"),
        "Paste" => tl!("Paste"),
        "Select all" => tl!("Select all"),
        other => other,
    };
    word.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{Lang, set_current};

    /// Every word of the menu bar comes back in the window's language.
    #[test]
    fn the_menu_bar_speaks_the_windows_language() {
        set_current(Lang::from_code("de").expect("German"));
        assert_eq!(app_menu_word("About MailCraft"), "Über MailCraft");
        assert_eq!(app_menu_word("Quit MailCraft"), "MailCraft beenden");
        assert_eq!(app_menu_word("Hide others"), "Andere ausblenden");
        assert_eq!(app_menu_word("Redo"), "Wiederholen");
        for english in [
            "About MailCraft",
            "Services",
            "Hide MailCraft",
            "Hide others",
            "Show all",
            "Quit MailCraft",
            "File",
            "Close",
            "Edit",
            "Undo",
            "Redo",
            "Cut",
            "Copy",
            "Paste",
            "Select all",
        ] {
            assert_ne!(app_menu_word(english), english, "{english} is English in German");
        }
        assert_eq!(app_menu_word("Something else"), "Something else");
        set_current(Lang::EN);
    }
}
