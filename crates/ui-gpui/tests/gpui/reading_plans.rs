//! Reading plans on GPUI (#147, #397), driven headlessly. Ports the egui
//! `reading_plans_tests.rs` by the same name: Tools → Reading plans, the New plan form, Today's
//! reading on the menu bar, ticking a Reading off, and Reschedule after three missed days. A
//! real `.obr` BSB fixture and a real User database in a scratch folder. Also: the form's
//! Custom plan, Bible drop-down and weekdays, and Delete… from the keyboard alone.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use std::path::Path;

use gpui_kit::TestAppContext;
use obs_engine::testing::bibles::{bible, v, write_library};
use obs_engine::{PlanDate, TabKind, Tool};
use obs_scripture::{Book, Verse};
use obs_ui_gpui::reading_plans::{self, START_PLAN};
use support::tool_tabs::*;

/// A BSB fixture of Genesis 1-8, every Verse.
fn write_bsb(root: &Path) {
    let mut text: Vec<(Verse, String)> = Vec::new();
    for (chapter, count) in [
        (1, 31),
        (2, 25),
        (3, 24),
        (4, 26),
        (5, 32),
        (6, 22),
        (7, 24),
        (8, 22),
    ] {
        for n in 1..=count {
            text.push((
                v(Book::Genesis, chapter, n),
                format!(
                    "Genesis {chapter}:{n}. In the beginning God created the heavens and the \
                     earth, and the Spirit of God was hovering over the face of the waters."
                ),
            ));
        }
    }
    let verses: Vec<(Verse, &str)> = text.iter().map(|(v, t)| (*v, t.as_str())).collect();
    write_library(
        &root.join("library"),
        &[bible("bsb", "BSB", &verses, None, &[])],
    );
}

/// Launch on `root`'s User database with BSB as the ★ Bible, on `today`.
fn launch_on(cx: &mut TestAppContext, root: &Path, today: &str) -> T {
    let mut s = session_at(root, &["bsb"]);
    s.pretend_today(PlanDate::parse(today).unwrap());
    open(cx, s, root)
}

fn pretend_today(cx: &mut TestAppContext, t: &T, today: &str) {
    cx.update(|cx| {
        t.shell.update(cx, |s, cx| {
            s.session_mut()
                .pretend_today(PlanDate::parse(today).unwrap());
            cx.notify();
        })
    });
    frames(cx, t, 3);
}

fn plans(cx: &mut TestAppContext, t: &T) -> Vec<obs_engine::ReadingPlan> {
    cx.update(|cx| t.shell.read(cx).session().reading_plans().to_vec())
}

fn texts_starting(cx: &mut TestAppContext, t: &T, start: &str) -> Vec<String> {
    shown_texts(cx, t)
        .into_iter()
        .filter(|s| s.starts_with(start))
        .collect()
}

/// Ports `reading_plans_tests.rs::bible_in_a_year_from_today_shows_todays_passages_ticks_them_off_and_reschedules`.
#[gpui_kit::test]
fn bible_in_a_year_from_today_shows_todays_passages_ticks_them_off_and_reschedules(
    cx: &mut TestAppContext,
) {
    let root = scratch("plans-today");
    write_bsb(&root);
    let t = launch_on(cx, &root, "2026-11-05");
    assert!(texts_starting(cx, &t, "Today: ").is_empty());

    // Tools → Reading plans: with no plan yet, the New plan form is open.
    menu_command(cx, &t, "Tools", "Reading plans");
    let tool = tab_of(cx, &t, &TabKind::Tool(Tool::ReadingPlans)).expect("the Tool opened");
    let header = cx.update(|cx| {
        t.shell
            .read(cx)
            .session()
            .workspace
            .tab(tool)
            .unwrap()
            .header_box()
    });
    assert_eq!(header, obs_engine::HeaderBox::Keyless);
    for text in [
        "New Reading plan",
        "Bible in a year (canonical)",
        "Bible in a year (chronological)",
        "Bible in a year (M'Cheyne)",
        "New Testament in 90 days",
        "Psalms and Proverbs monthly",
        "Custom: chosen books over N days",
        "Mon",
        "Sun",
    ] {
        assert_shows(cx, &t, text);
    }
    click(cx, &t, START_PLAN);

    // Bible in a year from today: today's Passages are listed, and on the menu bar.
    let all = plans(cx, &t);
    assert_eq!(all.len(), 1);
    let plan = &all[0];
    assert_eq!(plan.template, "bible-canonical");
    assert_eq!(plan.bible_id, "bsb");
    let today = PlanDate::parse("2026-11-05").unwrap();
    let first = plan.due_on(today)[0].label.clone();
    assert!(first.starts_with("Gen 1-"), "{first}");
    assert_shows(cx, &t, &first);
    let toolbar = format!("Today: {first}");
    assert_shows(cx, &t, &toolbar);
    assert!(texts_starting(cx, &t, "Behind by").is_empty());
    // The form closed once the plan was made.
    assert!(!shows(cx, &t, "New Reading plan"));

    // One click on the menu bar opens today's reading in BSB at Genesis 1.
    click(cx, &t, &toolbar);
    let bsb = tab_of(cx, &t, &TabKind::Resource("bsb".into())).expect("BSB opened");
    let at = cx.update(|cx| {
        (t.shell.read(cx).session().workspace.tab(bsb)).and_then(|t| t.history.current())
    });
    assert_eq!(at, Some(v(Book::Genesis, 1, 1)));

    // Ticking it off advances the plan: today is done, tomorrow's Reading is next.
    run_ok(cx, &t, "tool.reading_plans", serde_json::json!({}));
    click(cx, &t, &format!("Mark {first} read"));
    let plan = plans(cx, &t)[0].clone();
    assert_eq!(plan.read_count(), 1);
    assert!(plan.readings[0].read);
    assert_shows(cx, &t, "Today's reading");
    // The check is named for a screen reader (egui draws the image `[circle-check]`).
    assert_shows(cx, &t, "Today's reading, done");
    let tomorrow = plan.readings[1].label.clone();
    assert_shows(cx, &t, &tomorrow);

    // Three days go by unread: the plan is behind by three days.
    pretend_today(cx, &t, "2026-11-09");
    let behind = shown_texts(cx, &t)
        .iter()
        .filter(|s| *s == "Behind by 3 days")
        .count();
    assert_eq!(behind, 2, "menu bar and plan: {:?}", shown_texts(cx, &t));
    assert_shows(cx, &t, "Missed");

    // Reschedule spreads the rest over the days left, keeping the last day.
    let end = plan.end();
    click(cx, &t, reading_plans::RESCHEDULE);
    let plan = plans(cx, &t)[0].clone();
    let now = PlanDate::parse("2026-11-09").unwrap();
    assert_eq!(plan.behind_days(now), 0);
    assert_eq!(plan.end(), end);
    assert!(plan.readings.iter().all(|r| r.read || r.day >= now));
    assert!(texts_starting(cx, &t, "Behind by").is_empty());
    let due: Vec<&str> = plan.due_on(now).iter().map(|r| r.label.as_str()).collect();
    assert!(!due.is_empty());
    let toolbar = format!("Today: {}", due.join("; "));
    assert_shows(cx, &t, &toolbar);
    let root = quit(cx, t);

    // The plan and its progress are still there after a restart.
    let t = launch_on(cx, &root, "2026-11-09");
    let all = plans(cx, &t);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].read_count(), 1);
    assert_eq!(all[0].behind_days(now), 0);
    close(cx, t);
}

/// The form's Custom plan (its books and days), the Bible drop-down and the weekdays, and a
/// plan deleted after Delete… asks, from the keyboard alone (the egui `plan_form`,
/// `plan_card`).
#[gpui_kit::test]
fn a_custom_plan_is_made_from_the_keyboard_and_delete_asks_first(cx: &mut TestAppContext) {
    let root = scratch("plans-custom");
    write_bsb(&root);
    let t = launch_on(cx, &root, "2026-11-05");
    run_ok(cx, &t, "tool.reading_plans", serde_json::json!({}));
    // Custom: chosen books over N days, its fields under it.
    click(cx, &t, reading_plans::CUSTOM_LABEL);
    assert_shows(cx, &t, reading_plans::BOOKS_LABEL);
    // Start plan waits for the books.
    let start = lowest(cx, &t, START_PLAN);
    assert_eq!(start.disabled(), Some(true), "{start:?}");
    click(cx, &t, reading_plans::BOOKS_LABEL);
    type_text(cx, &t, "Gen");
    // The Bible drop-down, from the keyboard: Down and Enter choose BSB.
    click(
        cx,
        &t,
        &format!(
            "{}: {}",
            reading_plans::BIBLE_LABEL,
            reading_plans::FIRST_BIBLE_SHOWN
        ),
    );
    assert_eq!(focused(cx, &t).as_deref(), Some(reading_plans::FIRST_BIBLE));
    press(cx, &t, "down");
    press(cx, &t, "enter");
    assert_shows(cx, &t, "Bible: BSB — BSB (test)");
    // Read on weekdays only.
    click(cx, &t, "Sat");
    click(cx, &t, "Sun");
    click(cx, &t, START_PLAN);
    let all = plans(cx, &t);
    assert_eq!(all.len(), 1, "a plan made");
    assert_eq!(all[0].template, "custom");
    assert_eq!(all[0].bible_id, "bsb");
    assert!(!all[0].weekdays.has(5) && !all[0].weekdays.has(6));
    assert!(all[0].weekdays.has(0));
    // New plan… opens the form again, and Cancel closes it.
    click(cx, &t, reading_plans::NEW_PLAN);
    assert_shows(cx, &t, "New Reading plan");
    click(cx, &t, "Cancel");
    assert!(!shows(cx, &t, "New Reading plan"));
    // Delete… asks first.
    click(cx, &t, reading_plans::DELETE);
    assert_shows(cx, &t, reading_plans::DELETE_ASK);
    click(cx, &t, "Cancel");
    assert_eq!(plans(cx, &t).len(), 1);
    click(cx, &t, reading_plans::DELETE);
    click(cx, &t, "Delete");
    assert!(plans(cx, &t).is_empty());
    // With no plan the form shows again.
    assert_shows(cx, &t, "New Reading plan");
    close(cx, t);
}

/// Port of a11y_audit_tests `keyboard_only_reading_plans`: the Command box opens Reading plans;
/// Tab reaches Start plan and Enter starts the plan the form shows; Ctrl+W (Cmd+W) closes it.
#[gpui_kit::test]
fn keyboard_only_reading_plans(cx: &mut TestAppContext) {
    let root = scratch("kb-reading-plans");
    write_bsb(&root);
    let t = launch_on(cx, &root, "2026-11-05");
    command(cx, &t, "reading plans");
    assert_eq!(
        focused_kind(cx, &t),
        Some(TabKind::Tool(Tool::ReadingPlans))
    );
    tab_to(cx, &t, START_PLAN);
    press(cx, &t, "enter");
    settle(cx, &t);
    assert_eq!(plans(cx, &t).len(), 1);
    press(cx, &t, "secondary-w");
    assert!(tab_of(cx, &t, &TabKind::Tool(Tool::ReadingPlans)).is_none());
    close(cx, t);
}
