//! Issue #444: the CLI counts weeks from the first day chosen in the app, as the app does:
//! `search received:thisweek` run through the binary finds the sample's mail on a day that's in
//! this week from that day, and not from Monday (or the other way round, on a Sunday).

use std::path::Path;
use std::process::Command;

use chrono::{Datelike, Local, TimeZone};
use mailcraft_engine::store::Store;

/// The first day to choose, the time to seed the sample at (its newest mail is 12 minutes
/// earlier, at noon on a day this week has from that first day or from Monday), and whether
/// this week from that first day (not Monday's) has it.
fn week_edge() -> (u32, i64, bool) {
    let today = Local::now().date_naive();
    let sunday = today.weekday().num_days_from_monday() == 6;
    // Not a Sunday: weeks from tomorrow's weekday start six days ago, before Monday's. A Sunday:
    // weeks from Sunday start today, and yesterday is in Monday's week alone.
    let (first, day) = if sunday {
        (6, today.pred_opt().unwrap())
    } else {
        (today.succ_opt().unwrap().weekday().num_days_from_monday(), today - chrono::Days::new(6))
    };
    let noon = Local.from_local_datetime(&day.and_hms_opt(12, 0, 0).unwrap()).earliest().unwrap().timestamp();
    (first, noon + 12 * 60, !sunday)
}

fn found(data: &Path) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_mailcraft-cli")).arg("--data").arg(data).args(["search", "received:thisweek"]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).lines().next().unwrap_or_default().to_string()
}

#[test]
fn a_search_counts_weeks_from_the_apps_first_day() {
    let (first, seed_at, from_first) = week_edge();
    let data = std::env::temp_dir().join(format!("mailcraft-cli-first-day-run-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    {
        let store = Store::open_packed(&data, data.join(mailcraft_engine::store::location::FILES_FOLDER)).unwrap();
        let offset = Local.timestamp_opt(seed_at, 0).unwrap().offset().local_minus_utc();
        mailcraft_engine::sample::seed_if_empty_at(&store, seed_at, i64::from(offset)).unwrap();
    }
    let monday = found(&data);
    std::fs::write(data.join("ui.json"), format!(r#"{{"prefs": {{"firstDay": {first}}}}}"#)).unwrap();
    let chosen = found(&data);
    let _ = std::fs::remove_dir_all(&data);
    let (with, without) = if from_first { (chosen, monday) } else { (monday, chosen) };
    assert_eq!(without, "0 results", "first day {first}");
    assert_ne!(with, "0 results", "first day {first}");
}
