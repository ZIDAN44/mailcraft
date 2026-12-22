use super::*;

/// An app that copied and hangs holds a paste up once, not once for each kind of content asked
/// for, nor again at the next Ctrl+V; once it has answered, the clipboard is read again.
#[test]
fn a_stuck_app_holds_a_paste_up_once() {
    static WAITING: AtomicUsize = AtomicUsize::new(0);
    let wait = Duration::from_millis(200);
    let (answer, stuck) = std::sync::mpsc::channel::<()>();
    let from = Instant::now();
    assert_eq!(within(wait, &WAITING, move || stuck.recv().ok().map(|()| 1)), None);
    for _ in 0..20 {
        assert_eq!(within(wait, &WAITING, || Some(2)), None, "turned away while one is unanswered");
    }
    assert!(from.elapsed() < wait * 5, "{:?}", from.elapsed());
    answer.send(()).unwrap();
    while WAITING.load(Ordering::Acquire) > 0 {
        assert!(from.elapsed() < Duration::from_secs(60), "never over");
        std::thread::yield_now();
    }
    assert_eq!(within(Duration::from_secs(60), &WAITING, || Some(3)), Some(3));
    assert_eq!(within(Duration::from_secs(60), &WAITING, || None::<u8>), None);
    assert_eq!(within(Duration::from_secs(60), &WAITING, || Some(4)), Some(4), "one with nothing to give is answered too");
}

/// A screenshot copied with xclip (a picture alone, too large to come in one piece) is pasted
/// into a message, files and text asked for first only where offered: asked for anyway, xclip
/// answered with the picture, arboard turned it down half sent, and the picture's own read got
/// nothing. Needs an X display (`DISPLAY`) and xclip:
/// `cargo test -p mailcraft xclip -- --ignored` (in WSL, on a Linux desktop).
#[cfg(all(unix, not(target_os = "macos")))]
#[test]
#[ignore = "needs an X display and xclip"]
fn a_screenshot_copied_with_xclip_is_pasted() {
    let (w, h) = (1920u32, 1080u32);
    // Noise, so the PNG stays large (a few megabytes): sent in pieces (INCR).
    let mut seed = 0x2545_f491_u32;
    let pixels: Vec<u8> = (0..w * h * 3)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as u8
        })
        .collect();
    let file = std::env::temp_dir().join(format!("mailcraft-xclip-{}.png", std::process::id()));
    image::RgbImage::from_raw(w, h, pixels).unwrap().save(&file).unwrap();
    assert!(std::fs::metadata(&file).unwrap().len() > 1 << 20, "large enough to be sent in pieces");
    // In the foreground (-quiet), so it's ended below, and its output closed.
    let mut xclip = std::process::Command::new("xclip")
        .args(["-quiet", "-selection", "clipboard", "-t", "image/png", "-i"])
        .arg(&file)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    // xclip owns the clipboard once it's read the file.
    std::thread::sleep(std::time::Duration::from_millis(500));
    let mut clipboard = SystemClipboard;
    let files = mailcraft_ui_egui::ClipboardRead::files(&mut clipboard);
    let pasted = mailcraft_ui_egui::ClipboardRead::paste(&mut clipboard);
    let _ = xclip.kill();
    let _ = xclip.wait();
    let _ = std::fs::remove_file(&file);
    assert!(files.is_empty());
    match pasted {
        Some(egui::Event::PasteImage(picture)) => assert_eq!(picture.size, [w as usize, h as usize]),
        other => panic!("no picture pasted: {:?}", other.map(|e| format!("{e:?}").chars().take(80).collect::<String>())),
    }
}
