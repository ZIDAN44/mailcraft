//! Folders' lists for reading done away from the session, on a thread of its own (an AI agent's
//! search over every folder, issue #255): one in the cache is taken as it is there, any other is
//! read from the store by whoever does the work.

use super::*;

/// A folder's list, had already or still to read.
pub(crate) struct FolderAside {
    pub(crate) account: String,
    pub(crate) folder: String,
    had: Option<Vec<SharedSummary>>,
}

impl FolderAside {
    /// The folder with this list, whatever else it holds.
    pub(crate) fn of(account: String, folder: String, list: Vec<SharedSummary>) -> FolderAside {
        FolderAside { account, folder, had: Some(list) }
    }

    /// Whether its list is still to be read: what time spent on it can be saved on.
    pub(crate) fn to_read(&self) -> bool {
        self.had.is_none()
    }

    /// Its messages, read from `store` when they weren't had (waiting for its read marks still
    /// being written); `None` when they can't be read.
    pub(crate) fn list(&mut self, store: Option<&Store>) -> Option<Vec<SharedSummary>> {
        if let Some(had) = self.had.take() {
            return Some(had);
        }
        match store?.load_folder(&self.account, &self.folder) {
            Ok(f) => Some(f.messages),
            Err(e) => {
                log::warn!("a folder's list couldn't be read: {e}");
                None
            }
        }
    }
}

impl Session {
    /// These folders (account, path), for reading done elsewhere: nothing is read here.
    pub(crate) fn folders_aside(&self, folders: impl IntoIterator<Item = (String, String)>) -> Vec<FolderAside> {
        folders
            .into_iter()
            .map(|at| {
                let had = self.cache.get(&at).map(|f| f.messages.clone());
                FolderAside { account: at.0, folder: at.1, had }
            })
            .collect()
    }
}
