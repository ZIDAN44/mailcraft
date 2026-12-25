//! Windows notifications under MailCraft's own name and icon.
//!
//! A toast is shown for an application user model id (AUMID). Without one, notify-rust uses
//! PowerShell's, so the toast says "Windows PowerShell". An unpackaged app gives Windows its
//! name and icon under `HKCU\Software\Classes\AppUserModelId\<id>`; the Start menu shortcut the
//! installer makes carries the same id. Writing that per-user key needs no rights; it's done
//! when the first notification is shown (the icon file lives in MailCraft's data folder).
//!
//! A toast is MailCraft's own (`shown.rs`), carrying a `mailcraft:` link a click starts
//! (`link.rs`), so one clicked in the notification centre comes back to MailCraft too (#273).

mod link;
mod shortcut;
mod shown;
mod sound;
pub use shown::{POWERSHELL, show};
pub use sound::for_toast;

/// MailCraft's id: also the Linux app id and the macOS bundle id.
pub const APP_ID: &str = mailcraft_ui_egui::APP_ID;

/// Whether an installed MailCraft has made Windows know [`APP_ID`]: its Start menu shortcut
/// (the installer's, for everyone or for this user) carries it. A portable copy, which writes
/// nothing to the registry, shows its notifications under that name then; Windows shows a toast
/// for an id known from the registry alone unreliably (often not at all, or under the bare id).
/// One from before 0.36 carries the id MailCraft had then: a toast sent under this one was
/// dropped, with no sound and nothing said (issue #467).
pub fn installed() -> bool {
    known_from(["ProgramData", "APPDATA"].into_iter().filter_map(std::env::var_os).map(std::path::PathBuf::from))
}

/// Whether the Start menu under any of these folders has MailCraft's shortcut with its id.
fn known_from(bases: impl IntoIterator<Item = std::path::PathBuf>) -> bool {
    let link = r"Microsoft\Windows\Start Menu\Programs\MailCraft.lnk";
    bases.into_iter().any(|b| shortcut::app_id(&b.join(link)).is_some_and(|id| id.eq_ignore_ascii_case(APP_ID)))
}

/// Run as [`APP_ID`] when MailCraft's toasts go out under it (`portable`: only when an installed
/// MailCraft has made Windows know it, as [`installed`] says): Windows hands a toast's click to
/// the program running under its id, and one started otherwise than from the Start menu's
/// shortcut (a portable copy, a link opened) ran under none, so a click on its notification did
/// nothing (issue #273). Before the window opens, so it's grouped under that id too.
pub fn claim(portable: bool) {
    if portable && !installed() {
        return;
    }
    if let Err(e) = winsafe::SetCurrentProcessExplicitAppUserModelID(APP_ID) {
        log::warn!("notifications: MailCraft didn't take its app id ({e}): a click on one may do nothing");
    }
}

/// Whether a toast's `mailcraft:` link reaches the MailCraft on the data folder `root`, and
/// Windows starts it from a toast (`link.rs`).
pub fn link_ready(root: &std::path::Path) -> bool {
    link::link_reaches(root) && link::launcher_takes_links()
}

/// The icon shown on MailCraft's notifications.
const ICON: &[u8] = include_bytes!("../../../../assets/app-icon/hicolor/256x256/apps/io.github.zidan44.MailCraft.png");

/// Whether toasts can use [`APP_ID`]: registered once, when the first one is shown.
pub fn registered() -> bool {
    static DONE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *DONE.get_or_init(|| match try_register(mailcraft_engine::store::default_root().as_deref()) {
        Ok(()) => true,
        Err(e) => {
            log::warn!("notifications will show under PowerShell's name: {e}");
            false
        }
    })
}

fn try_register(data: Option<&std::path::Path>) -> Result<(), String> {
    let key = windows_registry::CURRENT_USER.create(format!(r"Software\Classes\AppUserModelId\{APP_ID}")).map_err(|e| e.to_string())?;
    key.set_string("DisplayName", "MailCraft").map_err(|e| e.to_string())?;
    if let Some(dir) = data {
        let icon = dir.join("notification-icon.png");
        if std::fs::read(&icon).ok().as_deref() != Some(ICON) {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            std::fs::write(&icon, ICON).map_err(|e| e.to_string())?;
        }
        key.set_string("IconUri", icon.to_string_lossy()).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Issue #467: an older installed MailCraft's shortcut carries the id it had until 0.36, which
    /// was taken for this one's, and Windows dropped a portable copy's notifications.
    #[test]
    fn a_shortcut_counts_only_with_mailcrafts_id() {
        let base = std::env::temp_dir().join(format!("mailcraft-shortcut-{}", std::process::id()));
        let menu = base.join(r"Microsoft\Windows\Start Menu\Programs");
        std::fs::create_dir_all(&menu).unwrap();
        let known = || known_from([std::path::PathBuf::from(r"C:\no such"), base.clone()]);
        assert!(!known(), "none there");
        for (id, ours) in [(Some("ai.storyteller.mailcraft"), false), (None, false), (Some(APP_ID), true)] {
            std::fs::write(menu.join("MailCraft.lnk"), shortcut::tests::shortcut(id)).unwrap();
            assert_eq!(known(), ours, "{id:?}");
        }
        let _ = std::fs::remove_dir_all(&base);
    }
}
