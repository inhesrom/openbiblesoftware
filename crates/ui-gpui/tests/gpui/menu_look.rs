//! The menus as egui's draw them (#479): a menu on the window fill (egui's `Frame::menu`: the
//! field colour) inside egui's menu margin (`inset::POPOVER`), its rows a control tall
//! (`interact_size.y`) and egui's item spacing (`space::S`) apart, a separator a row of that
//! spacing with the rule across it; each command its icon (egui's `icons::for_command`, in the
//! muted colour) or a blank of its room before its label, `space::XS` (egui's `icon_spacing`)
//! between them; its shortcut in the label's size, muted; a submenu's row egui's ▸ at its right
//! (`SubMenuButton::arrow_atom`: a triangle 0.35 × 0.55 of egui's `icon_width`, in the ink).
//!
//! What a frame painted is read as the contrast audit reads it (`support::paint`), in the
//! Page tone tests' window (`page_tone.rs`).

#![cfg(any(target_os = "linux", target_os = "macos"))]

use crate::page_tone::{Open, close, launch, painted, settle};
use crate::support;

use gpui_base::test_support::ElementSnapshot;
use gpui_kit::{Bounds, HeadlessAppContext, Hsla, InputEvent as _, Pixels, Role};
use obs_ui_gpui::tokens::{inset, size, space, text};
use support::Driver as _;
use support::paint::{PaintedFill, PaintedFrame};

/// egui's `Spacing::icon_width`, which its submenu arrow is drawn in.
const ICON_WIDTH: f32 = 14.0;

fn logical(b: Bounds<Pixels>) -> Bounds<f32> {
    Bounds::new(
        gpui_kit::point(f32::from(b.origin.x), f32::from(b.origin.y)),
        gpui_kit::size(f32::from(b.size.width), f32::from(b.size.height)),
    )
}

fn colour(c: obs_engine::Rgb) -> Hsla {
    obs_ui_gpui::tokens::rgba(c).into()
}

/// Open the menu bar's `menu`; the elements of the frame then.
fn open_menu(cx: &mut HeadlessAppContext, o: &Open, menu: &str) -> Vec<ElementSnapshot> {
    cx.update_window(o.handle, |_, w, cx| w.click_label(menu, cx))
        .unwrap();
    settle(cx, o);
    cx.update_window(o.handle, |_, w, cx| {
        w.frame(cx);
        w.elements()
    })
    .unwrap()
}

/// The menu item labelled `label`.
fn item(elements: &[ElementSnapshot], label: &str) -> Bounds<f32> {
    let e = (elements.iter())
        .find(|e| {
            e.visible()
                && e.label() == Some(label)
                && matches!(e.role(), Some(Role::MenuItem | Role::MenuItemCheckBox))
        })
        .unwrap_or_else(|| panic!("the {label:?} item: {elements:?}"));
    logical(e.bounds())
}

/// The icons painted inside `row`.
fn icons_in(frame: &PaintedFrame, row: &Bounds<f32>) -> Vec<PaintedFill> {
    (frame.icons.iter())
        .filter(|i| row.contains(&i.bounds.center()))
        .cloned()
        .collect()
}

/// The left of the first glyph painted inside `row` over the menu (after paint order `over`),
/// right of `from`.
fn text_left(frame: &PaintedFrame, row: &Bounds<f32>, over: u32, from: f32) -> f32 {
    (frame.glyphs.iter())
        .filter(|g| row.contains(&g.bounds.center()) && g.order > over && g.bounds.left() > from)
        .map(|g| g.bounds.left())
        .fold(f32::MAX, f32::min)
}

#[test]
fn menus_have_egui_s_icons_spacing_and_submenu_arrows() {
    let mut cx = support::paint::context();
    let o = launch(&mut cx, "menu-look");
    let ch = cx.update(|cx| obs_ui_gpui::theme::look(cx).chrome);
    let elements = open_menu(&mut cx, &o, "File");
    let frame = painted(&mut cx, &o);
    let library = item(&elements, "Library");
    let import = item(&elements, "Import…");
    let starter = item(&elements, "Starter library");
    let save = item(&elements, "Save Layout as…");
    // The menu: on the field (the smallest fill round its rows), the first row egui's menu
    // margin inside its edge.
    let fill = (frame.fills.iter())
        .filter(|f| f.bounds.contains(&library.center()) && f.bounds.contains(&save.center()))
        .min_by(|a, b| {
            let area = |f: &PaintedFill| f.bounds.size.width * f.bounds.size.height;
            area(a).total_cmp(&area(b))
        })
        .cloned()
        .expect("the menu's fill");
    let menu = fill.bounds;
    assert_eq!(
        fill.color,
        colour(ch.field),
        "the menu on the field: {fill:?}"
    );
    let edge = obs_ui_gpui::tokens::stroke::HAIR;
    assert!(
        (library.top() - (menu.top() + edge + inset::POPOVER.1)).abs() < 1.0
            && (library.left() - (menu.left() + edge + inset::POPOVER.0)).abs() < 1.0,
        "the first row {library:?} egui's menu margin inside {menu:?}"
    );
    // Rows a control tall, egui's item spacing apart; a separator a row of it with the rule.
    assert!(
        (library.size.height - size::CONTROL).abs() < 0.5,
        "a row is {} tall: {library:?}",
        size::CONTROL
    );
    assert!(
        (import.top() - library.bottom() - space::S).abs() < 0.5,
        "rows {} apart: {library:?} {import:?}",
        space::S
    );
    assert!(
        (save.top() - starter.bottom() - 3.0 * space::S).abs() < 0.5,
        "a separator: {} between {starter:?} and {save:?}",
        3.0 * space::S
    );
    // Library's icon, muted, `space::XXS` (egui's menu button padding) in from the row; the
    // label `space::XS` after the icon's room; Save Layout as… has no icon, a blank of its
    // room, so its label lines up.
    let icons = icons_in(&frame, &library);
    assert_eq!(icons.len(), 1, "Library's icon: {icons:?}");
    let icon = &icons[0];
    assert_eq!(icon.color, colour(ch.muted), "a muted icon: {icon:?}");
    assert!(
        (icon.bounds.left() - (library.left() + space::XXS)).abs() < 1.0
            && (icon.bounds.size.width - size::ICON).abs() < 0.5,
        "the icon {icon:?} {} wide at the row's padding in {library:?}",
        size::ICON
    );
    let label = library.left() + space::XXS + size::ICON + space::XS;
    let library_text = text_left(&frame, &library, fill.order, icon.bounds.right());
    assert!(
        library_text >= label - 0.5 && library_text < label + 2.0,
        "Library's label at {library_text}, after the icon's room and egui's icon spacing \
         ({label})"
    );
    assert!(
        icons_in(&frame, &save).is_empty(),
        "Save Layout as… has no icon"
    );
    let save_text = text_left(&frame, &save, fill.order, save.left());
    assert!(
        (save_text - library_text).abs() < 2.0,
        "the labels line up: {save_text} {library_text}"
    );
    // The shortcut: the label's size, muted.
    let shortcut: Vec<_> = (frame.glyphs.iter())
        .filter(|g| {
            library.contains(&g.bounds.center())
                && g.order > fill.order
                && g.color == colour(ch.muted)
        })
        .collect();
    assert!(
        !shortcut.is_empty() && shortcut.iter().all(|g| (g.size - text::BODY).abs() < 0.5),
        "Library's shortcut at {} points: {shortcut:?}",
        text::BODY
    );
    cx.update_window(o.handle, |_, w, cx| w.press("escape", cx))
        .unwrap();
    settle(&mut cx, &o);
    // View → Theme: egui's ▸, a triangle pointing right in the ink at the row's right.
    let elements = open_menu(&mut cx, &o, "View");
    let frame = painted(&mut cx, &o);
    let theme = item(&elements, "Theme");
    // A long menu's rows keep their height (the View menu is taller than this window: it
    // scrolls).
    for label in ["Settings", "Theme", "Larger text", "Smaller text", "Fonts"] {
        let row = item(&elements, label);
        assert!(
            (row.size.height - size::CONTROL).abs() < 0.5,
            "View → {label} is {} tall: {row:?}",
            size::CONTROL
        );
    }
    let arrows: Vec<_> = (frame.paths.iter())
        .filter(|p| theme.contains(&p.bounds.center()))
        .collect();
    assert_eq!(arrows.len(), 1, "Theme's ▸: {arrows:?}");
    let arrow = arrows[0];
    assert_eq!(arrow.color, colour(ch.ink), "▸ in the ink: {arrow:?}");
    assert!(
        (arrow.bounds.size.width - 0.35 * ICON_WIDTH).abs() < 1.0
            && (arrow.bounds.size.height - 0.55 * ICON_WIDTH).abs() < 1.0,
        "▸ is 0.35 × 0.55 of egui's icon width: {arrow:?}"
    );
    let centre = theme.right() - space::XXS - ICON_WIDTH / 2.0;
    assert!(
        (arrow.bounds.center().x - centre).abs() < 1.0
            && (arrow.bounds.center().y - theme.center().y).abs() < 1.0,
        "▸ {arrow:?} in its square at the row's right {theme:?}"
    );
    cx.update_window(o.handle, |_, w, cx| w.press("escape", cx))
        .unwrap();
    settle(&mut cx, &o);
    // The right-click menu on a word of the KJV's first line: its actions with egui's icons
    // (`with_icon`): Copy's, and none for Highlight styles.
    let kjv = cx.update(|cx| {
        let ws = &o.shell.read(cx).session().workspace;
        (ws.tabs())
            .find(|t| matches!(&t.kind, obs_engine::TabKind::Resource(id) if id == "kjv-strongs"))
            .map(|t| t.id)
            .expect("the KJV")
    });
    let pane = cx.update(|cx| o.shell.read(cx).pane(kjv).unwrap().read(cx).bounds());
    let at = gpui_kit::point(
        pane.left() + gpui_kit::px(200.0),
        pane.top() + gpui_kit::px(26.0),
    );
    cx.update_window(o.handle, |_, w, cx| {
        w.pointer_move(at, cx);
        for down in [true, false] {
            let e = (
                gpui_kit::MouseButton::Right,
                at,
                gpui_kit::Modifiers::default(),
            );
            if down {
                w.dispatch_event(
                    gpui_kit::MouseDownEvent {
                        button: e.0,
                        position: e.1,
                        modifiers: e.2,
                        click_count: 1,
                        first_mouse: false,
                    }
                    .to_platform_input(),
                    cx,
                );
            } else {
                w.dispatch_event(
                    gpui_kit::MouseUpEvent {
                        button: e.0,
                        position: e.1,
                        modifiers: e.2,
                        click_count: 1,
                    }
                    .to_platform_input(),
                    cx,
                );
            }
        }
    })
    .unwrap();
    settle(&mut cx, &o);
    let elements = cx
        .update_window(o.handle, |_, w, cx| {
            w.frame(cx);
            w.elements()
        })
        .unwrap();
    let frame = painted(&mut cx, &o);
    let copy = item(&elements, "Copy");
    let icons = icons_in(&frame, &copy);
    assert!(
        icons.len() == 1 && icons[0].color == colour(ch.muted),
        "Copy's icon, muted: {icons:?}"
    );
    let styles = item(&elements, "Highlight styles");
    let none = icons_in(&frame, &styles);
    assert!(
        none.is_empty(),
        "Highlight styles has none, as egui's: {none:?}"
    );
    // Its rows egui's item spacing apart (`ui.vertical`), and egui's separator after Highlight
    // styles (egui `context_menu.rs` `actions_ui`).
    let note = item(&elements, "Note…");
    let search = item(&elements, "Search this");
    assert!(
        (search.top() - copy.bottom() - space::S).abs() < 0.5,
        "right-click rows {} apart: {copy:?} {search:?}",
        space::S
    );
    assert!(
        (note.top() - styles.bottom() - 3.0 * space::S).abs() < 0.5,
        "a separator: {} between {styles:?} and {note:?}",
        3.0 * space::S
    );
    // The targets' column too: a target's kind, then its value, egui's item spacing apart.
    let targets: Vec<Bounds<f32>> = (elements.iter())
        .filter(|e| {
            e.visible()
                && e.role() == Some(Role::MenuItem)
                && e.label().is_some_and(|l| l.contains(": "))
        })
        .map(|e| logical(e.bounds()))
        .collect();
    assert!(targets.len() >= 2, "two targets at least: {elements:?}");
    let kind = text::SMALL;
    let between = targets[1].top() - targets[0].bottom();
    assert!(
        between >= 2.0 * space::S + kind - 0.5,
        "targets {between} apart: S, the next one's kind ({kind} points of text or more), S"
    );
    // The Verse's actions: egui's separator after the Verse Guides.
    let verse = (elements.iter())
        .find(|e| e.visible() && e.label().is_some_and(|l| l.starts_with("Verse: ")))
        .map(|e| e.bounds().center())
        .unwrap_or_else(|| panic!("the Verse target: {elements:?}"));
    cx.update_window(o.handle, |_, w, cx| {
        w.pointer_move(verse, cx);
        w.frame(cx);
    })
    .unwrap();
    settle(&mut cx, &o);
    let elements = cx
        .update_window(o.handle, |_, w, cx| {
            w.frame(cx);
            w.elements()
        })
        .unwrap();
    let comparison = item(&elements, "Text Comparison");
    let copy_verse = item(&elements, "Copy with reference");
    let guide = item(&elements, "Passage Guide");
    let exegetical = item(&elements, "Exegetical Guide");
    assert!(
        (exegetical.top() - guide.bottom() - space::S).abs() < 0.5,
        "rows {} apart: {guide:?} {exegetical:?}",
        space::S
    );
    assert!(
        (copy_verse.top() - comparison.bottom() - 3.0 * space::S).abs() < 0.5,
        "a separator: {} between {comparison:?} and {copy_verse:?}",
        3.0 * space::S
    );
    close(&mut cx, o);
}
