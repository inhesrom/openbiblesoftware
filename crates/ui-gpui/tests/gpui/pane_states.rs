//! The empty, loading and error states of a Resource Tab and its Contents pane (#223) on
//! GPUI, ported from the egui `pane_states_tests.rs` under the same names; and in
//! `people_states`, the Factbook's, the Atlas's and the Timeline's parts of the same tests
//! (#392). The other surfaces' states (the Guides', the other Tools', the Library's) come with
//! their tickets. #380 ported the Resource Tab's own: `tests/gpui/resource_tabs.rs`'s
//! `a_resource_with_nothing_to_read_offers_where_it_shows` and
//! `an_unreadable_resource_hides_its_error_until_details_and_retry_reads_it_again`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use gpui_kit::{AnyWindowHandle, AppContext as _, Bounds, Entity, TestAppContext, point, px, size};
use obs_engine::{TabId, TabKind};
use obs_ui_gpui::Shell;
use serde_json::json;
use support::Driver;

fn open(cx: &mut TestAppContext, name: &str) -> (AnyWindowHandle, Entity<Shell>, support::Lab) {
    let (mut session, lab) = support::session(name);
    session.appearance.reduce_motion = true;
    let (handle, shell) = cx.update(|cx| {
        obs_ui_gpui::install(cx);
        let bounds = Bounds {
            origin: point(px(0.), px(0.)),
            size: size(
                px(obs_ui_gpui::tokens::WINDOW_WIDTH),
                px(obs_ui_gpui::tokens::WINDOW_HEIGHT),
            ),
        };
        let options = obs_ui_gpui::main_window_options(Some(bounds), cx);
        obs_ui_gpui::open_main_window(session, options, cx).unwrap()
    });
    (handle, shell, lab)
}

fn close(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    shell: Entity<Shell>,
    lab: support::Lab,
) {
    drop(shell);
    cx.update_window(handle, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    drop(lab);
}

fn settle(cx: &mut TestAppContext, handle: AnyWindowHandle) {
    for _ in 0..4 {
        cx.update_window(handle, |_, window, cx| window.frame(cx))
            .unwrap();
        cx.run_until_parked();
    }
}

/// A Resource Tab for `id` with its Contents pane open (the egui tests' `open_contents`).
fn open_contents(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    shell: &Entity<Shell>,
    id: &str,
) -> TabId {
    let tab = cx.update(|cx| {
        shell.update(cx, |s, cx| {
            cx.notify();
            let out = s.run("resource.open", &json!({ "id": id, "split": true }));
            let tab = TabId(out.unwrap()["tab"].as_u64().unwrap());
            s.run("tab.contents", &json!({ "tab": tab.0, "on": true }));
            tab
        })
    });
    settle(cx, handle);
    tab
}

fn shows(cx: &mut TestAppContext, handle: AnyWindowHandle, label: &str) -> bool {
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        window
            .elements()
            .iter()
            .any(|e| e.label() == Some(label) && e.visible())
    })
    .unwrap()
}

/// Acceptance (#223): every empty state explains itself and offers one Button; clicking it
/// changes what the Tab shows. Here the Resource Tab's: "Resource: nothing to read" (TIPNR's
/// Show Abraham opens the Factbook), "Contents: empty" (Close Contents closes the pane) and
/// "Notes: empty" (Open the Library, #395).
#[gpui_kit::test]
fn empty_states_offer_a_button_that_fills_the_tab(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "states-empty");
    settle(cx, handle);
    let tab = open_contents(cx, handle, &shell, "tipnr");
    assert!(
        shows(cx, handle, obs_ui_gpui::contents::CLOSE),
        "the Contents pane is empty"
    );
    cx.update_window(handle, |_, window, cx| {
        window.click_label(obs_ui_gpui::contents::CLOSE, cx);
    })
    .unwrap();
    settle(cx, handle);
    let open = cx.update(|cx| {
        shell
            .read(cx)
            .session()
            .workspace
            .tab(tab)
            .unwrap()
            .contents
    });
    assert!(!open, "the Contents pane is still open");
    assert!(!shows(cx, handle, obs_ui_gpui::contents::CLOSE));
    // The Resource itself has nothing to read: its Button goes where its data shows.
    cx.update_window(handle, |_, window, cx| {
        window.click_label("Show Abraham", cx)
    })
    .unwrap();
    settle(cx, handle);
    let focused = cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        ws.focused().and_then(|t| ws.tab(t)).map(|t| t.kind.clone())
    });
    assert_eq!(focused, Some(TabKind::Guide(obs_engine::Guide::Factbook)));
    // "Notes: empty" (#395): Open the Library opens it.
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            s.run("tool.notes", &serde_json::json!({ "split": true }));
            cx.notify();
        })
    });
    settle(cx, handle);
    assert!(
        shows(cx, handle, "Open the Library"),
        "the Notes Tool is empty"
    );
    cx.update_window(handle, |_, window, cx| {
        window.click_label("Open the Library", cx)
    })
    .unwrap();
    settle(cx, handle);
    let focused = cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        ws.focused().and_then(|t| ws.tab(t)).map(|t| t.kind.clone())
    });
    assert_eq!(focused, Some(TabKind::Library));
    close(cx, handle, shell, lab);
}

/// The gallery's "Contents: loading" state: while the Contents is being built, the pane says
/// so (the egui gallery holds the build the same way).
#[gpui_kit::test]
fn the_contents_pane_says_it_is_loading_while_it_is_built(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "states-contents-loading");
    settle(cx, handle);
    cx.update(|cx| shell.update(cx, |s, _| s.hold_contents(true)));
    open_contents(cx, handle, &shell, "kjv-strongs");
    assert!(shows(cx, handle, obs_ui_gpui::contents::LOADING));
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            s.hold_contents(false);
            cx.notify();
        })
    });
    settle(cx, handle);
    assert!(!shows(cx, handle, obs_ui_gpui::contents::LOADING));
    assert!(shows(cx, handle, "Genesis"));
    close(cx, handle, shell, lab);
}

/// The Contents pane's loading state draws the shared loading component's skeleton under its
/// line, as egui's `loading_state` does: three faint bars, `share::SKELETON` of the pane's room
/// (the text pipeline's placeholder bar's height), gone once the Contents is built.
#[gpui_kit::test]
fn the_contents_pane_loading_state_draws_the_skeleton_bars(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "states-contents-skeleton");
    settle(cx, handle);
    cx.update(|cx| shell.update(cx, |s, _| s.hold_contents(true)));
    open_contents(cx, handle, &shell, "kjv-strongs");
    let bars = skeleton_bars(cx, handle);
    assert_eq!(bars.len(), 3, "the skeleton's bars: {bars:?}");
    let room = f32::from(bars[0].size.width);
    let line = obs_ui_gpui::tokens::text::LABEL_LINE;
    for (bar, share) in bars.iter().zip(obs_ui_gpui::tokens::share::SKELETON) {
        assert!(
            (f32::from(bar.size.width) - room * share).abs() < 0.5,
            "{bar:?} is not {share} of {room}"
        );
        let height = line * obs_ui_gpui::tokens::scale::PLACEHOLDER_HEIGHT;
        assert!((f32::from(bar.size.height) - height).abs() < 0.5, "{bar:?}");
    }
    assert!(
        bars.windows(2).all(|w| w[0].origin.y < w[1].origin.y),
        "the bars are one under another: {bars:?}"
    );
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            s.hold_contents(false);
            cx.notify();
        })
    });
    settle(cx, handle);
    assert!(skeleton_bars(cx, handle).is_empty());
    close(cx, handle, shell, lab);
}

/// The loading skeleton's bars drawn in the window, top first.
fn skeleton_bars(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
) -> Vec<Bounds<gpui_kit::Pixels>> {
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        let mut bars: Vec<_> = window
            .elements()
            .iter()
            .filter(|e| e.visible() && format!("{:?}", e.path()).contains("loading-skeleton"))
            .map(|e| e.bounds())
            .collect();
        bars.sort_by(|a, b| a.origin.y.partial_cmp(&b.origin.y).unwrap());
        bars
    })
    .unwrap()
}

// ---------------------------------------------------------------------------------------
// The Factbook's, the Atlas's and the Timeline's states (#392).

mod people_states {
    use gpui_kit::{Modifiers, TestAppContext};
    use obs_engine::{
        Guide, GuideSection, JobContext, JobMode, Library, SectionData, SectionSource, TabId,
        TabKind, Tool,
    };
    use obs_model::Key;
    use serde_json::{Value, json};

    use super::support;
    use super::support::people::*;

    /// What the failing reads say: the error the Details show.
    const DETAIL: &str = "disk read error at block 7";

    /// Guide sections that fail (the egui `FailingSections`).
    #[derive(Debug)]
    struct FailingSections;

    impl SectionSource for FailingSections {
        fn compute(
            &self,
            _: &Library,
            _: &Key,
            _: GuideSection,
            _: &JobContext,
        ) -> Result<SectionData, String> {
            Err(DETAIL.into())
        }
    }

    /// The gallery's fixtures (the Starter subset and Theographic's events), the default
    /// layout.
    fn launch(cx: &mut TestAppContext, name: &str) -> Open {
        let (mut session, lab) = support::session_with(name, JobMode::Inline);
        let tipnr = obs_engine::testing::tipnr();
        support::add_resource(
            &mut session,
            &lab,
            &obs_engine::testing::theographic(Some(&tipnr)),
        );
        let o = open_session(cx, session, lab);
        run(cx, &o, "layout.reset", json!({}));
        o
    }

    fn open_split(cx: &mut TestAppContext, o: &Open, id: &str, mut params: Value) {
        params["split"] = json!(true);
        run(cx, o, id, params);
    }

    /// An error state: its Retry and Details.
    fn error_shown(cx: &mut TestAppContext, o: &Open) -> bool {
        has_label(cx, o, obs_ui_gpui::workspace::RETRY)
            && has_label(cx, o, obs_ui_gpui::workspace::DETAILS)
    }

    /// A loading state's line: what is loading.
    fn loading_shown(cx: &mut TestAppContext, o: &Open) -> bool {
        texts(cx, o).iter().any(|t| {
            ["Loading", "Looking up", "Finding", "Reading"]
                .iter()
                .any(|s| t.starts_with(s))
        })
    }

    /// A state's name, what brings it about, and the kind of Tab it shows in.
    type Case = (&'static str, fn(&mut TestAppContext, &Open), TabKind);

    /// Each error state of the Factbook, the Atlas and the Timeline: what brings it about.
    fn error_cases() -> Vec<Case> {
        vec![
            (
                "Factbook: error",
                |cx, o| {
                    o.shell.update(cx, |s, _| {
                        s.session_mut()
                            .guides
                            .set_source(std::sync::Arc::new(FailingSections));
                    });
                    let entity = json!({ "entity": "Abraham@Gen.11.26-1Pe" });
                    open_split(cx, o, "guide.factbook", entity);
                    settle(cx, o);
                },
                TabKind::Guide(Guide::Factbook),
            ),
            (
                "Atlas: error",
                |cx, o| {
                    o.shell.update(cx, |s, _| s.tool_queries_mut().hold(true));
                    open_split(cx, o, "tool.atlas", json!({ "passage": "Acts 13" }));
                    o.shell.update(cx, |s, cx| {
                        s.tool_queries_mut().fail_held(DETAIL);
                        cx.notify();
                    });
                    frames(cx, o, 2);
                },
                TabKind::Tool(Tool::Atlas),
            ),
            (
                "Timeline: error",
                |cx, o| {
                    o.shell.update(cx, |s, _| s.tool_queries_mut().hold(true));
                    open_split(cx, o, "tool.timeline", json!({}));
                    o.shell.update(cx, |s, cx| {
                        s.tool_queries_mut().fail_held(DETAIL);
                        cx.notify();
                    });
                    frames(cx, o, 2);
                },
                TabKind::Tool(Tool::Timeline),
            ),
        ]
    }

    /// The Factbook, Atlas and Timeline part of
    /// `pane_states_tests.rs::error_states_hide_the_error_until_details_and_retry_asks_again`
    /// (#223): each error state says what failed in plain words, with Retry and Details; the
    /// error itself shows only after Details, and Retry asks again (the surface is loading,
    /// not failed).
    #[gpui_kit::test]
    fn error_states_hide_the_error_until_details_and_retry_asks_again(cx: &mut TestAppContext) {
        for (name, open, kind) in error_cases() {
            let o = launch(cx, &format!("states-{}", name.replace([':', ' '], "-")));
            open(cx, &o);
            assert_eq!(focused_kind(cx, &o), Some(kind), "{name}");
            assert!(
                error_shown(cx, &o),
                "{name} is not on screen: {:?}",
                texts(cx, &o)
            );
            let raw = |cx: &mut TestAppContext| texts(cx, &o).iter().any(|t| t.contains(DETAIL));
            assert!(!raw(cx), "{name}: the raw error is on screen");
            let details = controls(cx, &o)
                .into_iter()
                .find(|(l, ..)| l == obs_ui_gpui::workspace::DETAILS)
                .unwrap()
                .1;
            click_at(cx, &o, details.center(), Modifiers::default());
            assert!(raw(cx), "{name}: Details does not show the error");
            assert!(has_label(cx, &o, obs_ui_gpui::workspace::HIDE_DETAILS));
            click_label(cx, &o, obs_ui_gpui::workspace::HIDE_DETAILS);
            assert!(!raw(cx), "{name}: Hide details leaves the error shown");
            // Retry, with nothing running the new attempt yet (the inline jobs are not
            // pumped; the places and the Timeline are still held).
            let retry = controls(cx, &o)
                .into_iter()
                .find(|(l, ..)| l == obs_ui_gpui::workspace::RETRY)
                .unwrap_or_else(|| panic!("{name}: no Retry"))
                .1;
            click_at(cx, &o, retry.center(), Modifiers::default());
            assert!(
                loading_shown(cx, &o),
                "{name}: Retry did not ask again: {:?}",
                texts(cx, &o)
            );
            close(cx, o);
        }
    }

    /// The Atlas part of `pane_states_tests.rs::empty_states_offer_a_button_that_fills_the_tab`
    /// ("Atlas: empty"): with no Passage, Show Acts 13 shows Acts 13.
    #[gpui_kit::test]
    fn empty_states_offer_a_button_that_fills_the_tab(cx: &mut TestAppContext) {
        let o = launch(cx, "states-atlas-empty");
        let library = tab_of(cx, &o, &TabKind::Library).unwrap();
        o.shell.update(cx, |s, cx| {
            let ws = &mut s.session_mut().workspace;
            ws.user_focused(library);
            let request = obs_engine::OpenRequest {
                panel: None,
                split: true,
            };
            let tab = ws.open(TabKind::Tool(Tool::Atlas), "Atlas".into(), request);
            ws.user_focused(tab);
            cx.notify();
        });
        frames(cx, &o, 2);
        assert!(has_label(cx, &o, obs_ui_gpui::atlas::SHOW_EXAMPLE));
        click_label(cx, &o, obs_ui_gpui::atlas::SHOW_EXAMPLE);
        settle(cx, &o);
        assert!(
            !has_label(cx, &o, obs_ui_gpui::atlas::SHOW_EXAMPLE),
            "still empty"
        );
        assert!(
            texts(cx, &o).iter().any(|t| t.contains("Acts 13")),
            "Acts 13 not shown: {:?}",
            texts(cx, &o)
        );
        close(cx, o);
    }

    /// Empty states sit at the top left of their Tab's page, the Button under the text at its
    /// left, as egui's `components::empty_state` lays them out in its page (#472; before, GPUI
    /// centred them, lower): the Guides with no Key, a Resource with nothing to read and the
    /// empty Notes Tool, which egui puts `space::XXXL` below its header (`notes_tab.rs`
    /// `add_space(space::XXXL)` before the empty state).
    #[gpui_kit::test]
    fn empty_states_sit_at_the_top_left_of_their_page(cx: &mut TestAppContext) {
        use obs_ui_gpui::{factbook, passage_guide, topic_guide, word_study};
        let o = launch(cx, "states-empty-top-left");
        // Each in a Panel of its own beside the default layout's.
        let reset = |cx: &mut TestAppContext| {
            run(cx, &o, "layout.reset", json!({}));
        };
        let open_unkeyed = |cx: &mut TestAppContext, guide: Guide, title: &str| {
            reset(cx);
            let library = tab_of(cx, &o, &TabKind::Library).unwrap();
            o.shell.update(cx, |s, cx| {
                let ws = &mut s.session_mut().workspace;
                ws.user_focused(library);
                let request = obs_engine::OpenRequest {
                    panel: None,
                    split: true,
                };
                let tab = ws.open(TabKind::Guide(guide), title.into(), request);
                ws.user_focused(tab);
                cx.notify();
            });
            frames(cx, &o, 2);
        };
        let mut cases: Vec<(String, TabId, String, String)> = Vec::new();
        for (guide, title, message, button) in [
            (
                Guide::PassageGuide,
                "Passage Guide",
                passage_guide::EMPTY_HINT,
                passage_guide::SHOW_EXAMPLE,
            ),
            (
                Guide::ExegeticalGuide,
                "Exegetical Guide",
                passage_guide::EMPTY_HINT,
                passage_guide::SHOW_EXAMPLE,
            ),
            (
                Guide::WordStudy,
                "Word Study",
                word_study::EMPTY_HINT,
                word_study::SHOW_EXAMPLE,
            ),
            (
                Guide::TopicGuide,
                "Topic Guide",
                topic_guide::EMPTY_HINT,
                topic_guide::SHOW_EXAMPLE,
            ),
            (
                Guide::Factbook,
                "Factbook",
                factbook::EMPTY_HINT,
                factbook::SHOW_EXAMPLE,
            ),
        ] {
            open_unkeyed(cx, guide, title);
            let tab = focused(cx, &o).unwrap();
            cases.push((title.into(), tab, message.into(), button.into()));
            check_top_left(cx, &o, cases.last().unwrap(), 0.0);
        }
        reset(cx);
        open_split(cx, &o, "resource.open", json!({ "id": "tipnr" }));
        settle(cx, &o);
        let tab = focused(cx, &o).unwrap();
        check_top_left(
            cx,
            &o,
            &(
                "TIPNR".into(),
                tab,
                "TIPNR has no text to read: its people and places show in the Factbook, the \
                 Atlas and the Timeline."
                    .into(),
                "Show Abraham".into(),
            ),
            0.0,
        );
        reset(cx);
        open_split(cx, &o, "tool.notes", json!({}));
        settle(cx, &o);
        let tab = focused(cx, &o).unwrap();
        check_top_left(
            cx,
            &o,
            &(
                "Notes".into(),
                tab,
                "No Notes or Highlights yet. Select text in a Bible, then pick a colour, or \
                 Note to write one."
                    .into(),
                "Open the Library".into(),
            ),
            obs_ui_gpui::tokens::space::XXXL,
        );
        close(cx, o);
    }

    /// The empty state `(what, tab, message, button)`: the message at the top of Tab `tab`'s
    /// page, `space_above` points (at zoom 1) under its header, the Button under it at its
    /// left.
    fn check_top_left(
        cx: &mut TestAppContext,
        o: &Open,
        (what, tab, message, button): &(String, TabId, String, String),
        space_above: f32,
    ) {
        let text = control_in(cx, o, *tab, message)
            .unwrap_or_else(|| panic!("{what}: no {message:?}: {:?}", texts(cx, o)));
        let action =
            control_in(cx, o, *tab, button).unwrap_or_else(|| panic!("{what}: no {button:?}"));
        // The header's lowest control above the message (not one in a column beside it, as
        // the Notes Tool's Notebooks): the Tab's page starts under it.
        let mine = format!("\"tab-view\", {})", tab.0);
        let header = controls(cx, o)
            .into_iter()
            .filter(|(_, b, path)| {
                path.contains(&mine)
                    && b.bottom() <= text.top()
                    && b.right() > text.left()
                    && b.left() < text.right()
            })
            .map(|(_, b, _)| b.bottom())
            .fold(gpui_kit::px(0.0), |a, b| if b > a { b } else { a });
        assert!(
            (action.left() - text.left()).abs() < gpui_kit::px(1.0),
            "{what}: the Button is not at the text's left: {action:?} {text:?}"
        );
        assert!(action.top() >= text.bottom(), "{what}: {action:?} {text:?}");
        let above = gpui_kit::px(space_above);
        assert!(
            text.top() >= header + above && text.top() < header + above + gpui_kit::px(32.0),
            "{what}: the text is not {space_above}pt under the header: {text:?}, the header ends \
             at {header:?}"
        );
    }

    /// The Factbook, Atlas and Timeline part of
    /// `pane_states_tests.rs::no_tab_is_blank_in_an_empty_library` (#223): with nothing in the
    /// Library, each says something in its own pane, opened as the audit opens it.
    #[gpui_kit::test]
    fn no_tab_is_blank_in_an_empty_library(cx: &mut TestAppContext) {
        for (i, (id, params, kind)) in [
            (
                "guide.factbook",
                json!({ "name": "John" }),
                TabKind::Guide(Guide::Factbook),
            ),
            (
                "tool.atlas",
                json!({ "passage": "Acts 13" }),
                TabKind::Tool(Tool::Atlas),
            ),
            (
                "tool.timeline",
                json!({ "passage": "1 Kings 6" }),
                TabKind::Tool(Tool::Timeline),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let o = setup_with(cx, &format!("states-blank-{i}"), &[], JobMode::Inline);
            open_split(cx, &o, id, params);
            settle(cx, &o);
            let tab = focused(cx, &o).unwrap();
            assert_eq!(kind_of(cx, &o, tab), Some(kind.clone()));
            let mine = format!("\"tab-view\", {})", tab.0);
            // Below the Tab's header strip: its own pane.
            let header = controls(cx, &o)
                .into_iter()
                .filter(|(_, _, path)| path.contains(&mine))
                .map(|(_, b, _)| b.top())
                .fold(gpui_kit::px(f32::MAX), |a, b| if b < a { b } else { a });
            let said: Vec<String> = shown(cx, &o)
                .into_iter()
                .filter(|s| s.in_tab(tab) && s.bounds.top() > header + gpui_kit::px(40.0))
                .filter(|s| !s.text.trim().is_empty())
                .map(|s| s.text)
                .collect();
            assert!(!said.is_empty(), "{kind:?} is blank in an empty Library");
            close(cx, o);
        }
    }
}
