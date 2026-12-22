use super::*;

/// winit's words when the compositor broke the connection, as KDE's restored session and a
/// socket that closes at once (in WSL) give them: making the event loop, or the window.
const LOOP_BROKE: &str = "winit EventLoopError: os error at /home/u/.cargo/git/checkouts/winit-0b02aa607dc0343f/0a5c099/src/platform_impl/linux/wayland/event_loop/mod.rs:93: Backend error: Io error: Broken pipe (os error 32)";
const WINDOW_BROKE: &str = "winit error: os error at /home/u/.cargo/git/checkouts/winit-0b02aa607dc0343f/0a5c099/src/platform_impl/linux/wayland/window/mod.rs:206: Backend error: Io error: Broken pipe (os error 32)";

/// A compositor not ready yet: three starts again, a second apart, then the message.
#[test]
fn a_compositor_not_ready_yet_is_waited_for_three_times() {
    let first = Before::default();
    assert_eq!(again(&Failed::Windowing(LOOP_BROKE.into()), &first), Some(Again::Wayland { left: 2 }));
    assert_eq!(again(&Failed::Windowing(WINDOW_BROKE.into()), &first), Some(Again::Wayland { left: 2 }));
    let later = |left| Before { wayland_left: Some(left), ..Before::default() };
    assert_eq!(again(&Failed::Windowing(LOOP_BROKE.into()), &later(2)), Some(Again::Wayland { left: 1 }));
    assert_eq!(again(&Failed::Windowing(LOOP_BROKE.into()), &later(1)), Some(Again::Wayland { left: 0 }));
    assert_eq!(again(&Failed::Windowing(LOOP_BROKE.into()), &later(0)), None, "the last start says why");
}

/// Another windowing failure (no display at all, a refused connection) is said at once: a new
/// start fails the same way.
#[test]
fn other_windowing_failures_arent_started_again() {
    for why in ["winit EventLoopError: neither WAYLAND_DISPLAY nor DISPLAY is set", "Backend error: Io error: Connection refused (os error 111)", ""]
    {
        assert_eq!(again(&Failed::Windowing(why.into()), &Before::default()), None, "{why}");
    }
    assert_eq!(again(&Failed::Other, &Before::default()), None);
}

/// No adapter that can show the window: once more on Mesa's software renderer, unless it's
/// that start already, or the user chose the renderer.
#[test]
fn no_adapter_starts_once_on_the_software_renderer() {
    assert_eq!(again(&Failed::Graphics, &Before::default()), Some(Again::Software));
    assert_eq!(again(&Failed::Graphics, &Before { software: true, ..Before::default() }), None);
    assert_eq!(again(&Failed::Graphics, &Before { chosen: true, ..Before::default() }), None);
}

/// What a start knows of the one before it comes in its environment; a count it can't read, or
/// a larger one than there is, gives it no more starts again than there are.
#[test]
fn the_starts_left_are_read_back() {
    assert_eq!(tries_left("2"), 2);
    assert_eq!(tries_left("200"), WAYLAND_TRIES);
    assert_eq!(tries_left("x"), 0);
}

/// What MailCraft set for its own new start isn't passed on to the programs it opens; a software
/// renderer the user chose for everything is.
#[cfg(all(unix, not(target_os = "macos")))]
#[test]
fn programs_opened_dont_get_the_software_renderer() {
    let removed = |software: bool| {
        let mut cmd = std::process::Command::new("true");
        without(&mut cmd, software);
        cmd.get_envs().filter(|(_, v)| v.is_none()).map(|(k, _)| k.to_string_lossy().into_owned()).collect::<Vec<_>>()
    };
    assert_eq!(removed(true), ["LIBGL_ALWAYS_SOFTWARE", SOFTWARE_ENV, WAYLAND_TRIES_ENV]);
    assert_eq!(removed(false), [WAYLAND_TRIES_ENV]);
}
