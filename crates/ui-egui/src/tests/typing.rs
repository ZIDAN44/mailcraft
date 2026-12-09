//! Typing: Alt+numpad character codes (issue #23), a search as it's typed, and right-to-left text.

use super::*;

mod edit_menu;
mod rtl;
mod rtl_forms;
mod search_big;
mod search_frames;
mod search_tab;
mod selected_text;

/// A frame whose input goes through the Alt codes first, as the app's windows' does.
fn alt_frame(ctx: &egui::Context, a: &mut MailApp, events: Vec<Event>) {
    let mut input =
        RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0))), events, ..Default::default() };
    crate::alt_codes(ctx, &mut input);
    let mut out = ctx.run_ui(input, |ui| a.ui(ui));
    out.textures_delta.clear();
}

/// Alt held, the digits, Alt let go, and the character Windows types then, as the window library
/// hands it on (storytold/winit W36): `typed` (none for a code Windows drops).
fn code(digits: &str, typed: Option<&str>) -> Vec<Event> {
    let alt = Modifiers::ALT;
    let mut v = vec![Event::ModifiersChanged(alt)];
    for d in digits.chars() {
        let k = Key::from_name(&d.to_string()).unwrap();
        v.push(Event::Key { key: k, physical_key: Some(k), pressed: true, repeat: false, modifiers: alt });
        v.push(Event::Key { key: k, physical_key: Some(k), pressed: false, repeat: false, modifiers: alt });
    }
    v.push(Event::ModifiersChanged(Modifiers::NONE));
    v.extend(typed.map(|t| Event::Text(t.to_string())));
    v
}

/// In a message's text and its subject, as French typists type É, È and Ç (Alt+0201…): each
/// once, as Windows types it, the digits nothing of their own; a code another key interrupts
/// types nothing, and neither does Alt alone.
#[test]
fn alt_codes_type_their_characters() {
    let (mut a, _) = app("alt-codes");
    let ctx = egui::Context::default();
    a.session.prefs.new_mail_window = false;
    frame(&ctx, &mut a, vec![]);
    a.run("mail.new", json!({}));
    frame(&ctx, &mut a, vec![]);
    let body = crate::rich_edit::body_id(a.session.compose.as_ref().unwrap());
    ctx.memory_mut(|m| m.request_focus(body));
    frame(&ctx, &mut a, vec![]);
    let mut events = Vec::new();
    for (c, typed) in [("0201", "É"), ("0200", "È"), ("0199", "Ç"), ("130", "é")] {
        events.extend(code(c, Some(typed)));
    }
    alt_frame(&ctx, &mut a, events);
    frame(&ctx, &mut a, vec![]);
    let body_text = |a: &MailApp| a.session.compose.as_ref().unwrap().body.clone();
    assert!(body_text(&a).contains("ÉÈÇé") && body_text(&a).matches('É').count() == 1, "{:?}", body_text(&a));
    // Interrupted (Alt+0 then Tab), or Alt alone: nothing.
    let mut cut = code("0201", None);
    cut.insert(3, Event::Key { key: Key::Tab, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::ALT });
    ctx.memory_mut(|m| m.request_focus(body));
    alt_frame(&ctx, &mut a, cut);
    alt_frame(&ctx, &mut a, vec![Event::ModifiersChanged(Modifiers::ALT), Event::ModifiersChanged(Modifiers::NONE)]);
    frame(&ctx, &mut a, vec![]);
    // (the Tab is the editor's; with the rest of the code dropped, as Windows drops it; typed
    // from the text's start, above the signature, #436)
    assert!(body_text(&a).starts_with("ÉÈÇé\t") && !body_text(&a).contains('╔'), "nothing more: {:?}", body_text(&a));
    // A code spread over two frames (Alt held across them).
    let both = code("0199", Some("Ç"));
    let (first, second) = both.split_at(4);
    ctx.memory_mut(|m| m.request_focus(body));
    alt_frame(&ctx, &mut a, first.to_vec());
    alt_frame(&ctx, &mut a, second.to_vec());
    frame(&ctx, &mut a, vec![]);
    assert!(body_text(&a).starts_with("ÉÈÇé\tÇ"), "{:?}", body_text(&a));
}

/// In the browser, the keys MailCraft takes from it: Ctrl or ⌘ with a key that runs a command
/// (Ctrl+R replies; the browser reloaded the page), and a function key that does (F9); not one it
/// doesn't use, a key that types, copy, cut and paste, nor AltGr's Ctrl and Alt.
#[test]
fn in_the_browser_mailcrafts_keys_are_its_own() {
    use crate::browser_claims_key as claims;
    assert!(claims("r", true, false, false, false), "Ctrl+R");
    assert!(claims("R", false, false, false, true), "⌘R");
    assert!(claims("r", true, false, true, false), "Ctrl+Shift+R");
    assert!(claims("F9", false, false, false, false), "F9");
    assert!(!claims("t", true, false, false, false), "Ctrl+T isn't MailCraft's");
    assert!(!claims("F12", false, false, false, false), "F12 isn't");
    assert!(!claims("r", false, false, false, false), "typing r");
    for clipboard in ["c", "x", "v"] {
        assert!(!claims(clipboard, true, false, false, false), "Ctrl+{clipboard}");
    }
    assert!(!claims("e", true, true, false, false), "AltGr+E types €");
    assert!(!claims("Unidentified", true, false, false, false));
}
