//! The Page tone hint (#240) on GPUI (#482): a light Page tone the user chose (Paper or Sepia)
//! is kept when the theme turns dark, and the first time it does, a hint at the bottom of the
//! window offers Auto, once per User database. Ported from the egui `page_tone_tests.rs`, by
//! the same names (its Settings part is in `settings.rs`, its reading surfaces in the
//! surfaces' own files).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, TestAppContext, px};
use obs_engine::{PageTone, TabId, Theme};
use obs_reading::TonePalette;
use obs_ui_gpui::Shell;
use obs_ui_gpui::page_tone::hint_text;
use serde_json::json;
use support::Driver as _;
use support::pane;
use support::windows::{self, click_label, label_at, run, settle, shows};

/// The hint's question, as it reads for `tone`.
fn hint(tone: &str) -> String {
    format!("Page tone is set to {tone}. Use Auto to follow the theme?")
}

/// The BSB open at Genesis 1:1 (the egui `open_bsb`).
fn open_bsb(cx: &mut TestAppContext, name: &str) -> pane::Open {
    pane::open(cx, &format!("page-tone-{name}"), &[], "bsb", "Gen 1:1")
}

/// The page Tab `tab`'s reading pane is drawn on.
fn page_of(cx: &mut TestAppContext, shell: &Entity<Shell>, tab: TabId) -> obs_engine::Rgb {
    cx.update(|cx| {
        let pane = shell.read(cx).pane(tab).cloned().expect("the BSB's pane");
        pane.read(cx).palette().page
    })
}

fn appearance(cx: &mut TestAppContext, shell: &Entity<Shell>) -> (PageTone, Theme) {
    cx.update(|cx| {
        let a = &shell.read(cx).session().appearance;
        (a.page_tone, a.theme)
    })
}

/// `view.theme` to `theme`, then the frames that show it.
fn theme(cx: &mut TestAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>, theme: &str) {
    run(cx, shell, "view.theme", json!({ "value": theme }));
    settle(cx, handle);
}

#[test]
fn the_hint_reads_as_egui_s() {
    assert_eq!(hint_text(PageTone::Paper), hint("Paper"));
    assert_eq!(hint_text(PageTone::Sepia), hint("Sepia"));
}

/// Acceptance (#240): Paper chosen explicitly is kept when the theme turns dark, and the hint
/// offering Auto appears that once: not on the next switch, nor after a restart. Its Use Auto
/// button turns the page dark at once.
#[gpui_kit::test]
fn an_explicit_paper_choice_is_kept_and_the_hint_appears_once(cx: &mut TestAppContext) {
    let o = open_bsb(cx, "hint");
    let (handle, shell, tab) = (o.handle, o.shell.clone(), o.tab);
    theme(cx, handle, &shell, "light");
    run(cx, &shell, "view.page_tone", json!({ "value": "paper" }));
    settle(cx, handle);
    assert!(
        !shows(cx, handle, &hint("Paper")),
        "no hint in a light theme"
    );
    theme(cx, handle, &shell, "dark");
    assert_eq!(appearance(cx, &shell).0, PageTone::Paper);
    assert_eq!(page_of(cx, &shell, tab), TonePalette::PAPER.page);
    assert!(
        shows(cx, handle, &hint("Paper")),
        "{:?}",
        windows::all_shown(cx, handle)
    );
    // Keep Paper: the hint goes, the page stays Paper.
    click_label(cx, handle, "Keep Paper");
    assert!(!shows(cx, handle, &hint("Paper")));
    assert_eq!(appearance(cx, &shell).0, PageTone::Paper);
    // Never again: not on the next switch to Dark …
    theme(cx, handle, &shell, "light");
    theme(cx, handle, &shell, "dark");
    assert!(!shows(cx, handle, &hint("Paper")), "the hint appears once");
    assert_eq!(page_of(cx, &shell, tab), TonePalette::PAPER.page);
    // … nor after a restart with the same User database.
    let pane::Open {
        handle,
        shell,
        pane,
        lab,
        ..
    } = o;
    drop(pane);
    windows::close_window(cx, handle, shell);
    let (handle, shell) = windows::reopen(cx, &lab);
    assert_eq!(appearance(cx, &shell), (PageTone::Paper, Theme::Dark));
    theme(cx, handle, &shell, "light");
    theme(cx, handle, &shell, "dark");
    assert!(!shows(cx, handle, &hint("Paper")), "once per User database");
    windows::close(cx, handle, shell, lab);
}

/// The hint's Use Auto runs View → Page tone → Auto: the pages turn dark with the theme.
#[gpui_kit::test]
fn the_page_tone_hint_use_auto_follows_the_theme(cx: &mut TestAppContext) {
    let o = open_bsb(cx, "use-auto");
    let (handle, shell, tab) = (o.handle, o.shell.clone(), o.tab);
    theme(cx, handle, &shell, "light");
    run(cx, &shell, "view.page_tone", json!({ "value": "sepia" }));
    settle(cx, handle);
    theme(cx, handle, &shell, "dark");
    assert_eq!(page_of(cx, &shell, tab), TonePalette::SEPIA.page);
    click_label(cx, handle, "Use Auto");
    assert!(!shows(cx, handle, &hint("Sepia")));
    assert_eq!(appearance(cx, &shell).0, PageTone::Auto);
    assert_eq!(page_of(cx, &shell, tab), TonePalette::DARK.page);
    pane::close(cx, o);
}

/// The hint sits as egui's: over the bottom of the window in its middle, two toast rises
/// (`size::TOAST_RISE`) above its edge, so above a toast; it stays open, back in a light
/// theme, until answered, over a toast on screen, and closes when the Page tone is changed
/// elsewhere. It asks for no frames of its own.
#[gpui_kit::test]
fn the_page_tone_hint_sits_above_a_toast_until_answered(cx: &mut TestAppContext) {
    let o = open_bsb(cx, "place");
    let (handle, shell) = (o.handle, o.shell.clone());
    theme(cx, handle, &shell, "light");
    run(cx, &shell, "view.page_tone", json!({ "value": "paper" }));
    settle(cx, handle);
    theme(cx, handle, &shell, "dark");
    theme(cx, handle, &shell, "light");
    let question = hint("Paper");
    let at = label_at(cx, handle, &question).expect("the hint, back in a light theme");
    let window = windows::with_window(cx, handle, |w, _| w.viewport_size());
    let rise = cx
        .update(|cx| obs_ui_gpui::theme::look(cx).pt(2.0 * obs_ui_gpui::tokens::size::TOAST_RISE));
    // Its frame: the question's frame is the hint's Dialog.
    let frame = windows::with_window(cx, handle, |w, _| {
        w.elements()
            .into_iter()
            .find(|e| {
                e.role() == Some(gpui_kit::Role::Dialog) && e.label() == Some(question.as_str())
            })
            .map(|e| e.bounds())
    })
    .expect("the hint's frame");
    assert!(frame.contains(&at.center()), "{frame:?} {at:?}");
    assert!(
        (frame.center().x - window.width / 2.0).abs() < px(1.0),
        "{frame:?} in {window:?}"
    );
    assert!(
        (window.height - frame.bottom() - px(rise)).abs() < px(1.0),
        "{frame:?} in {window:?}, {rise} above the edge"
    );
    // A toast on screen too: the hint is over it, clear of it.
    shell.update(cx, |s, cx| {
        s.session_mut()
            .workspace
            .push_effect(obs_engine::Effect::Message("Saved".into()));
        cx.notify();
    });
    settle(cx, handle);
    let toast = windows::with_window(cx, handle, |w, _| {
        w.elements()
            .into_iter()
            .find(|e| e.role() == Some(gpui_kit::Role::Status) && e.label() == Some("Saved"))
            .map(|e| e.bounds())
    })
    .expect("the toast");
    assert!(
        frame.bottom() <= toast.top(),
        "the hint {frame:?} is not above the toast {toast:?}"
    );
    assert!(shows(cx, handle, &question), "a toast does not close it");
    // Once idle, drawn again with the hint (and the toast) on screen, the window asks for no
    // frame at all.
    pane::scheduled_frames(cx, &o);
    for _ in 0..3 {
        shell.update(cx, |_, cx| cx.notify());
        let asked = cx
            .update_window(handle, |_, window, cx| {
                window.frame(cx);
                window.simulate_next_frame(cx)
            })
            .unwrap();
        assert_eq!(asked, 0, "the hint asked for {asked} frames");
    }
    assert!(shows(cx, handle, &question), "it stays until answered");
    // The Page tone changed from View → Page tone closes it.
    run(cx, &shell, "view.page_tone", json!({ "value": "sepia" }));
    settle(cx, handle);
    assert!(!shows(cx, handle, &question));
    pane::close(cx, o);
}
