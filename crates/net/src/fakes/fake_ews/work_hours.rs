//! The fake server's user configurations (`GetUserConfiguration`, `UpdateUserConfiguration`,
//! `CreateUserConfiguration`): the calendar's work hours document, kept as given (its
//! `XmlData`, base64), as Exchange keeps Outlook's.

use super::*;

impl Data {
    /// Whether `op` names the calendar's `WorkHours`, the one configuration kept.
    fn work_hours_named(op: &El) -> bool {
        let name = op.find("UserConfigurationName");
        name.and_then(|n| n.attr("Name")) == Some("WorkHours")
            && name.and_then(|n| n.find("DistinguishedFolderId")).and_then(|f| f.attr("Id")) == Some("calendar")
    }

    pub(super) fn get_user_configuration(&self, op: &El) -> String {
        if op.find("UserConfigurationName").and_then(|n| n.attr("Name")) == Some("CategoryList")
            && let Some(data) = &self.category_list
        {
            return ok(format!("<m:UserConfiguration><t:XmlData>{data}</t:XmlData></m:UserConfiguration>"));
        }
        match &self.work_hours {
            Some(data) if Self::work_hours_named(op) => ok(format!("<m:UserConfiguration><t:XmlData>{data}</t:XmlData></m:UserConfiguration>")),
            _ => err("ErrorItemNotFound"),
        }
    }

    /// Update one there is, or create one there isn't, as Exchange refuses the other way round.
    pub(super) fn put_user_configuration(&mut self, op: &El, create: bool) -> String {
        if !Self::work_hours_named(op) {
            return err("ErrorAccessDenied");
        }
        if create == self.work_hours.is_some() {
            return err(if create { "ErrorItemSave" } else { "ErrorItemNotFound" });
        }
        let Some(data) = op.find("XmlData").map(|x| x.text.trim().to_string()) else { return err("ErrorInvalidRequest") };
        if mailcraft_mime::decode_base64(&data).is_none() {
            return err("ErrorInvalidRequest");
        }
        self.work_hours = Some(data);
        ok(String::new())
    }
}
