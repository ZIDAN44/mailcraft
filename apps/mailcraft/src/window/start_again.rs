//! Starting again when the window couldn't open for a reason a new start gets past (Linux and
//! the BSDs), rather than ending with a message:
//!
//! - **The Wayland compositor isn't ready yet.** A session restored at sign-in (KDE's) can start
//!   MailCraft before its compositor answers: the connection breaks before any window exists,
//!   "Broken pipe (os error 32)", while creating the event loop or the window. ArtCraft's launcher
//!   found it (581a799). MailCraft starts again a second later, three times at most.
//! - **No graphics adapter can show the window.** wgpu draws with Vulkan, OpenGL 3.3 or OpenGL ES
//!   3.0; a GPU whose driver has none of them (Intel's Ironlake graphics has OpenGL 2.1 alone)
//!   failed "to create surface for any enabled backend". VectorCraft found it (83a8e775d).
//!   MailCraft starts once more on Mesa's software renderer (`LIBGL_ALWAYS_SOFTWARE`), which
//!   draws OpenGL on the processor; not when `WGPU_BACKEND` or `WGPU_ADAPTER_NAME` chooses, nor
//!   when it's already on it. The log says so, as it says when Windows draws with WARP.
//!
//! The new start replaces this process (same process id: an AppImage keeps its files mounted),
//! with the same arguments: winit makes one event loop a process, so a second `run_native` here
//! can't. What this one had open (the data files, the socket later launches knock at) closes
//! with it.

/// How many times a start the compositor wasn't ready for starts again.
const WAYLAND_TRIES: u8 = 3;
/// How long a start waits for the compositor before starting again.
#[cfg(all(unix, not(target_os = "macos")))]
const WAYLAND_WAIT: std::time::Duration = std::time::Duration::from_secs(1);
/// The starts again left, carried to the new start (MailCraft's own: nothing else reads it).
#[cfg(all(unix, not(target_os = "macos")))]
const WAYLAND_TRIES_ENV: &str = "MAILCRAFT_WAYLAND_TRIES_LEFT";
/// Set on the start made on Mesa's software renderer, so it's made once.
#[cfg(all(unix, not(target_os = "macos")))]
const SOFTWARE_ENV: &str = "MAILCRAFT_GPU_SOFTWARE";

/// Why the window couldn't open, as far as starting again goes.
#[derive(Debug, PartialEq, Eq)]
enum Failed {
    /// winit couldn't make its event loop or the window: what it said.
    Windowing(String),
    /// The graphics couldn't start.
    Graphics,
    /// Anything else.
    Other,
}

impl Failed {
    #[cfg(all(unix, not(target_os = "macos")))]
    fn of(e: &eframe::Error) -> Failed {
        match e {
            eframe::Error::Winit(_) | eframe::Error::WinitEventLoop(_) => Failed::Windowing(e.to_string()),
            eframe::Error::Wgpu(_) => Failed::Graphics,
            _ => Failed::Other,
        }
    }
}

/// What this start knows of the ones before it, and of what the user chose.
#[derive(Debug, Default, PartialEq, Eq)]
struct Before {
    /// The starts again left for the compositor (`None`: this is the first start).
    wayland_left: Option<u8>,
    /// This start is on Mesa's software renderer already (made so, or the user's choice).
    software: bool,
    /// The user chose the graphics backend or adapter.
    chosen: bool,
}

impl Before {
    #[cfg(all(unix, not(target_os = "macos")))]
    fn from_env() -> Before {
        let set = |name: &str| std::env::var_os(name).is_some_and(|v| !v.is_empty());
        Before {
            wayland_left: std::env::var(WAYLAND_TRIES_ENV).ok().map(|v| tries_left(&v)),
            software: set(SOFTWARE_ENV) || set("LIBGL_ALWAYS_SOFTWARE"),
            chosen: set("WGPU_BACKEND") || set("WGPU_ADAPTER_NAME"),
        }
    }
}

/// The starts again left, as the start before wrote them: none for what can't be read, and no
/// more than there are.
fn tries_left(written: &str) -> u8 {
    written.trim().parse::<u8>().map_or(0, |n| n.min(WAYLAND_TRIES))
}

/// A start again, and what it's made with.
#[derive(Debug, PartialEq, Eq)]
enum Again {
    /// After a wait, with this many starts again left after it.
    Wayland { left: u8 },
    /// On Mesa's software renderer.
    Software,
}

/// What follows a window that couldn't open for `failed`.
fn again(failed: &Failed, before: &Before) -> Option<Again> {
    match failed {
        // winit keeps the cause to itself: its words are all there is to go by.
        Failed::Windowing(why) if why.contains("Broken pipe") => {
            let left = before.wayland_left.unwrap_or(WAYLAND_TRIES);
            left.checked_sub(1).map(|left| Again::Wayland { left })
        }
        Failed::Graphics if !before.software && !before.chosen => Some(Again::Software),
        _ => None,
    }
}

/// After a window that couldn't open for `e`: MailCraft started again in this process's place
/// where a new start can get past it, else (or when it couldn't be) why, to be said.
#[cfg(all(unix, not(target_os = "macos")))]
pub fn or_why(e: &eframe::Error) -> String {
    let failed = Failed::of(e);
    let why = e.to_string();
    if let Some(again) = again(&failed, &Before::from_env()) {
        log::error!("the window couldn't open: {why}");
        let e = start(&again);
        log::error!("MailCraft couldn't start again: {e}");
    }
    if failed == Failed::Graphics && std::env::var_os(SOFTWARE_ENV).is_some() { format!("{why} (on Mesa's software renderer too)") } else { why }
}

/// Takes what a start again set for MailCraft alone out of the environment of `cmd`, a program it
/// starts: a browser or a picture viewer opened from it drew on the processor too, and so did
/// MailCraft itself once an update had restarted it. `LIBGL_ALWAYS_SOFTWARE` of the user's own
/// stays.
#[cfg(all(unix, not(target_os = "macos")))]
pub fn without_ours(cmd: &mut std::process::Command) {
    without(cmd, ours());
}

/// Whether this start has something set for it alone ([`without_ours`]).
#[cfg(all(unix, not(target_os = "macos")))]
pub fn has_ours() -> bool {
    ours() || std::env::var_os(WAYLAND_TRIES_ENV).is_some()
}

/// Whether this start was made on Mesa's software renderer by the one before.
#[cfg(all(unix, not(target_os = "macos")))]
fn ours() -> bool {
    std::env::var_os(SOFTWARE_ENV).is_some()
}

#[cfg(all(unix, not(target_os = "macos")))]
fn without(cmd: &mut std::process::Command, software: bool) {
    cmd.env_remove(WAYLAND_TRIES_ENV);
    if software {
        cmd.env_remove(SOFTWARE_ENV).env_remove("LIBGL_ALWAYS_SOFTWARE");
    }
}

/// Starts MailCraft again as `again` says, in this process's place; back only when it couldn't.
#[cfg(all(unix, not(target_os = "macos")))]
fn start(again: &Again) -> std::io::Error {
    use std::os::unix::process::CommandExt as _;
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(e) => return e,
    };
    let mut c = std::process::Command::new(exe);
    c.args(std::env::args_os().skip(1));
    match again {
        Again::Wayland { left } => {
            let more = if *left == 0 { "the last time".to_string() } else { format!("{left} more after it at most") };
            log::warn!("the Wayland compositor wasn't ready: starting again in a second ({more})");
            c.env(WAYLAND_TRIES_ENV, left.to_string());
        }
        Again::Software => {
            log::warn!("no graphics adapter could show the window: starting again on Mesa's software renderer, which draws on the processor");
            c.env("LIBGL_ALWAYS_SOFTWARE", "1").env(SOFTWARE_ENV, "1");
        }
    }
    log::logger().flush();
    if matches!(again, Again::Wayland { .. }) {
        std::thread::sleep(WAYLAND_WAIT);
    }
    c.exec()
}

#[cfg(test)]
mod tests;
