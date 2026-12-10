//! How many messages are downloaded ahead to read offline, and the largest so downloaded, as
//! `account.keepMail`, an organisation's profile and the saved settings give them.

use mailcraft_model::OFFLINE_ALL;
use serde_json::Value;

/// The most messages of each folder downloaded ahead, as a count (All is more).
const OFFLINE_MAX: u32 = 100_000;

/// The largest size limit for messages downloaded ahead, in MB (0 is none).
const OFFLINE_MB_MAX: u32 = 64;

/// `keepOffline` as given: `"all"` ([`OFFLINE_ALL`], kept as that number), or how many, up to
/// [`OFFLINE_MAX`]. `None`: neither.
pub fn offline_count(v: &Value) -> Option<u32> {
    if v.as_str() == Some("all") {
        return Some(OFFLINE_ALL);
    }
    let n = count(v)?;
    Some(if n == u64::from(OFFLINE_ALL) { OFFLINE_ALL } else { u32::try_from(n.min(u64::from(OFFLINE_MAX))).unwrap_or(OFFLINE_MAX) })
}

/// `keepOfflineMb` as given: up to [`OFFLINE_MB_MAX`] (0: any size). `None`: not a count.
pub fn offline_mb(v: &Value) -> Option<u32> {
    count(v).map(|n| u32::try_from(n.min(u64::from(OFFLINE_MB_MAX))).unwrap_or(OFFLINE_MB_MAX))
}

/// A count: a whole number, written with a point or not (`20.0`). Not one with a fraction:
/// `0.5` MB was taken as 0, no limit at all.
fn count(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_f64().filter(|f| *f >= 0.0 && f.is_finite() && f.fract() == 0.0).map(|f| f as u64))
}

/// `keepOffline` read as `account.keepMail` takes it: an organisation's `"all"` was refused,
/// and a count past a `u32` too.
pub(super) fn checked_offline<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    let read = <Value as serde::Deserialize>::deserialize(d)?;
    offline_count(&read).ok_or_else(|| serde::de::Error::custom("a count of messages, or \"all\""))
}

/// `keepOfflineMb` read as `account.keepMail` takes it: one past 64 was kept as it was, which
/// none of the choices in Options is, and one past a `u32` refused.
pub(super) fn checked_offline_mb<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    let read = <Value as serde::Deserialize>::deserialize(d)?;
    offline_mb(&read).ok_or_else(|| serde::de::Error::custom("a size in MB"))
}
