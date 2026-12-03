//! Settings (#213) and a Resource's own Text size (#292) on GPUI (#396), on GPUI's
//! TestPlatform: the egui `settings_tests.rs` and `resource_text_size_tests.rs`, by the same
//! names. Ctrl+, opens Settings with the search box ready, the search finds every Setting, a
//! change made there applies at once, each Setting's Reset restores its default; the ⋯ menu's
//! Text size row and the Aa button change one Resource's size.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use gpui_kit::{
    AnyWindowHandle, Entity, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Point, Role, ScrollDelta, TestAppContext, point, px,
};
use obs_engine::{
    HeaderBox, PageTone, SETTINGS, Setting, SettingKind, TabId, TabKind, Theme, setting_by_id,
};
use obs_ui_gpui::Shell;
use serde_json::json;
use support::Driver;
use support::windows::*;

/// Ctrl+, (Cmd+, on macOS) opens, or focuses, Settings.
fn open_settings(cx: &mut TestAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) -> TabId {
    press(cx, handle, "secondary-,");
    let tab = tab_titled(cx, shell, "Settings");
    cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        assert_eq!(ws.focused(), Some(tab));
        let t = ws.tab(tab).unwrap();
        assert_eq!(t.kind, TabKind::Settings);
        assert_eq!(t.header_box(), HeaderBox::Filter);
    });
    tab
}

fn search(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    shell: &Entity<Shell>,
    tab: TabId,
    q: &str,
) {
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            s.set_tab_filter(tab, q);
            cx.notify();
        })
    });
    settle(cx, handle);
}

fn filter(cx: &mut TestAppContext, shell: &Entity<Shell>, tab: TabId) -> String {
    cx.update(|cx| shell.read(cx).tab_filter(tab).to_string())
}

fn is_default(cx: &mut TestAppContext, shell: &Entity<Shell>, id: &str) -> Option<bool> {
    cx.update(|cx| shell.update(cx, |s, _| s.session_mut().setting_is_default(id)))
}

/// The middle of Settings Tab `tab`'s page.
fn page_centre(cx: &mut TestAppContext, shell: &Entity<Shell>, tab: TabId) -> Point<Pixels> {
    cx.update(|cx| {
        let page = shell.read(cx).settings_page(tab).cloned().unwrap();
        page.read(cx).bounds().center()
    })
}

/// Acceptance: Ctrl+, opens Settings with the search box ready to type, and the search
/// filters the Settings.
#[gpui_kit::test]
fn ctrl_comma_opens_settings_ready_to_search(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "settings-ctrl-comma");
    let tab = open_settings(cx, handle, &shell);
    // Every section is listed, the first ones in view.
    for title in ["Text and fonts", "Interface size"] {
        assert!(
            shows(cx, handle, title),
            "{title}: {:?}",
            all_shown(cx, handle)
        );
    }
    let theme = |cx: &mut TestAppContext| {
        with_window(cx, handle, |w, _| {
            w.elements()
                .into_iter()
                .find(|e| {
                    e.label() == Some("Theme and Page tone") && e.role() == Some(Role::Heading)
                })
                .map(|e| e.visible())
        })
    };
    let before = label_at(cx, handle, "Text and fonts").unwrap().origin.y;
    let at = page_centre(cx, &shell, tab);
    wheel(
        cx,
        handle,
        at,
        ScrollDelta::Pixels(point(px(0.), px(-200.))),
    );
    let after = label_at(cx, handle, "Text and fonts").map_or(px(-1000.), |b| b.origin.y);
    assert!(after < before, "the page scrolled: {before:?} → {after:?}");
    assert_eq!(theme(cx), Some(true), "{:?}", all_shown(cx, handle));
    // Typed straight into the search box.
    type_text(cx, handle, "sepia");
    assert_eq!(filter(cx, &shell, tab), "sepia");
    assert!(shows(cx, handle, "Page tone"));
    assert!(
        shows(cx, handle, "Page tone: Sepia"),
        "{:?}",
        all_shown(cx, handle)
    );
    assert!(!shows(cx, handle, "Text size"));
    assert!(!shows(cx, handle, "Theme"));
    // Ctrl+, again keeps the one Tab.
    press(cx, handle, "secondary-,");
    let count = cx.update(|cx| {
        (shell.read(cx).session().workspace.tabs())
            .filter(|t| t.kind == TabKind::Settings)
            .count()
    });
    assert_eq!(count, 1);
    search(cx, handle, &shell, tab, "no such setting");
    assert!(shows(cx, handle, "No setting matches “no such setting”."));
    close(cx, handle, shell, lab);
}

/// Acceptance: every Setting is found by searching for it, and is drawn with its control.
#[gpui_kit::test]
fn search_finds_every_setting(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "settings-search");
    let tab = open_settings(cx, handle, &shell);
    for setting in SETTINGS {
        search(cx, handle, &shell, tab, setting.label);
        let label = match setting.kind {
            // An action's row is its button.
            SettingKind::Action { confirm: true, .. } => format!("{}…", setting.label),
            SettingKind::Action { command, .. } => cx.update(|cx| {
                (shell.read(cx).session().commands().get(command))
                    .unwrap()
                    .label
                    .to_string()
            }),
            _ => setting.label.to_string(),
        };
        assert!(
            shows(cx, handle, &label),
            "{:?} does not show {label:?}: {:?}",
            setting.label,
            all_shown(cx, handle)
        );
        // Its own row (the line saying what it does), not only a shortcut so named.
        assert!(
            shows(cx, handle, setting.help),
            "{:?} does not show its row: {:?}",
            setting.label,
            all_shown(cx, handle)
        );
    }
    close(cx, handle, shell, lab);
}

/// Change a Setting from its row, as a user would.
fn change_from_row(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    shell: &Entity<Shell>,
    tab: TabId,
    setting: &Setting,
) {
    search(cx, handle, shell, tab, setting.label);
    match setting.kind {
        SettingKind::Choice { command, default } => {
            let other = cx.update(|cx| {
                let (choices, _) = obs_engine::choices(shell.read(cx).session(), command);
                choices.iter().find(|c| c.0 != default).unwrap().1
            });
            // The choice under this Setting's name (its radio is named for both).
            click_label(cx, handle, &format!("{}: {other}", setting.label));
        }
        SettingKind::Toggle { .. } => click_label(cx, handle, setting.label),
        SettingKind::TextSize => click_label(cx, handle, "Larger text"),
        SettingKind::NotebooksInText => click_label(cx, handle, obs_store::DEFAULT_NOTEBOOK_NAME),
        _ => {}
    }
}

/// Acceptance: a change made in Settings applies at once (the window turns dark, text grows,
/// the toolbar moves), and Reset restores each default; both are saved.
#[gpui_kit::test]
fn changes_apply_live_and_reset_restores_each_default(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "settings-live");
    let tab = open_settings(cx, handle, &shell);
    let changed: Vec<&Setting> = (SETTINGS.iter())
        .filter(|s| {
            matches!(
                s.kind,
                SettingKind::Choice { .. }
                    | SettingKind::Toggle { .. }
                    | SettingKind::TextSize
                    | SettingKind::NotebooksInText
            )
        })
        .collect();
    let size0 = cx.update(|cx| shell.read(cx).session().text.size);
    for setting in &changed {
        change_from_row(cx, handle, &shell, tab, setting);
        assert_eq!(
            is_default(cx, &shell, setting.id),
            Some(false),
            "{} did not change from its row",
            setting.id
        );
    }
    // Live: the chrome is dark, Resource text is a step larger, the toolbar is elsewhere.
    cx.update(|cx| {
        let s = shell.read(cx).session();
        assert_ne!(s.appearance.theme, Theme::System);
        assert_ne!(s.appearance.page_tone, PageTone::Auto);
        assert_eq!(s.text.size, size0 + 1.0);
        assert_ne!(s.toolbar.position, obs_engine::ToolbarPosition::Top);
        assert_ne!(
            obs_ui_gpui::theme::look(cx).zoom,
            1.0,
            "the Interface size applies at once"
        );
    });
    search(cx, handle, &shell, tab, "theme");
    click_label(cx, handle, "Theme: Dark");
    cx.update(|cx| {
        assert_eq!(shell.read(cx).session().appearance.theme, Theme::Dark);
        assert!(
            obs_ui_gpui::theme::look(cx).chrome.dark,
            "the chrome turns dark at once"
        );
    });
    for setting in &changed {
        search(cx, handle, &shell, tab, setting.label);
        click_label(cx, handle, &format!("Reset {}", setting.label));
        assert_eq!(
            is_default(cx, &shell, setting.id),
            Some(true),
            "{}'s Reset did not restore it",
            setting.id
        );
    }
    cx.update(|cx| {
        let s = shell.read(cx).session();
        assert_eq!(s.text.size, size0);
        assert_eq!(s.appearance, obs_engine::Appearance::default());
    });
    close_window(cx, handle, shell);
    let (handle, shell) = reopen(cx, &lab);
    for setting in &changed {
        assert_eq!(
            is_default(cx, &shell, setting.id),
            Some(true),
            "{} after a restart",
            setting.id
        );
    }
    close(cx, handle, shell, lab);
}

/// The element named `label`: whether it is checked and whether it is disabled.
fn checked_and_disabled(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    label: &str,
) -> (Option<bool>, bool) {
    with_window(cx, handle, |w, _| {
        let e = w.find_by_label(label);
        (e.checked(), e.disabled() == Some(true))
    })
}

/// #396 review B1: Notebooks in text shows what the User database holds at once: after its
/// own Reset, and after a change made elsewhere (the Notes Tool's 👁, Ctrl+Z).
#[gpui_kit::test]
fn notebooks_in_text_shows_its_reset_and_outside_changes_at_once(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "settings-notebooks-reset");
    let tab = open_settings(cx, handle, &shell);
    search(cx, handle, &shell, tab, "Notebooks in text");
    let name = obs_store::DEFAULT_NOTEBOOK_NAME;
    let reset = "Reset Notebooks in text";
    assert_eq!(checked_and_disabled(cx, handle, name), (Some(true), false));
    assert!(
        checked_and_disabled(cx, handle, reset).1,
        "nothing to reset"
    );
    click_label(cx, handle, name);
    assert_eq!(checked_and_disabled(cx, handle, name), (Some(false), false));
    assert!(
        !checked_and_disabled(cx, handle, reset).1,
        "Reset is enabled"
    );
    click_label(cx, handle, reset);
    assert_eq!(
        checked_and_disabled(cx, handle, name).0,
        Some(true),
        "the toggle shows the Reset"
    );
    assert!(
        checked_and_disabled(cx, handle, reset).1,
        "Reset is disabled after it ran"
    );
    // A change made outside the page shows too.
    let id = cx.update(|cx| {
        let notebooks = shell.read(cx).session().notebooks().unwrap();
        notebooks
            .iter()
            .find(|n| n.name == name)
            .unwrap()
            .id
            .clone()
    });
    run(
        cx,
        &shell,
        "notebook.show_in_text",
        json!({ "id": id, "show": false }),
    );
    settle(cx, handle);
    assert_eq!(checked_and_disabled(cx, handle, name).0, Some(false));
    assert!(!checked_and_disabled(cx, handle, reset).1);
    close(cx, handle, shell, lab);
}

/// The rows that open a window or a Tab: Customize toolbar, Get Resources (and Fonts, with
/// its window).
#[gpui_kit::test]
fn rows_open_the_windows_and_tabs_that_change_them(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "settings-rows-open");
    let tab = open_settings(cx, handle, &shell);
    search(cx, handle, &shell, tab, "Launchers");
    click_label(cx, handle, "Customize toolbar…");
    assert!(cx.update(|cx| shell.read(cx).toolbar().customizing.is_some()));
    press(cx, handle, "escape");
    assert!(cx.update(|cx| shell.read(cx).toolbar().customizing.is_none()));
    search(cx, handle, &shell, tab, "Get Resources");
    click_label(cx, handle, "Get Resources…");
    let focused = cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        ws.focused().and_then(|t| ws.tab(t)).map(|t| t.kind.clone())
    });
    assert_eq!(focused, Some(TabKind::GetBibles));
    close(cx, handle, shell, lab);
}

/// Keyboard shortcuts are embedded: the search finds a binding by its name, and Reset beside
/// the section restores every key.
#[gpui_kit::test]
fn keyboard_shortcuts_are_embedded_and_reset_together(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "settings-keys");
    run(
        cx,
        &shell,
        "keys.set",
        json!({ "command": "view.text_larger", "key": "Ctrl+Up" }),
    );
    let tab = open_settings(cx, handle, &shell);
    search(cx, handle, &shell, tab, "larger text");
    assert!(
        shows(cx, handle, "Keyboard shortcuts"),
        "{:?}",
        all_shown(cx, handle)
    );
    let up = obs_ui_gpui::workspace::key_label("Ctrl+Up");
    let up = obs_ui_gpui::keys::shortcut_name("Larger text", &up);
    assert!(shows(cx, handle, &up), "{up}: {:?}", all_shown(cx, handle));
    // Only the bindings it names.
    assert!(
        !all_shown(cx, handle)
            .iter()
            .any(|t| t.starts_with("Smaller text shortcut")),
        "{:?}",
        all_shown(cx, handle)
    );
    click_label(cx, handle, "Reset Keyboard shortcuts");
    cx.update(|cx| {
        let s = shell.read(cx).session();
        assert_eq!(s.shortcut("view.text_larger"), Some("Ctrl+Plus"));
    });
    assert!(setting_by_id("keyboard_shortcuts").unwrap().has_reset());
    close(cx, handle, shell, lab);
}

/// Visit two places in a Bible Tab, so History has entries.
fn visit_two_places(cx: &mut TestAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
    run(cx, shell, "resource.open", json!({ "id": "bsb" }));
    settle(cx, handle);
    let bible = cx.update(|cx| shell.read(cx).session().workspace.focused().unwrap());
    for place in ["Gen 1:1", "Gen 1:3"] {
        run(
            cx,
            shell,
            "tab.go",
            json!({ "tab": bible.0, "text": place }),
        );
        settle(cx, handle);
    }
    cx.update(|cx| {
        shell.update(cx, |s, _| {
            let _ = s.session_mut().save_last_session();
        })
    });
}

/// Privacy and data asks before it clears History.
#[gpui_kit::test]
fn clearing_history_asks_first(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "settings-history");
    visit_two_places(cx, handle, &shell);
    assert!(cx.update(|cx| !shell.read(cx).session().history().is_empty()));
    let tab = open_settings(cx, handle, &shell);
    search(cx, handle, &shell, tab, "Clear History");
    click_label(cx, handle, "Clear History…");
    assert!(shows(cx, handle, "Clear History? This cannot be undone."));
    click_label(cx, handle, "Cancel");
    assert!(shows(cx, handle, "Clear History…"));
    click_label(cx, handle, "Clear History…");
    click_label(cx, handle, "Confirm Clear History");
    assert!(cx.update(|cx| shell.read(cx).session().history().is_empty()));
    close(cx, handle, shell, lab);
}

/// `text` typed into the Command box and Enter.
fn run_from_the_command_box(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    shell: &Entity<Shell>,
    text: &str,
) {
    run(cx, shell, "command_box.focus", json!({}));
    settle(cx, handle);
    type_text(cx, handle, text);
    press(cx, handle, "enter");
}

/// Clear History and Clear Search history run from the Command box (#226) ask first, as
/// their Settings buttons do: Settings shows the row asking Clear or Cancel; Cancel keeps
/// everything, Clear clears that one only.
#[gpui_kit::test]
fn clearing_history_from_the_command_box_asks_first(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "settings-command-box-history");
    visit_two_places(cx, handle, &shell);
    run(cx, &shell, "search.run", json!({ "text": "light" }));
    settle(cx, handle);
    cx.update(|cx| {
        shell.update(cx, |s, _| {
            let _ = s.session_mut().save_last_session();
        })
    });
    let counts = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            let s = shell.read(cx).session();
            [s.history().len(), s.search_history().len()]
        })
    };
    let [visits, searches] = counts(cx);
    assert!(visits > 0 && searches > 0);
    for (typed, asking, cleared) in [
        (">clear history", "Clear History? This cannot be undone.", 0),
        (
            ">clear search history",
            "Clear Search history? This cannot be undone.",
            1,
        ),
    ] {
        let before = counts(cx);
        // Picking it only asks.
        run_from_the_command_box(cx, handle, &shell, typed);
        let tab = tab_titled(cx, &shell, "Settings");
        assert_eq!(
            cx.update(|cx| shell.read(cx).session().workspace.focused()),
            Some(tab)
        );
        assert!(
            shows(cx, handle, asking),
            "{typed}: {:?}",
            all_shown(cx, handle)
        );
        assert_eq!(counts(cx), before, "{typed}: nothing cleared yet");
        // Cancel keeps everything.
        click_label(cx, handle, "Cancel");
        assert!(!shows(cx, handle, asking));
        assert_eq!(counts(cx), before, "{typed}: Cancel keeps it");
        // Asked again, Clear clears it.
        run_from_the_command_box(cx, handle, &shell, typed);
        let confirm = format!(
            "Confirm {}",
            asking.trim_end_matches("? This cannot be undone.")
        );
        click_label(cx, handle, &confirm);
        let after = counts(cx);
        assert_eq!(after[cleared], 0, "{typed}");
        assert_eq!(
            after[1 - cleared],
            before[1 - cleared],
            "{typed}: only that one"
        );
    }
    close(cx, handle, shell, lab);
}

/// Privacy and data opens Back up & restore (#217) at once: opening a Tab needs no
/// confirmation.
#[gpui_kit::test]
fn privacy_and_data_opens_back_up_and_restore(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "settings-backups");
    let tab = open_settings(cx, handle, &shell);
    search(cx, handle, &shell, tab, "backup");
    assert!(
        !all_shown(cx, handle)
            .iter()
            .any(|t| t.ends_with("This cannot be undone."))
    );
    click_label(cx, handle, "Back up & restore…");
    let backups = tab_titled(cx, &shell, obs_engine::BACKUPS_TITLE);
    cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        assert_eq!(ws.tab(backups).unwrap().kind, TabKind::Backups);
        assert_eq!(ws.focused(), Some(backups));
    });
    close(cx, handle, shell, lab);
}

/// How far one mouse-wheel line over the Settings Tab scrolls it.
fn wheel_settings(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    shell: &Entity<Shell>,
    tab: TabId,
) -> f32 {
    let page = cx.update(|cx| shell.read(cx).settings_page(tab).cloned().unwrap());
    let offset = |cx: &mut TestAppContext| page.read_with(cx, |p, _| p.scroll_offset());
    let before = offset(cx);
    let at = page_centre(cx, shell, tab);
    wheel(cx, handle, at, ScrollDelta::Lines(point(0., -1.)));
    offset(cx) - before
}

/// #293 acceptance: Settings → Motion has a Scroll speed slider at 1×, found by "scroll",
/// "wheel" and "speed". Moving it applies at once (the Settings Tab itself then scrolls at the
/// new speed: its live preview), it is kept across a restart, and Reset puts 1× back.
#[gpui_kit::test]
fn the_scroll_speed_slider_applies_at_once_and_resets_to_1x(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "settings-scroll-speed");
    let tab = open_settings(cx, handle, &shell);
    for query in ["scroll", "wheel", "speed", "trackpad"] {
        search(cx, handle, &shell, tab, query);
        assert!(shows(cx, handle, "Scroll speed"), "{query:?}");
        assert!(shows(cx, handle, "1×"), "{query:?}: at 1×");
    }
    // Under Motion, beside Reduce motion.
    search(cx, handle, &shell, tab, "motion");
    let (motion, reduce, speed) = with_window(cx, handle, |w, _| {
        let at = |label: &str| w.find_by_label(label).bounds().origin.y;
        (at("Motion"), at("Reduce motion"), at("Scroll speed"))
    });
    assert!(motion < reduce && reduce < speed);

    // The whole Tab at 1×: a wheel line moves it this far.
    search(cx, handle, &shell, tab, "");
    let at_one = wheel_settings(cx, handle, &shell, tab);
    assert!(at_one > 10.0, "{at_one}");

    // A click near the slider's right end: about 3× (the slider is logarithmic).
    search(cx, handle, &shell, tab, "scroll speed");
    let track = with_window(cx, handle, |w, _| w.find_by_label("Scroll speed").bounds());
    let x = track.origin.x + track.size.width * 0.9;
    click_at(cx, handle, point(x, track.center().y));
    let speed = cx.update(|cx| shell.read(cx).session().appearance.scroll_speed);
    assert!((2.0..4.0).contains(&speed), "{speed}");
    assert_eq!(is_default(cx, &shell, "scroll_speed"), Some(false));
    let label = obs_engine::appearance::scroll_speed_label(f64::from(speed));
    assert!(
        shows(cx, handle, &label),
        "{label}: {:?}",
        all_shown(cx, handle)
    );

    // Live: the Settings Tab itself scrolls at the new speed from the next frame.
    search(cx, handle, &shell, tab, "");
    let moved = wheel_settings(cx, handle, &shell, tab);
    assert!(
        (moved - at_one * speed).abs() < 1.0,
        "{moved} at {speed}×, {at_one} at 1×"
    );
    close_window(cx, handle, shell);

    // Kept across a restart; Reset puts 1× back.
    let (handle, shell) = reopen(cx, &lab);
    assert_eq!(
        cx.update(|cx| shell.read(cx).session().appearance.scroll_speed),
        speed
    );
    let tab = open_settings(cx, handle, &shell);
    search(cx, handle, &shell, tab, "scroll speed");
    click_label(cx, handle, "Reset Scroll speed");
    assert_eq!(
        cx.update(|cx| shell.read(cx).session().appearance.scroll_speed),
        1.0
    );
    assert!(shows(cx, handle, "1×"));
    close(cx, handle, shell, lab);
}

// ---------------------------------------------------------------------------------------
// resource_text_size_tests.rs

const TB: &str = "test-bible";
const HEB: &str = "heb-test";

/// The window over the fixtures plus TB and HEB, with TB's Tab focused and HEB's beside it.
fn launch(cx: &mut TestAppContext, name: &str) -> (AnyWindowHandle, Entity<Shell>, support::Lab) {
    let (mut session, lab) = support::session(name);
    for r in [
        support::numbered_bible(TB, "Test Bible", "TB", false),
        support::numbered_bible(HEB, "Hebrew test", "HEB", true),
    ] {
        support::add_resource(&mut session, &lab, &r);
    }
    let (handle, shell) = open_session(cx, session, obs_ui_gpui::tokens::WINDOW_WIDTH);
    run(cx, &shell, "resource.open", json!({ "id": TB }));
    settle(cx, handle);
    let tb = tab_titled(cx, &shell, "TB");
    run(
        cx,
        &shell,
        "resource.open",
        json!({ "id": HEB, "split": true }),
    );
    settle(cx, handle);
    cx.update(|cx| shell.update(cx, |s, _| s.session_mut().workspace.user_focused(tb)));
    settle(cx, handle);
    (handle, shell, lab)
}

fn size_of(cx: &mut TestAppContext, shell: &Entity<Shell>, resource: &str) -> f32 {
    cx.update(|cx| shell.read(cx).session().text_size_of(resource))
}

/// The size Tab `tab`'s pane lays its text out at.
fn view_size(cx: &mut TestAppContext, shell: &Entity<Shell>, tab: TabId) -> f32 {
    cx.update(|cx| {
        let pane = shell.read(cx).pane(tab).cloned().expect("a reading pane");
        pane.read(cx).view().settings().size
    })
}

/// Click the ⋯ (Tab menu) button in Tab `title`'s header.
fn open_tab_menu(cx: &mut TestAppContext, handle: AnyWindowHandle, title: &str) {
    click_label(cx, handle, &format!("More for {title}"));
}

/// Acceptance: the ⋯ menu has the Text size row (A−, slider, A+, the size, Reset); a change
/// applies live, the menu stays open, and dragging the slider re-lays the text out on the
/// frames of the drag; only that Resource changes; Reset returns it to the global size.
#[gpui_kit::test]
fn the_tab_menu_row_changes_the_resources_size_live_and_the_menu_stays_open(
    cx: &mut TestAppContext,
) {
    let (handle, shell, lab) = launch(cx, "text-size-menu-row");
    let tb = tab_titled(cx, &shell, "TB");
    let heb = tab_titled(cx, &shell, "HEB");
    let default = cx.update(|cx| shell.read(cx).session().text.size);
    open_tab_menu(cx, handle, "TB");
    // A−, A+ and Reset, by their names.
    for text in [
        "Text size · TB",
        "follows Text size",
        "Smaller text for TB",
        "Larger text for TB",
        "Reset the Text size of TB",
    ] {
        assert!(
            shows(cx, handle, text),
            "{text:?} not in {:?}",
            all_shown(cx, handle)
        );
    }
    assert!(shows(cx, handle, &format!("{default:.0} pt")));
    // The menu's own items are still there below it.
    assert!(shows(cx, handle, "Close Tab"));

    click_label(cx, handle, "Larger text for TB");
    assert_eq!(size_of(cx, &shell, TB), default + 1.0);
    assert!(shows(cx, handle, "Close Tab"), "the menu stays open");
    assert!(shows(cx, handle, "own size"), "{:?}", all_shown(cx, handle));
    click_label(cx, handle, "Larger text for TB");
    assert_eq!(size_of(cx, &shell, TB), default + 2.0);
    assert_eq!(
        view_size(cx, &shell, tb),
        default + 2.0,
        "the text is laid out at it"
    );
    assert_eq!(view_size(cx, &shell, heb), default, "only TB's Resource");
    assert!(shows(cx, handle, "Close Tab"), "the menu stays open");

    // Drag the slider to its right end: the size grows frame by frame, and the open view
    // follows on the same frame, so the reader sees it while dragging.
    let (slider, role, label) = node(cx, handle, "Text size for TB,").expect("the slider");
    assert_eq!(role, Some(Role::Slider));
    assert_eq!(
        label,
        format!("Text size for TB, {:.0} points", default + 2.0)
    );
    let from = slider.center();
    let to = point(slider.origin.x + slider.size.width + px(40.0), from.y);
    with_window(cx, handle, |w, cx| {
        w.pointer_move(from, cx);
        w.dispatch_event(
            gpui_kit::InputEvent::to_platform_input(MouseDownEvent {
                button: MouseButton::Left,
                position: from,
                modifiers: Modifiers::default(),
                click_count: 1,
                first_mouse: false,
            }),
            cx,
        );
        w.frame(cx);
    });
    let mut seen = Vec::new();
    for i in 1..=10 {
        let at = from + (to - from) * (i as f32 / 10.0);
        with_window(cx, handle, |w, cx| {
            w.dispatch_event(
                gpui_kit::InputEvent::to_platform_input(MouseMoveEvent {
                    position: at,
                    pressed_button: Some(MouseButton::Left),
                    modifiers: Modifiers::default(),
                }),
                cx,
            );
            w.frame(cx);
        });
        let size = size_of(cx, &shell, TB);
        with_window(cx, handle, |_, _| ());
        assert_eq!(
            view_size(cx, &shell, tb),
            size,
            "the view is at the size on every frame"
        );
        if seen.last() != Some(&size) {
            seen.push(size);
        }
    }
    with_window(cx, handle, |w, cx| {
        w.dispatch_event(
            gpui_kit::InputEvent::to_platform_input(MouseUpEvent {
                button: MouseButton::Left,
                position: to,
                modifiers: Modifiers::default(),
                click_count: 1,
            }),
            cx,
        );
        w.frame(cx);
    });
    settle(cx, handle);
    assert!(seen.len() >= 3, "the size changed while dragging: {seen:?}");
    assert_eq!(
        size_of(cx, &shell, TB),
        obs_engine::appearance::TEXT_SIZE_MAX
    );
    assert!(shows(cx, handle, "Close Tab"), "the menu stays open");

    // Reset: TB follows the global size again.
    click_label(cx, handle, "Reset the Text size of TB");
    assert_eq!(
        cx.update(|cx| shell.read(cx).session().resource_text_sizes().get(TB)),
        None
    );
    assert_eq!(view_size(cx, &shell, tb), default);
    assert!(shows(cx, handle, "follows Text size"));
    close(cx, handle, shell, lab);
}

/// Decision: the Aa button opens the Text size row alone in one click; the slider is keyboard
/// operable with an accessible name, and the size survives a restart.
#[gpui_kit::test]
fn the_aa_button_opens_the_slider_in_one_click_and_the_keyboard_works_it(cx: &mut TestAppContext) {
    let (handle, shell, lab) = launch(cx, "text-size-aa");
    let tb = tab_titled(cx, &shell, "TB");
    let default = cx.update(|cx| shell.read(cx).session().text.size);
    let (aa, role, _) = node(cx, handle, "Text size for TB").expect("the Aa button");
    assert_eq!(role, Some(Role::Button));
    click_at(cx, handle, aa.center());
    assert!(
        shows(cx, handle, "Text size · TB"),
        "{:?}",
        all_shown(cx, handle)
    );
    assert!(!shows(cx, handle, "Close Tab"), "only the Text size row");

    // The keyboard: Tab to the slider, arrows change the size.
    let slider = format!("Text size for TB, {default:.0} points");
    for _ in 0..40 {
        if focused_label(cx, handle).as_deref() == Some(slider.as_str()) {
            break;
        }
        press(cx, handle, "tab");
    }
    assert_eq!(focused_label(cx, handle).as_deref(), Some(slider.as_str()));
    press(cx, handle, "right");
    press(cx, handle, "right");
    assert_eq!(size_of(cx, &shell, TB), default + 2.0);
    assert_eq!(
        focused_label(cx, handle),
        Some(format!("Text size for TB, {:.0} points", default + 2.0))
    );
    press(cx, handle, "left");
    assert_eq!(size_of(cx, &shell, TB), default + 1.0);
    assert_eq!(view_size(cx, &shell, tb), default + 1.0);
    close_window(cx, handle, shell);

    // Kept in the User database: a restart opens TB at it.
    let (handle, shell) = reopen(cx, &lab);
    assert_eq!(size_of(cx, &shell, TB), default + 1.0);
    close(cx, handle, shell, lab);
}

/// #396 review B2: the Tab's slider still changes its Resource after the dock is rebuilt (a
/// Layout applied, a Tab docked: new Tab views for the same Tab ids).
#[gpui_kit::test]
fn the_slider_still_works_after_the_dock_is_rebuilt(cx: &mut TestAppContext) {
    let (handle, shell, lab) = launch(cx, "text-size-rebuilt");
    let default = cx.update(|cx| shell.read(cx).session().text.size);
    // The ⋯ menu makes TB's slider.
    open_tab_menu(cx, handle, "TB");
    assert!(node(cx, handle, "Text size for TB,").is_some());
    press(cx, handle, "escape");
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            (s.session_mut().workspace).push_effect(obs_engine::Effect::Rebuild);
            cx.notify();
        })
    });
    settle(cx, handle);
    let tb = tab_titled(cx, &shell, "TB");
    open_tab_menu(cx, handle, "TB");
    // Down goes through the menu's commands, then the Text size row's stops.
    let slider = format!("Text size for TB, {default:.0} points");
    for _ in 0..8 {
        if focused_label(cx, handle).as_deref() == Some(slider.as_str()) {
            break;
        }
        press(cx, handle, "down");
    }
    assert_eq!(focused_label(cx, handle).as_deref(), Some(slider.as_str()));
    press(cx, handle, "right");
    assert_eq!(size_of(cx, &shell, TB), default + 1.0);
    assert_eq!(view_size(cx, &shell, tb), default + 1.0);
    close(cx, handle, shell, lab);
}

/// #396 review N9: the Aa menu is closed, not left open with nothing drawn, when its Tab no
/// longer has a Text size Resource (a Search Tab whose results went, here a Tab made the
/// Library's).
#[gpui_kit::test]
fn the_aa_menu_closes_when_the_tab_loses_its_text_size_resource(cx: &mut TestAppContext) {
    let (handle, shell, lab) = launch(cx, "text-size-aa-gone");
    let tb = tab_titled(cx, &shell, "TB");
    let view = cx.update(|cx| shell.read(cx).dock_map().views.get(&tb).cloned().unwrap());
    let (aa, _, _) = node(cx, handle, "Text size for TB").expect("the Aa button");
    click_at(cx, handle, aa.center());
    assert_eq!(
        cx.update(|cx| view.read(cx).open_menu()),
        Some(obs_ui_gpui::workspace::HeaderMenu::TextSize)
    );
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            let ws = &mut s.session_mut().workspace;
            ws.tab_mut(tb).unwrap().kind = TabKind::Library;
            cx.notify();
        })
    });
    settle(cx, handle);
    assert_eq!(cx.update(|cx| view.read(cx).open_menu()), None);
    close(cx, handle, shell, lab);
}

/// Acceptance: Ctrl+Alt with +, = ; − ; 0 changes the focused Tab's Resource (⌘⌥ on macOS),
/// as a US keyboard reports them (+ is Shift+=); Ctrl+Plus and Ctrl+Minus still change the
/// global size, which no longer moves a Resource with its own.
#[gpui_kit::test]
fn ctrl_alt_keys_size_the_focused_resource_and_ctrl_keys_the_global_size(cx: &mut TestAppContext) {
    let (handle, shell, lab) = launch(cx, "text-size-keys");
    let tb = tab_titled(cx, &shell, "TB");
    // The keyboard in TB's Tab.
    let pane = cx.update(|cx| shell.read(cx).pane(tb).cloned().unwrap());
    with_window(cx, handle, |w, cx| {
        let f = pane.read(cx).focus_handle().clone();
        w.focus(&f, cx);
    });
    let default = cx.update(|cx| shell.read(cx).session().text.size);
    let global = |cx: &mut TestAppContext| cx.update(|cx| shell.read(cx).session().text.size);
    press(cx, handle, "secondary-alt-=");
    assert_eq!(size_of(cx, &shell, TB), default + 1.0, "Ctrl+Alt+=");
    press(cx, handle, "secondary-alt-shift-=");
    assert_eq!(
        size_of(cx, &shell, TB),
        default + 2.0,
        "Ctrl+Alt+Shift+= (+)"
    );
    press(cx, handle, "secondary-alt-+");
    assert_eq!(size_of(cx, &shell, TB), default + 3.0, "Ctrl+Alt+numpad +");
    press(cx, handle, "secondary-alt--");
    assert_eq!(size_of(cx, &shell, TB), default + 2.0, "Ctrl+Alt+−");
    assert_eq!(global(cx), default, "not the global size");
    assert_eq!(size_of(cx, &shell, HEB), default, "not another Resource");

    // The global keys still work, with Shift as a US keyboard holds it for +, and move HEB,
    // which follows, but not TB.
    press(cx, handle, "secondary-shift-=");
    press(cx, handle, "secondary-=");
    assert_eq!(global(cx), default + 2.0, "Ctrl+Plus");
    assert_eq!(size_of(cx, &shell, HEB), default + 2.0);
    assert_eq!(
        size_of(cx, &shell, TB),
        default + 2.0,
        "its own size, not moved"
    );
    press(cx, handle, "secondary--");
    assert_eq!(global(cx), default + 1.0, "Ctrl+Minus");
    assert_eq!(size_of(cx, &shell, TB), default + 2.0);

    press(cx, handle, "secondary-alt-0");
    assert_eq!(
        cx.update(|cx| shell.read(cx).session().resource_text_sizes().get(TB)),
        None,
        "Ctrl+Alt+0"
    );
    assert_eq!(
        size_of(cx, &shell, TB),
        default + 1.0,
        "follows the global size again"
    );
    press(cx, handle, "secondary-0");
    assert_eq!(size_of(cx, &shell, TB), default, "Ctrl+0");
    assert_eq!(view_size(cx, &shell, tb), default);
    close(cx, handle, shell, lab);
}

/// Acceptance: Settings → Text and fonts lists the Resources with their own size, each with
/// Reset, and Reset all; its search finds it by "font size" and "zoom".
#[gpui_kit::test]
fn settings_lists_own_sizes_with_reset_and_reset_all(cx: &mut TestAppContext) {
    let (handle, shell, lab) = launch(cx, "text-size-settings");
    let default = cx.update(|cx| shell.read(cx).session().text.size);
    run(
        cx,
        &shell,
        "view.resource_text_size",
        json!({ "resource": TB, "value": 24 }),
    );
    run(
        cx,
        &shell,
        "view.resource_text_size",
        json!({ "resource": HEB, "value": 30 }),
    );
    run(cx, &shell, "app.settings", json!({}));
    settle(cx, handle);
    let tab = tab_titled(cx, &shell, "Settings");
    for query in ["font size", "zoom"] {
        search(cx, handle, &shell, tab, query);
        assert!(
            shows(cx, handle, "Resources with their own Text size"),
            "{query}: {:?}",
            all_shown(cx, handle)
        );
    }
    search(cx, handle, &shell, tab, "own text size");
    for text in ["TB — 24 pt", "HEB — 30 pt", "Reset all"] {
        assert!(
            shows(cx, handle, text),
            "{text:?} not in {:?}",
            all_shown(cx, handle)
        );
    }
    click_label(cx, handle, "Reset the Text size of TB");
    assert_eq!(size_of(cx, &shell, TB), default);
    assert_eq!(size_of(cx, &shell, HEB), 30.0);
    assert!(!shows(cx, handle, "TB — 24 pt"));
    click_label(cx, handle, "Reset all Resources with their own Text size");
    assert!(cx.update(|cx| shell.read(cx).session().resource_text_sizes().is_empty()));
    assert!(!shows(cx, handle, "HEB — 30 pt"));
    close(cx, handle, shell, lab);
}

// ---------------------------------------------------------------------------------------
// page_tone_tests.rs: the Settings part

/// Acceptance (#240): Settings shows the Page tone in effect: what Auto shows in this theme,
/// and that a chosen tone stays in every theme.
#[gpui_kit::test]
fn settings_shows_the_page_tone_in_effect(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "settings-page-tone");
    run(cx, &shell, "view.theme", json!({ "value": "light" }));
    run(cx, &shell, "app.settings", json!({ "split": true }));
    settle(cx, handle);
    let tab = tab_titled(cx, &shell, "Settings");
    // Its search narrows Settings to Theme and Page tone.
    search(cx, handle, &shell, tab, "page tone");
    let auto_light = "Showing Paper pages now: Auto follows the theme.";
    assert!(shows(cx, handle, auto_light), "{:?}", all_shown(cx, handle));
    run(cx, &shell, "view.theme", json!({ "value": "dark" }));
    settle(cx, handle);
    assert!(shows(
        cx,
        handle,
        "Showing Dark pages now: Auto follows the theme."
    ));
    run(cx, &shell, "view.page_tone", json!({ "value": "sepia" }));
    settle(cx, handle);
    assert!(
        shows(
            cx,
            handle,
            "Showing Sepia pages in every theme. Choose Auto to follow the theme."
        ),
        "{:?}",
        all_shown(cx, handle)
    );
    close(cx, handle, shell, lab);
}

/// The header boxes window `handle` shows: each one's name and whether it has the keyboard.
fn header_boxes(cx: &mut TestAppContext, handle: AnyWindowHandle) -> Vec<(String, bool)> {
    with_window(cx, handle, |w, _| {
        (w.find_all_by_role(Role::TextInput).into_iter())
            .filter(|e| e.visible())
            .filter_map(|e| Some((e.label()?.to_string(), e.focused() == Some(true))))
            .collect()
    })
}

/// #396 review N1: Settings' and the User guide's search boxes are named as egui names them
/// (`shell.rs` `HeaderBox::Filter`; the egui a11y audit's `keyboard_only_settings` finds
/// Settings' by it, with the keyboard in it after Ctrl+,). Other Filter boxes keep
/// "Filter <Tab>".
#[gpui_kit::test]
fn the_settings_and_user_guide_search_boxes_are_named_as_egui_names_them(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "settings-box-names");
    open_settings(cx, handle, &shell);
    let boxes = header_boxes(cx, handle);
    assert!(
        boxes.contains(&("Search settings".to_string(), true)),
        "{boxes:?}"
    );
    run(cx, &shell, "help.user_guide", json!({}));
    settle(cx, handle);
    let boxes = header_boxes(cx, handle);
    assert!(
        boxes.iter().any(|(name, _)| name == "Search the guide"),
        "{boxes:?}"
    );
    run(cx, &shell, "help.keyboard_shortcuts", json!({}));
    settle(cx, handle);
    let boxes = header_boxes(cx, handle);
    assert!(
        boxes
            .iter()
            .any(|(name, _)| name == "Filter Keyboard shortcuts"),
        "{boxes:?}"
    );
    assert!(
        !(boxes.iter()).any(|(name, _)| name == "Filter Settings" || name == "Filter User guide"),
        "{boxes:?}"
    );
    close(cx, handle, shell, lab);
}
