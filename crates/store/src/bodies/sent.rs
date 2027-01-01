//! Copies of sent messages on their way to Sent Items: kept on this computer until the server
//! has them (issue #617: one lost on its way there was kept nowhere).

use super::*;

/// A sent message's copy the server doesn't have yet (its source is stored next to it as
/// `<id>.eml`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SentCopy {
    pub id: u64,
    /// The folder it goes in; `None` for the account's Sent Items.
    #[serde(default)]
    pub folder: Option<String>,
    /// When it was sent (Unix seconds).
    #[serde(default)]
    pub sent: i64,
    /// How many times it was put there without the server saying it has it.
    #[serde(default)]
    pub tries: u32,
    /// Not tried again until then (Unix seconds).
    #[serde(default)]
    pub not_before: i64,
    /// The user was told it isn't there yet.
    #[serde(default)]
    pub said: bool,
}

impl Store {
    pub(super) fn sent_copies_dir(&self, account: &str) -> PathBuf {
        self.account_dir(account).join("sent-copies")
    }

    /// Keep a sent message's copy until the server has it. Its source is what says it's there:
    /// without its bookkeeping it's put there all the same ([`Self::sent_copies`]).
    pub fn sent_copy_add(&self, account: &str, copy: &SentCopy, raw: &[u8]) -> Result<()> {
        self.files.write(&self.sent_copies_dir(account).join(format!("{}.eml", copy.id)), raw)?;
        if let Err(e) = self.sent_copy_update(account, copy) {
            log::warn!("{account}: a sent message's copy is kept without what's known of it: {e}");
        }
        Ok(())
    }

    /// Update a kept copy's bookkeeping (tries, when the next is).
    pub fn sent_copy_update(&self, account: &str, copy: &SentCopy) -> Result<()> {
        self.write_json(&self.sent_copies_dir(account).join(format!("{}.json", copy.id)), copy)
    }

    /// The copies kept, oldest first. One whose bookkeeping is damaged or missing goes to Sent
    /// Items as if just sent: passed over, it stayed on this computer for good, and nowhere else.
    pub fn sent_copies(&self, account: &str) -> Vec<SentCopy> {
        let mut copies: Vec<SentCopy> = self
            .files
            .list(&self.sent_copies_dir(account))
            .iter()
            .filter_map(|(name, _)| name.strip_suffix(".eml")?.parse().ok())
            .map(|id| {
                let kept = self.files.read(&self.sent_copies_dir(account).join(format!("{id}.json"))).ok();
                let copy: Option<SentCopy> = kept.and_then(|b| serde_json::from_slice(&b).ok());
                SentCopy { id, ..copy.unwrap_or_default() }
            })
            .collect();
        copies.sort_by_key(|c| (c.sent, c.id));
        copies
    }

    /// A kept copy's source; `None` when it isn't there, or can't be read.
    pub fn sent_copy_raw(&self, account: &str, id: u64) -> Option<Vec<u8>> {
        self.files.read(&self.sent_copies_dir(account).join(format!("{id}.eml"))).ok()
    }

    /// The server has it: kept no more. The source goes first, as without it there's no copy to
    /// put there; one that can't go is looked for there again, and goes then.
    pub fn sent_copy_remove(&self, account: &str, id: u64) -> Result<()> {
        for ext in ["eml", "json"] {
            let path = self.sent_copies_dir(account).join(format!("{id}.{ext}"));
            match self.files.remove_file(&path) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(io_err(&path)(e)),
                _ => {}
            }
        }
        Ok(())
    }
}
