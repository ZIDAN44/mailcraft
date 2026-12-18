//! Automatic replies on Microsoft 365: read from the mailbox's settings and written there.

use super::*;

impl Client {
    /// The automatic replies.
    pub fn vacation(&self) -> Result<mailcraft_model::job::Vacation> {
        let v = self.get("/me/mailboxSettings/automaticRepliesSetting")?;
        let status = v.get("status").and_then(Value::as_str).unwrap_or("disabled").to_ascii_lowercase();
        let scheduled = status == "scheduled";
        // To the second, as Outlook schedules them (issue #330), in the zone they're given in
        // (UTC unless asked otherwise).
        let at = |k: &str| {
            let d = v.get(k)?;
            let local = mailcraft_jmap::utc_date(d.get("dateTime").and_then(Value::as_str)?)?;
            let zone = d.get("timeZone").and_then(Value::as_str).and_then(mailcraft_model::dates::zone::Zone::named);
            scheduled.then(|| zone.unwrap_or(mailcraft_model::dates::zone::Zone::UTC).to_utc(local))
        };
        let (start, end) = (at("scheduledStartDateTime"), at("scheduledEndDateTime"));
        let day = |t: i64| mailcraft_model::dates::day_string(t.div_euclid(86_400));
        let message = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default();
        let (inside, outside_html) = (message("internalReplyMessage"), message("externalReplyMessage"));
        let (text, external) = (crate::exchange::reply_text(inside), crate::exchange::reply_text(outside_html));
        let outside = match v.get("externalAudience").and_then(Value::as_str).unwrap_or("all").to_ascii_lowercase().as_str() {
            "none" => "none",
            "contactsonly" => "known",
            _ => "",
        };
        Ok(mailcraft_model::job::Vacation {
            enabled: status != "disabled",
            subject: String::new(),
            external: (!external.is_empty() && external != text).then_some(external),
            outside: outside.to_string(),
            text,
            from: start.map(day),
            until: end.map(|t| day(t.saturating_sub(1))),
            starts: start.map(mailcraft_model::dates::utc_stamp),
            ends: end.map(mailcraft_model::dates::utc_stamp),
            formatted: crate::exchange::reply_formatted(inside) || crate::exchange::reply_formatted(outside_html),
            ..Default::default()
        })
    }

    pub fn set_vacation(&self, v: &mailcraft_model::job::Vacation) -> Result<()> {
        let bound = |exact: &Option<String>, day: &Option<String>, at: &str| crate::exchange::reply_bound(exact.as_deref(), day.as_deref(), at);
        let (start, end) = (bound(&v.starts, &v.from, "00:00:00"), bound(&v.ends, &v.until, "23:59:59"));
        let dated = start.is_some() || end.is_some();
        let audience = match v.outside.as_str() {
            "none" => "none",
            "known" => "contactsOnly",
            _ => "all",
        };
        // The messages as the server keeps them now: their formatting stays while their words do
        // (unread, nothing is written: they'd go as plain text). With no one outside answered and
        // no reply for outside given, the server's stays (inside's was written over it).
        let now = self.get("/me/mailboxSettings/automaticRepliesSetting")?;
        let has = |k: &str| now.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        let kept = |k: &str, text: &str| {
            if k == "externalReplyMessage" && v.outside == "none" && v.external.is_none() {
                has(k)
            } else {
                crate::exchange::reply_kept(&has(k), text)
            }
        };
        let mut s = json!({
            "status": if !v.enabled { "disabled" } else if dated { "scheduled" } else { "alwaysEnabled" },
            "externalAudience": audience,
            "internalReplyMessage": kept("internalReplyMessage", &v.text),
            "externalReplyMessage": kept("externalReplyMessage", v.external_text()),
        });
        if v.enabled && dated {
            // From the first moment to the last (open ends far off), in UTC.
            let utc = |t: i64| json!({"dateTime": mailcraft_model::dates::utc_date_time(t), "timeZone": "UTC"});
            s["scheduledStartDateTime"] = utc(start.unwrap_or(946_684_800));
            s["scheduledEndDateTime"] = utc(end.unwrap_or(4_102_444_799));
        }
        let body = serde_json::to_vec(&json!({ "automaticRepliesSetting": s })).map_err(|e| NetError::Protocol(e.to_string()))?;
        self.send_raw("PATCH", "/me/mailboxSettings", "application/json", body).map(|_| ())
    }
}
