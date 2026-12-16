//! Microsoft Graph: a rule's copy told from one another computer made (issue #494), by its
//! Message-ID.

use super::*;

impl Client {
    /// A folder's messages of this Message-ID (without its angle brackets), each with when it was
    /// made, before its id.
    pub(crate) fn of_message_id(&self, folder: &str, message_id: &str) -> Result<Vec<(String, String)>> {
        let filter = format!("internetMessageId eq '<{}>'", message_id.replace('\'', "''"));
        let path =
            format!("/me/mailFolders/{}/messages?$filter={}&$select=id,internetMessageId,createdDateTime&$top=16", seg(folder), http::pct(&filter));
        let v = self.in_folder(folder, || self.get(&path))?;
        let text = |m: &Value, k: &str| m.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        Ok(v.get("value")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|m| text(m, "internetMessageId").trim_matches(['<', '>']) == message_id)
            .map(|m| (text(m, "createdDateTime"), text(m, "id")))
            .filter(|(_, id)| !id.is_empty())
            .collect())
    }

    /// Take a copy out of `folder`; the server can still get it back.
    pub(crate) fn remove_copy(&self, folder: &str, id: &str) -> Result<()> {
        self.in_folder(folder, || self.send_raw("DELETE", &format!("/me/messages/{}", seg(id)), "application/json", Vec::new())).map(drop)
    }
}
