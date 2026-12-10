use super::*;

/// The owner's report: on the File page the Export card's account picker and button sat on top of
/// its description. A row's controls never cover its text, at any width: beside it when there's
/// room, under it when not, and inside the card either way.
#[test]
fn a_setting_rows_controls_never_cover_its_text() {
    let t = Tokens::light();
    for width in [420.0, 520.0, 760.0] {
        let ctx = egui::Context::default();
        let mut got = (egui::Rect::NOTHING, egui::Rect::NOTHING);
        // A few frames: the row measures its controls in one and lays out by them in the next.
        for _ in 0..4 {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 600.0))), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    got = setting_row_at(
                        ui,
                        &t,
                        true,
                        name(&t, "Account"),
                        Some(note(&t, "Its contacts, calendar, notes and tasks go inside it too.").into()),
                        |ui| {
                            let _ = ui.button("Export…");
                            egui::ComboBox::from_id_salt("account")
                                .width(300.0)
                                .selected_text("riley@studio.example   ·   Sample mailbox")
                                .show_ui(ui, |_| {});
                        },
                    );
                });
            });
            // No renderer here: drop the texture uploads deliberately.
            out.textures_delta.clear();
        }
        let (text, controls) = got;
        assert!(!text.intersects(controls), "{width}: text {text:?}, controls {controls:?}");
        assert!(controls.min.x >= -0.5 && controls.max.x <= width + 0.5, "{width}: controls {controls:?} outside the window");
        assert!(text.max.x <= width + 0.5, "{width}: text {text:?}");
        // Beside the text when the window is wide, under it when narrow.
        let beside = (controls.center().y - text.center().y).abs() < 20.0;
        assert_eq!(beside, width >= 700.0, "{width}: text {text:?}, controls {controls:?}");
    }
}

/// Options is in parts, each under it in the rail: one shows its own cards (one page of thirteen
/// ran seven screens and more); a search finds a setting by its name or what it does, in any.
#[test]
fn options_is_in_parts_with_a_search() {
    use crate::tests::*;
    let (mut a, _) = app("options-parts");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.act(crate::Action::Backstage(Page::Options));
    let size = egui::vec2(1280.0, 2400.0);
    for _ in 0..2 {
        let _ = drawn_text(&ctx, &mut a, size);
    }
    let rail: Vec<String> = named(&ctx, &mut a, size).into_iter().filter_map(|n| n.name().map(str::to_string)).collect();
    for part in ["General", "Mail", "Calendar", "Data files", "Privacy and safety", "AI agents"] {
        assert!(rail.iter().any(|n| n == part), "{part} in the rail: {rail:?}");
    }
    let general = drawn_strings(&ctx, &mut a, size);
    assert!(has(&general, "Theme") && !has(&general, "Check spelling as you type"), "General alone: {general:?}");
    click_named(&ctx, &mut a, "Mail");
    let mail = drawn_strings(&ctx, &mut a, size);
    assert!(has(&mail, "Writing") && has(&mail, "Check spelling as you type") && !has(&mail, "Theme"), "{mail:?}");
    if let Some(b) = a.ui.backstage.as_mut() {
        b.find = "spelling".into();
    }
    for _ in 0..2 {
        let _ = drawn_text(&ctx, &mut a, size);
    }
    let found = drawn_strings(&ctx, &mut a, size);
    assert!(has(&found, "Check spelling as you type") && !has(&found, "Reading pane") && !has(&found, "Theme"), "{found:?}");
}

/// Issue #339: Options › Calendar's work days go from Monday, the calendar's first day of the
/// week, to Sunday, from where the interface's text starts: the left (they read Sunday to Monday
/// there in 0.43), or the right in Hebrew. Clicking one turns that day on or off.
#[test]
fn the_work_days_read_from_the_weeks_first_day() {
    use crate::tests::*;
    use mailcraft_engine::model::dates;
    for (lang, rtl) in [("en", false), ("ru", false), ("he", true)] {
        let (mut a, _) = app(&format!("work-days-{lang}"));
        a.ui.language = lang.into();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        a.act(crate::Action::Backstage(Page::Options));
        options_part(&mut a, options::Section::Calendar);
        // The window clicks are made in.
        let size = egui::vec2(1280.0, 800.0);
        for _ in 0..3 {
            let _ = drawn_text(&ctx, &mut a, size);
        }
        let all = named(&ctx, &mut a, size);
        // 1970-01-05 was a Monday.
        let days: Vec<egui::Rect> = (0..7)
            .map(|d| {
                let name = tl!(dates::weekday_long(4 + d));
                let day = all.iter().find(|n| n.role == egui::accesskit::Role::CheckBox && n.label.as_deref() == Some(name));
                day.and_then(|n| n.rect).unwrap_or_else(|| panic!("{lang}: no {name}"))
            })
            .collect();
        let xs: Vec<f32> = days.iter().map(|r| r.center().x).collect();
        assert!(xs.windows(2).all(|w| if rtl { w[0] > w[1] } else { w[0] < w[1] }), "{lang}: Monday to Sunday at {xs:?}");
        // Saturday, off in the sample, comes on.
        let saturday = days.get(5).map(|r| r.center()).unwrap_or_default();
        click(&ctx, &mut a, saturday);
        let _ = drawn_text(&ctx, &mut a, size);
        assert!(a.session.work_time().works_on(5), "{lang}: Saturday worked after its click");
        assert!(!a.session.work_time().works_on(6), "{lang}: Sunday left off");
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// Issue #444: Options › Calendar has First day of week, named to a screen reader; with Sunday
/// chosen, the work days start with it (from the right in Hebrew), and a click still turns the
/// day clicked on or off.
#[test]
fn the_work_days_start_on_the_first_day_chosen() {
    use crate::tests::*;
    use mailcraft_engine::model::dates;
    for (lang, rtl) in [("en", false), ("he", true)] {
        let (mut a, _) = app(&format!("first-day-{lang}"));
        a.ui.language = lang.into();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        a.run("calendar.firstDay", serde_json::json!({"day": 6}));
        a.act(crate::Action::Backstage(Page::Options));
        options_part(&mut a, options::Section::Calendar);
        let size = egui::vec2(1280.0, 800.0);
        for _ in 0..3 {
            let _ = drawn_text(&ctx, &mut a, size);
        }
        let all = named(&ctx, &mut a, size);
        let choice = all.iter().find(|n| n.role == egui::accesskit::Role::ComboBox && n.label.as_deref() == Some(tl!("First day of week")));
        assert!(choice.is_some(), "{lang}: First day of week named");
        // Sunday (1970-01-04) to Saturday.
        let days: Vec<egui::Rect> = (0..7)
            .map(|d| {
                let name = tl!(dates::weekday_long(3 + d));
                let day = all.iter().find(|n| n.role == egui::accesskit::Role::CheckBox && n.label.as_deref() == Some(name));
                day.and_then(|n| n.rect).unwrap_or_else(|| panic!("{lang}: no {name}"))
            })
            .collect();
        let xs: Vec<f32> = days.iter().map(|r| r.center().x).collect();
        assert!(xs.windows(2).all(|w| if rtl { w[0] > w[1] } else { w[0] < w[1] }), "{lang}: Sunday to Saturday at {xs:?}");
        // Saturday, the last, comes on; Sunday, the first, stays off.
        click(&ctx, &mut a, days[6].center());
        let _ = drawn_text(&ctx, &mut a, size);
        assert!(a.session.work_time().works_on(5), "{lang}: Saturday worked after its click");
        assert!(!a.session.work_time().works_on(6), "{lang}: Sunday left off");
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// Gap 9: work hours kept in a far mailbox's time zone say so, by its offset, where they're set,
/// and a click puts them in this computer's. Without one, no such row.
#[test]
fn work_hours_in_a_mailboxs_time_zone_say_so() {
    use crate::tests::*;
    let (mut a, _) = app("work-zone");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.act(crate::Action::Backstage(Page::Options));
    options_part(&mut a, options::Section::Calendar);
    let size = egui::vec2(1280.0, 800.0);
    let _ = drawn_text(&ctx, &mut a, size);
    assert!(!drawn_strings(&ctx, &mut a, size).iter().any(|t| t == tl!("Time zone")), "none kept: no row");
    a.session.prefs.work_zone = Some(mailcraft_engine::model::pim::work_hours::WorkZone { bias: 600, ..Default::default() });
    let shown = drawn_text(&ctx, &mut a, size);
    let x = |what: &str| shown.iter().find(|d| d.text == what).map(|d| d.rect.center().x);
    assert!(x(tl!("Time zone")).is_some(), "the row");
    // The offset, then the button, as they read.
    let (Some(offset), Some(button)) = (x("UTC−10:00"), x(tl!("Use this computer's time zone"))) else { panic!("both drawn") };
    assert!(offset < button, "{offset} before {button}");
    click_named(&ctx, &mut a, tl!("Use this computer's time zone"));
    let _ = drawn_text(&ctx, &mut a, size);
    assert_eq!(a.session.prefs.work_zone, None);
}

/// Gap 9: with Different hours each day on, each day worked has a row of its own, named by its
/// day, in place of the one Work hours row, and its times change that day alone.
#[test]
fn each_day_worked_has_its_own_hours_when_asked() {
    use crate::tests::*;
    let (mut a, _) = app("each-day");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.act(crate::Action::Backstage(Page::Options));
    options_part(&mut a, options::Section::Calendar);
    let size = egui::vec2(1280.0, 800.0);
    let _ = drawn_text(&ctx, &mut a, size);
    let shown = drawn_strings(&ctx, &mut a, size);
    assert!(shown.iter().any(|t| t == tl!("Work hours")) && !shown.iter().any(|t| t == tl!("Friday")), "one row for all");
    click_named(&ctx, &mut a, tl!("Different hours each day"));
    let _ = drawn_text(&ctx, &mut a, size);
    assert!(a.session.hours_each_day());
    let shown = drawn_strings(&ctx, &mut a, size);
    assert!(!shown.iter().any(|t| t == tl!("Work hours")), "{shown:?}");
    let all = named(&ctx, &mut a, size);
    for day in ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday"] {
        let end = format!("{}, {}", tl!(day), tl!("End time"));
        assert!(all.iter().any(|n| n.label.as_deref() == Some(end.as_str())), "{end}");
    }
    assert!(!shown.iter().any(|t| t == tl!("Saturday")), "a day off has none");
    a.run("calendar.workTime", serde_json::json!({"day": 4, "end": "13:00"}));
    let _ = drawn_text(&ctx, &mut a, size);
    assert_eq!((a.session.day_hours(4), a.session.day_hours(3)), ((480, 780), (480, 1020)));
}

/// Joined buttons go from where the interface's text starts, as its rows do: Theme's System,
/// Light and Dark from the left, or from the right in Hebrew and Arabic (they went left to right
/// whatever the language), each answering a click where it's drawn.
#[test]
fn joined_buttons_go_from_where_the_text_starts() {
    use crate::tests::*;
    for (lang, rtl) in [("en", false), ("he", true), ("ar", true)] {
        let (mut a, _) = app(&format!("segments-{lang}"));
        a.ui.language = lang.into();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        a.act(crate::Action::Backstage(Page::Options));
        let size = egui::vec2(1280.0, 800.0);
        for _ in 0..3 {
            let _ = drawn_text(&ctx, &mut a, size);
        }
        let all = named(&ctx, &mut a, size);
        let theme: Vec<egui::Rect> = ["System", "Light", "Dark"]
            .iter()
            .map(|o| {
                let name = tl!(*o);
                let at = all.iter().find(|n| n.role == egui::accesskit::Role::RadioButton && n.label.as_deref() == Some(name));
                at.and_then(|n| n.rect).unwrap_or_else(|| panic!("{lang}: no {name}"))
            })
            .collect();
        let xs: Vec<f32> = theme.iter().map(|r| r.center().x).collect();
        assert!(xs.windows(2).all(|w| if rtl { w[0] > w[1] } else { w[0] < w[1] }), "{lang}: System, Light, Dark at {xs:?}");
        // Dark, clicked where it's drawn, is the theme.
        click(&ctx, &mut a, theme.get(2).map(|r| r.center()).unwrap_or_default());
        let _ = drawn_text(&ctx, &mut a, size);
        assert_eq!(a.ui.dark, Some(true), "{lang}: Dark picked");
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// Issue #340: Options' parts are named whole in the rail, in every language, where the window
/// has room ("Конфиденциальность и безопасность" ran past its edge, cut mid-letter). In the
/// smallest window a name that still can't fit ends in "…" inside the rail, and a screen reader
/// is told it whole.
#[test]
fn options_parts_are_named_whole_in_the_rail() {
    use crate::tests::*;
    // One window, its language and size changed (an app each took a minute on a busy computer).
    let (mut a, _) = app("rail-names");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.act(crate::Action::Backstage(Page::Options));
    for lang in crate::i18n::Lang::all() {
        for size in [egui::vec2(1280.0, 800.0), crate::MIN_WINDOW_SIZE] {
            let code = lang.code();
            a.ui.language = code.into();
            for _ in 0..3 {
                let _ = sized_frame(&ctx, &mut a, size, vec![]);
            }
            let told = named(&ctx, &mut a, size);
            let out = sized_frame(&ctx, &mut a, size, vec![]);
            for section in options::Section::ALL {
                let name = tl!(section.label());
                // The rail's, nearest the side it's on (the right, right to left): a page's
                // heading or a card's title may say it too.
                let side = |x: f32| if lang.rtl() { -x } else { x };
                let shown = out
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.job.text == name => Some((t, s.clip_rect)),
                        _ => None,
                    })
                    .min_by(|x, y| side(x.0.pos.x).total_cmp(&side(y.0.pos.x)));
                let (t, clip) = shown.unwrap_or_else(|| panic!("{code}: {name} not in the rail"));
                let glyphs = || t.galley.rows.iter().flat_map(|r| r.row.glyphs.iter().map(move |g| (t.pos.x + r.pos.x + g.max_x(), g.chr)));
                let right = glyphs().map(|(x, _)| x).fold(f32::NEG_INFINITY, f32::max);
                assert!(right <= clip.max.x + 0.5, "{code} at {size:?}: {name} cut at the rail's edge ({right} past {})", clip.max.x);
                assert!(t.pos.x >= clip.min.x - 0.5, "{code} at {size:?}: {name} cut at the rail's edge ({} before {})", t.pos.x, clip.min.x);
                let cut = glyphs().last().is_some_and(|(_, c)| c == '…');
                assert!(size.x < 1280.0 || !cut, "{code}: {name} cut short where there's room");
                assert!(told.iter().any(|n| n.label.as_deref() == Some(name)), "{code}: {name} told whole to a screen reader");
            }
        }
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// Issue #340: a rail name too long for it ends in "…" inside it, and shows whole on hover.
#[test]
fn a_rail_name_cut_short_is_whole_on_hover() {
    let t = Tokens::light();
    let ctx = egui::Context::default();
    let long = "Конфиденциальность и безопасность";
    let at = egui::pos2(60.0, 15.0);
    let mut drawn = Vec::new();
    // The pointer comes and rests: a tooltip waits a moment.
    for i in 0..8 {
        let events = if i == 1 { vec![egui::Event::PointerMoved(at)] } else { vec![] };
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(400.0, 300.0));
        let input = egui::RawInput { screen_rect: Some(screen), events, time: Some(f64::from(i) * 0.25), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| {
            egui::Panel::left("rail").exact_size(150.0).frame(egui::Frame::new()).show(ui, |ui| {
                let _ = rail_sub_item(ui, &t, long, false);
            });
        });
        out.textures_delta.clear();
        drawn = crate::tests::texts_in(&out.shapes);
    }
    let row = drawn.iter().find(|d| d.text == long && d.rect.top() < 30.0).expect("the name in its row");
    assert!(row.ink.max.x <= 150.0, "inside the rail: {:?}", row.ink);
    assert!(drawn.iter().any(|d| d.text == long && d.rect.top() >= 30.0), "whole on hover: {drawn:?}");
}

/// In Arabic and Hebrew the rail is at the window's right, as the folder pane is, each icon and
/// name from its right edge (it stayed at the left, its names against its left edge).
#[test]
fn the_rail_is_at_the_right_right_to_left() {
    use crate::tests::*;
    let (mut a, _) = app("rail-rtl");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.act(crate::Action::Backstage(Page::Options));
    let size = egui::vec2(1280.0, 800.0);
    for (code, rtl) in [("en", false), ("he", true), ("ar", true)] {
        a.ui.language = code.into();
        for _ in 0..3 {
            let _ = sized_frame(&ctx, &mut a, size, vec![]);
        }
        let name = tl!("Options");
        let row = named(&ctx, &mut a, size).into_iter().find(|n| n.name() == Some(name)).and_then(|n| n.rect).expect("Options in the rail");
        let drawn = drawn_text(&ctx, &mut a, size);
        let text = drawn.iter().filter(|d| d.text == name && row.contains(d.rect.center())).map(|d| d.rect).next().expect("its name");
        if rtl {
            assert!((row.right() - size.x).abs() < 0.5, "{code}: the rail against the right: {row:?}");
            assert!((row.right() - text.right() - 46.0).abs() < 1.0, "{code}: the name from the row's right: {text:?} in {row:?}");
        } else {
            assert!(row.left().abs() < 0.5 && (text.left() - row.left() - 46.0).abs() < 1.0, "{code}: {text:?} in {row:?}");
        }
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// In the smallest window, with Options' parts open under it, the rail scrolls to its last row:
/// About was past the window's bottom, out of reach.
#[test]
fn the_rail_scrolls_in_a_short_window() {
    use crate::tests::*;
    let (mut a, _) = app("rail-short");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.act(crate::Action::Backstage(Page::Options));
    let size = crate::MIN_WINDOW_SIZE;
    let over_the_rail = egui::pos2(60.0, size.y / 2.0);
    for _ in 0..30 {
        let wheel = egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Page,
            delta: vec2(0.0, -1.0),
            modifiers: egui::Modifiers::NONE,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
        };
        let _ = sized_frame(&ctx, &mut a, size, vec![egui::Event::PointerMoved(over_the_rail), wheel]);
    }
    let about = named(&ctx, &mut a, size).into_iter().find(|n| n.name() == Some("About")).and_then(|n| n.rect);
    assert!(about.is_some_and(|r| r.bottom() <= size.y && r.left() < 100.0), "About in reach: {about:?}");
}
