//! The session: a new data file (issue #360), as Outlook's New Outlook Data File: a mailbox of its
//! own on this computer, with no server, its file where the user asked for it and Deleted Items in
//! it. Mail moved or copied there is kept there, off any server, and the file is the user's: the
//! mailbox removed, it stays where it is.

use std::path::Path;

use mailcraft_model::{Folder, FolderRole};

use super::*;

impl Session {
    /// A new data file at `path`: an account on this computer named after it, its mail kept in
    /// that file from now on. Refused, and nothing made, for a name that isn't a MailCraft data
    /// file's, a file there already, or a folder that isn't there or can't be written.
    pub fn new_data_file(&mut self, path: &str) -> CmdResult {
        let path = data_file_path(path)?;
        let Some(store) = self.store.clone() else { return Err(CmdError::Failed("MailCraft keeps no data files here".into())) };
        let id = self.new_account_id();
        self.data_file_account(&id, path);
        // Named, then made this account's; an account made for nothing goes again. Its file is
        // only ever the new one: a file there already is refused before it's named.
        let made = store.new_in_place(&id, Path::new(path)).and_then(|file| store.take_on_in_place(&id).map(|_| file).map_err(|e| e.to_string()));
        let file = match made {
            Ok(file) => file,
            Err(why) => {
                let _ = self.drop_account(&id, Leaves::Nothing);
                return Err(CmdError::Failed(format!("the data file can't be made: {why}")));
            }
        };
        let trash = Folder {
            account: id.clone(),
            path: "Deleted Items".into(),
            delimiter: Some('/'),
            role: FolderRole::Trash,
            selectable: true,
            ..Default::default()
        };
        if let Err(e) = store.save_folders(&id, std::slice::from_ref(&trash)) {
            let _ = self.drop_account(&id, Leaves::Nothing);
            return Err(CmdError::Failed(format!("the data file can't be made: {e}")));
        }
        if let Some(a) = self.account_mut(&id) {
            a.folders = vec![trash];
            a.status = SyncStatus::Offline;
        }
        Ok(serde_json::json!({ "account": id, "dataFile": file.display().to_string() }))
    }
}
