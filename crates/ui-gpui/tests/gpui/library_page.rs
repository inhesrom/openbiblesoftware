//! The Library Tab's page as egui's `library_body` draws it (#476): on the page white
//! (`components::page_frame`, the field colour) under the ground egui leaves between a Tab's
//! header and its body (its `item_spacing.y`), the language chips and the Collections row each a
//! control tall (egui's `interact_size.y`) with egui's item spacing between them, and `space::XS`
//! more before the list; no ← → in its header (a Filter Tab, #489).
//!
//! What a frame painted is read as the contrast audit reads it (`support::paint`), in the
//! Page tone tests' window (`page_tone.rs`), whose Workspace shows the Library beside a Bible.

#![cfg(any(target_os = "linux", target_os = "macos"))]

use crate::page_tone::{close, launch, painted};
use crate::support;

use gpui_kit::{Bounds, Hsla, Pixels};
use obs_engine::TabKind;
use obs_ui_gpui::tokens::{inset, size, space};
use support::Driver as _;
use support::paint::PaintedFill;

fn logical(b: Bounds<Pixels>) -> Bounds<f32> {
    Bounds::new(
        gpui_kit::point(f32::from(b.origin.x), f32::from(b.origin.y)),
        gpui_kit::size(f32::from(b.size.width), f32::from(b.size.height)),
    )
}

/// The topmost fill painted under `at`, below paint order `before` (what lies under the
/// element painted there).
fn fill_under(fills: &[PaintedFill], at: gpui_kit::Point<f32>, before: u32) -> PaintedFill {
    (fills.iter())
        .filter(|f| f.bounds.contains(&at) && f.order < before)
        .max_by_key(|f| f.order)
        .cloned()
        .expect("a fill")
}

#[test]
fn the_library_is_on_the_page_white_with_egui_s_spacing() {
    let mut cx = support::paint::context();
    let o = launch(&mut cx, "library-page");
    let (tab, title) = cx.update(|cx| {
        let ws = &o.shell.read(cx).session().workspace;
        let t = ws
            .tabs()
            .find(|t| t.kind == TabKind::Library)
            .expect("the Library");
        (t.id, t.title.clone())
    });
    let mine = format!("\"tab-view\", {})", tab.0);
    let elements = cx
        .update_window(o.handle, |_, w, cx| {
            w.frame(cx);
            (w.elements().into_iter())
                .filter(|e| e.visible() && format!("{:?}", e.path()).contains(&mine))
                .collect::<Vec<_>>()
        })
        .unwrap();
    let find = |label: &str| {
        let e = (elements.iter())
            .find(|e| e.label() == Some(label))
            .unwrap_or_else(|| panic!("{label:?} in {elements:?}"));
        logical(e.bounds())
    };
    let labels: Vec<&str> = elements.iter().filter_map(|e| e.label()).collect();
    assert!(
        !labels.contains(&format!("Back in {title}").as_str()),
        "the Library's header has no ←: {labels:?}"
    );
    let more = find(&format!("More for {title}"));
    let english = find("English");
    let new_collection = find(obs_ui_gpui::library::NEW_COLLECTION);
    let list = find(obs_ui_gpui::library::ROWS_LIST);
    let frame = painted(&mut cx, &o);
    let ch = cx.update(|cx| obs_ui_gpui::theme::look(cx).chrome);
    let colour = |c: obs_engine::Rgb| -> Hsla { obs_ui_gpui::tokens::rgba(c).into() };
    // The page: the field colour (egui's `page_frame`), right of the chips.
    let spot = gpui_kit::point(english.right() + 2.0 * size::CONTROL, english.center().y);
    let page = fill_under(&frame.fills, spot, u32::MAX);
    assert_eq!(page.color, colour(ch.field), "the page white: {page:?}");
    // egui's ground between the header and the body: its item spacing, the Panel ground.
    // The header's own fill under ⋯ (not ⋯'s, the Panel's or the window's): a strip across
    // the Panel, less than two lines tall.
    let header = (frame.fills.iter())
        .filter(|f| {
            f.bounds.contains(&more.center())
                && f.bounds.size.width > 4.0 * more.size.width
                && f.bounds.size.height < 2.0 * size::CONTROL + space::L
        })
        .max_by_key(|f| f.order)
        .cloned()
        .expect("the header's fill");
    let gap = gpui_kit::point(spot.x, header.bounds.bottom() + space::S / 2.0);
    let ground = fill_under(&frame.fills, gap, u32::MAX);
    assert_eq!(
        ground.color,
        colour(ch.shell),
        "the ground under the header {header:?}: {ground:?}"
    );
    assert!(
        (page.bounds.top() - (header.bounds.bottom() + space::S)).abs() < 0.5,
        "the page {page:?} starts {} under the header {header:?}",
        space::S
    );
    // The chips' row, then the Collections row, each a control tall, egui's item spacing
    // apart, from the page's inset.
    assert!(
        (english.size.height - size::CONTROL).abs() < 0.5,
        "a language chip is {} tall: {english:?}",
        size::CONTROL
    );
    assert!(
        (english.top() - (page.bounds.top() + inset::PAGE.1)).abs() < 0.5,
        "the chips start the page's inset down: {english:?} in {page:?}"
    );
    let collections_row = english.center().y + size::CONTROL + space::S;
    assert!(
        (new_collection.center().y - collections_row).abs() < 0.5,
        "the Collections row is centred {} under the chips: {new_collection:?} {english:?}",
        size::CONTROL + space::S
    );
    let list_top = collections_row + size::CONTROL / 2.0 + space::S + space::XS;
    assert!(
        (list.top() - list_top).abs() < 0.5,
        "the list starts egui's item spacing and XS under the Collections row: {list:?} \
         (row centred at {collections_row})"
    );
    close(&mut cx, o);
}
