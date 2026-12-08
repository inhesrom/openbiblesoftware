//! The shared components work through the UI (#378): each is found by its accessible name and
//! role, activates by click, takes keyboard focus, and the text field types, composes with an
//! IME, undoes, copies and pastes. Driven headlessly by the test driver (`tests/support`, #379).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use gpui_kit::base::input::InputState;
use gpui_kit::{
    AppContext, Bounds, ClipboardItem, Context, ElementInputHandler, Entity, InputHandler as _,
    IntoElement, ParentElement, Point, Render, Role, SharedString, Styled, TestAppContext, Window,
    WindowBounds, WindowOptions, div, px, size,
};
use obs_ui_gpui::catalogue::{Catalogue, look_named};
use obs_ui_gpui::components as c;
use obs_ui_gpui::icons::Icon;
use obs_ui_gpui::theme;
use support::Driver;

fn open<V: Render>(
    cx: &mut TestAppContext,
    build: impl FnOnce(&mut Window, &mut gpui_kit::App) -> Entity<V>,
) -> (gpui_kit::AnyWindowHandle, Entity<V>) {
    cx.update(|cx| {
        obs_ui_gpui::install(cx);
        let bounds = Bounds {
            origin: Point::default(),
            size: size(px(1280.), px(1400.)),
        };
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            cx,
            build,
        )
        .unwrap()
    })
}

fn undo_key() -> &'static str {
    if cfg!(target_os = "macos") {
        "cmd-z"
    } else {
        "ctrl-z"
    }
}

fn key(k: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("cmd-{k}")
    } else {
        format!("ctrl-{k}")
    }
}

#[gpui_kit::test]
fn every_catalogue_control_is_found_by_its_name_and_role(cx: &mut TestAppContext) {
    let (handle, _) = open(cx, |window, cx| cx.new(|cx| Catalogue::new(window, cx)));
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        for (label, role) in [
            ("Save", Role::Button),
            ("Open", Role::Button),
            ("Add to Favorites", Role::Button),
            ("More", Role::Button),
            ("Notebook name", Role::TextInput),
            ("Search", Role::TextInput),
            ("Words of Jesus in red", Role::Switch),
            ("Paragraphs", Role::RadioButton),
            ("Verse per line", Role::RadioButton),
            ("Remove KJV", Role::Button),
            ("Float", Role::MenuItem),
            ("Close Tab", Role::MenuItem),
            ("Tab menu", Role::Menu),
            ("Word Info", Role::Dialog),
            ("Remove KJV?", Role::Dialog),
            ("Buttons", Role::Heading),
            ("An update is ready.", Role::Status),
            ("Layout saved", Role::Status),
            ("Go back (Alt+Left)", Role::Tooltip),
            ("You are offline.", Role::Status),
            ("Building the Search index…", Role::ProgressIndicator),
            ("KJV could not be opened.", Role::Alert),
        ] {
            let found = window.find_by_label(label);
            assert_eq!(found.role(), Some(role), "{label}");
        }
    })
    .unwrap();
}

#[gpui_kit::test]
fn buttons_toggles_radios_and_chips_act_on_a_click(cx: &mut TestAppContext) {
    let (handle, view) = open(cx, |window, cx| cx.new(|cx| Catalogue::new(window, cx)));
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        window.click_label("Save", cx);
        window.click_label("Save", cx);
        assert_eq!(view.read(cx).clicks, 2);
        assert!(view.read(cx).toggled);
        window.click_label("Words of Jesus in red", cx);
        assert!(!view.read(cx).toggled);
        window.click_label("Verse per line", cx);
        assert_eq!(view.read(cx).choice, 1);
        assert_eq!(
            window.find_by_label("Remove WEB").role(),
            Some(Role::Button)
        );
        window.click_label("Remove WEB", cx);
        let chips: Vec<SharedString> = view.read(cx).chips.clone();
        assert_eq!(chips, vec![SharedString::from("KJV"), "BSB".into()]);
    })
    .unwrap();
}

#[gpui_kit::test]
fn a_click_focuses_a_control_and_tab_moves_the_focus(cx: &mut TestAppContext) {
    let (handle, _) = open(cx, |window, cx| cx.new(|cx| Catalogue::new(window, cx)));
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        window.click_label("Save", cx);
        assert_eq!(window.find_by_label("Save").focused(), Some(true));
        window.press("tab", cx);
        assert_eq!(window.find_by_label("Save").focused(), Some(false));
    })
    .unwrap();
}

struct Field {
    state: Entity<InputState>,
}

impl Render for Field {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = theme::look(cx);
        div().p(px(20.)).child(c::text_field(
            "field",
            &self.state,
            "Notebook name",
            &look,
            window,
            cx,
        ))
    }
}

#[gpui_kit::test]
fn the_text_field_types_composes_undoes_copies_and_pastes(cx: &mut TestAppContext) {
    let (handle, view) = open(cx, |window, cx| {
        cx.new(|cx| Field {
            state: cx.new(|cx| InputState::new(window, cx)),
        })
    });
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        window.click_label("Notebook name", cx);
        let f = window.find_by_label("Notebook name");
        assert_eq!(f.focused(), Some(true));
        assert_eq!(f.label(), Some("Notebook name"));
        assert_eq!(f.role(), Some(Role::TextInput));
        window.type_text("Romans ", cx);
        assert_eq!(
            window.find_by_label("Notebook name").value(),
            Some("Romans ")
        );

        // IME: a marked composition, then committed as one undo step.
        let state = view.read(cx).state.clone();
        let bounds = window.find_by_label("Notebook name").bounds();
        // The text-input protocol a platform IME drives, on the field's own input handler.
        let mut ime = ElementInputHandler::new(bounds, state);
        ime.replace_and_mark_text_in_range(None, "בָּ", Some(1..1), window, cx);
        window.frame(cx);
        assert!(ime.marked_text_range(window, cx).is_some());
        ime.replace_text_in_range(None, "בָּרָא", window, cx);
        window.frame(cx);
        assert_eq!(ime.marked_text_range(window, cx), None);
        assert_eq!(
            window.find_by_label("Notebook name").value(),
            Some("Romans בָּרָא")
        );
        window.press(undo_key(), cx);
        assert_eq!(
            window.find_by_label("Notebook name").value(),
            Some("Romans ")
        );

        // Copy and paste through the clipboard.
        window.press(&key("a"), cx);
        window.press(&key("c"), cx);
        assert_eq!(
            cx.read_from_clipboard().and_then(|c| c.text()).as_deref(),
            Some("Romans ")
        );
        cx.write_to_clipboard(ClipboardItem::new_string("8:28".into()));
        window.press("end", cx);
        window.press(&key("v"), cx);
        assert_eq!(
            window.find_by_label("Notebook name").value(),
            Some("Romans 8:28")
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn switching_the_look_redraws_in_the_same_frame(cx: &mut TestAppContext) {
    let (handle, _) = open(cx, |window, cx| cx.new(|cx| Catalogue::new(window, cx)));
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        assert!(!theme::look(cx).chrome.dark);
        window.click_label("Dark", cx);
        assert!(
            theme::look(cx).chrome.dark,
            "Dark is current after the click"
        );
        window.click_label("High contrast", cx);
        let l = theme::look(cx);
        assert!(l.chrome.high_contrast);
        assert_eq!(l.focus_width(), obs_ui_gpui::tokens::stroke::HEAVY);
    })
    .unwrap();
    assert!(look_named("Sepia", 1.0).is_some_and(|l| l.page == obs_ui_gpui::tokens::SEPIA));
}

#[gpui_kit::test]
fn reduce_motion_reaches_gpui(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let mut l = look_named("Light", 1.0).unwrap();
        l.reduce_motion = true;
        theme::set_look(l.clone(), cx);
        assert!(cx.reduce_motion(), "the app asks to reduce motion");
        // Not asked: the operating system's setting again (the test platform's: off).
        l.reduce_motion = false;
        theme::set_look(l, cx);
        assert!(!cx.reduce_motion(), "the system's setting");
        assert!(!theme::look(cx).reduce_motion);
    });
}

#[gpui_kit::test]
fn an_icon_button_shows_its_name_in_a_tooltip(cx: &mut TestAppContext) {
    let (handle, _) = open(cx, |window, cx| cx.new(|cx| Catalogue::new(window, cx)));
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        let more = window.find_by_label("More");
        assert_eq!(more.role(), Some(Role::Button));
        window.pointer_move(more.bounds().center(), cx);
    })
    .unwrap();
    // The tooltip shows after the pointer has rested a moment.
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(2));
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        let tips: Vec<_> = window
            .find_all_by_role(Role::Tooltip)
            .into_iter()
            .filter(|e| e.label() == Some("More"))
            .collect();
        assert_eq!(tips.len(), 1, "{:?}", window.elements());
    })
    .unwrap();
}

#[test]
fn every_icon_has_a_path_under_icons() {
    assert!(Icon::ALL.iter().all(|i| i.path().starts_with("icons/")));
}

/// #432: the catalogue marks the Look it opens in as the chosen one, in every Look (it marked
/// Light for Sepia and High contrast, and Dark for High contrast dark).
#[gpui_kit::test]
fn the_catalogue_marks_the_look_it_opens_in_in_every_look(cx: &mut TestAppContext) {
    for (name, _, _) in obs_ui_gpui::catalogue::LOOKS {
        cx.update(|cx| {
            obs_ui_gpui::install(cx);
            obs_ui_gpui::theme::set_look(look_named(name, 1.0).unwrap(), cx);
        });
        let (handle, view) = open(cx, |window, cx| cx.new(|cx| Catalogue::new(window, cx)));
        cx.update_window(handle, |_, window, cx| {
            window.frame(cx);
            assert_eq!(view.read(cx).look_name.as_ref(), name);
            window.remove_window();
        })
        .unwrap();
    }
}

/// #499: Buttons and their lighter twins ([`c::LightButton`]) side by side, each pair built
/// alike (a link, a framed button, a button with a description), with the clicks and keyboard
/// clicks each takes.
struct Twins {
    light_focus: Vec<gpui_kit::FocusHandle>,
    clicks: std::rc::Rc<std::cell::RefCell<Vec<(&'static str, bool)>>>,
}

impl Render for Twins {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use gpui_kit::{InteractiveElement as _, StatefulInteractiveElement as _};
        let look = theme::look(cx);
        let on = |name: &'static str| {
            let clicks = std::rc::Rc::clone(&self.clicks);
            move |e: &gpui_kit::ClickEvent, _: &mut Window, _: &mut gpui_kit::App| {
                clicks
                    .borrow_mut()
                    .push((name, matches!(e, gpui_kit::ClickEvent::Keyboard(_))));
            }
        };
        let mut row = div().flex().flex_col().gap(px(8.)).p(px(20.));
        // A link.
        row = row
            .child(
                gpui_kit::base::Button::new("button-link")
                    .role(Role::Link)
                    .accessibility_label("Gen 1:1")
                    .px(px(4.))
                    .border(px(2.))
                    .hover(|s| s.underline())
                    .child("Gen 1:1")
                    .on_click(on("button-link")),
            )
            .child(
                c::LightButton::new("light-link")
                    .role(Role::Link)
                    .accessibility_label("Gen 1:1 (light)")
                    .track_focus(&self.light_focus[0])
                    .px(px(4.))
                    .border(px(2.))
                    .hover(|s| s.underline())
                    .child("Gen 1:1")
                    .on_click(on("light-link")),
            );
        // A framed button, and one described.
        row = row
            .child(c::button("button-framed", "Framed", &look).on_click(on("button-framed")))
            .child(
                c::light_button(
                    "light-framed",
                    "Framed (light)",
                    &self.light_focus[1],
                    &look,
                )
                .on_click(on("light-framed")),
            )
            .child(
                gpui_kit::base::Button::new("button-described")
                    .accessibility_label("Described")
                    .aria_description("What it does")
                    .child("Described")
                    .on_click(on("button-described")),
            )
            .child(
                c::LightButton::new("light-described")
                    .accessibility_label("Described (light)")
                    .aria_description("What it does")
                    .track_focus(&self.light_focus[2])
                    .child("Described")
                    .on_click(on("light-described")),
            );
        row
    }
}

/// #499: a [`c::LightButton`] is what gpui-base's Button is to a screen reader, the keyboard
/// and the pointer: the same AccessKit role, name, description and actions, the same box, a
/// Tab stop in its place in the Tab order, and a click from the pointer, Enter or Space.
#[gpui_kit::test]
fn a_light_button_is_a_button_to_screen_readers_the_keyboard_and_the_pointer(
    cx: &mut TestAppContext,
) {
    let clicks = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let (handle, _) = open(cx, |_, cx| {
        let clicks = std::rc::Rc::clone(&clicks);
        cx.new(|cx| Twins {
            light_focus: (0..3).map(|_| cx.focus_handle()).collect(),
            clicks,
        })
    });
    let pairs = [
        ("Gen 1:1", "Gen 1:1 (light)"),
        ("Framed", "Framed (light)"),
        ("Described", "Described (light)"),
    ];
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        for (button, light) in pairs {
            let (b, l) = (window.find_by_label(button), window.find_by_label(light));
            assert_eq!(b.role(), l.role(), "{light}");
            assert_eq!(b.description(), l.description(), "{light}");
            assert_eq!(b.disabled(), l.disabled(), "{light}");
            assert_eq!(b.selected(), l.selected(), "{light}");
            assert_eq!(b.focused(), Some(false), "{button}");
            assert_eq!(l.focused(), Some(false), "{light}");
            assert_eq!(b.bounds().size, l.bounds().size, "{light}");
        }
        assert_eq!(
            window.find_by_label("Gen 1:1 (light)").role(),
            Some(Role::Link)
        );
        assert_eq!(
            window.find_by_label("Described (light)").description(),
            Some("What it does")
        );
        // Tab goes through them in the order they are drawn, Shift+Tab back.
        let order: Vec<&str> = pairs.iter().flat_map(|(b, l)| [*b, *l]).collect();
        let focused = |window: &mut Window, cx: &mut gpui_kit::App| -> Option<String> {
            window.frame(cx);
            (window.elements().into_iter())
                .find(|e| e.focused() == Some(true))
                .and_then(|e| e.label().map(str::to_string))
        };
        window.click_label(order[0], cx);
        assert_eq!(focused(window, cx).as_deref(), Some(order[0]));
        for label in &order[1..] {
            window.press("tab", cx);
            assert_eq!(focused(window, cx).as_deref(), Some(*label));
        }
        for label in order.iter().rev().skip(1) {
            window.press("shift-tab", cx);
            assert_eq!(focused(window, cx).as_deref(), Some(*label));
        }
    })
    .unwrap();
    // Enter and Space click the focused one from the keyboard; the pointer clicks it too.
    let names = [
        ("Gen 1:1", "button-link"),
        ("Gen 1:1 (light)", "light-link"),
        ("Framed", "button-framed"),
        ("Framed (light)", "light-framed"),
        ("Described", "button-described"),
        ("Described (light)", "light-described"),
    ];
    for (label, name) in names {
        clicks.borrow_mut().clear();
        cx.update_window(handle, |_, window, cx| {
            window.click_label(label, cx);
            window.frame(cx);
            assert_eq!(window.find_by_label(label).focused(), Some(true), "{label}");
            window.press("enter", cx);
            window.press("space", cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(
            *clicks.borrow(),
            [(name, false), (name, true), (name, true)],
            "{label}"
        );
    }
    // The AccessKit nodes they write: role, name, description and actions alike.
    cx.update_window(handle, |_, window, cx| {
        use gpui_kit::{
            Element as _, IntoElement as _, RenderOnce as _, StatefulInteractiveElement as _,
        };
        let focus = cx.focus_handle();
        let node = |e: &dyn Fn(&mut gpui_kit::accesskit::Node)| {
            let mut node = gpui_kit::accesskit::Node::new(gpui_kit::accesskit::Role::Unknown);
            e(&mut node);
            node
        };
        let button = gpui_kit::base::Button::new("node-button")
            .role(Role::Link)
            .accessibility_label("Gen 1:1")
            .aria_description("Read it")
            .track_focus(&focus)
            .on_click(|_, _, _| {})
            .render(window, cx)
            .into_element();
        let light = c::LightButton::new("node-light")
            .role(Role::Link)
            .accessibility_label("Gen 1:1")
            .aria_description("Read it")
            .track_focus(&focus)
            .on_click(|_, _, _| {})
            .into_element();
        assert_eq!(button.a11y_role(), light.a11y_role());
        assert_eq!(
            node(&|n| button.write_a11y_info(n)),
            node(&|n| light.write_a11y_info(n))
        );
    })
    .unwrap();
}

/// A gpui-base Button and a [`c::LightButton`], each given a hover style twice.
#[cfg(any(target_os = "linux", target_os = "macos"))]
struct HoveredTwice;

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl HoveredTwice {
    const FIRST: gpui_kit::Hsla = gpui_kit::Hsla {
        h: 0.0,
        s: 1.0,
        l: 0.5,
        a: 1.0,
    };
    const SECOND: gpui_kit::Hsla = gpui_kit::Hsla {
        h: 1.0 / 3.0,
        s: 1.0,
        l: 0.25,
        a: 1.0,
    };
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl Render for HoveredTwice {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use gpui_kit::InteractiveElement as _;
        let white = gpui_kit::white();
        let focus = cx.focus_handle();
        div()
            .flex()
            .flex_col()
            .gap(px(20.))
            .p(px(20.))
            .bg(white)
            .child(
                gpui_kit::base::Button::new("hovered-button")
                    .accessibility_label("Button")
                    .w(px(100.))
                    .h(px(40.))
                    .bg(white)
                    .hover(|s| s.bg(Self::FIRST))
                    .hover(|s| s.bg(Self::SECOND)),
            )
            .child(
                c::LightButton::new("hovered-light")
                    .accessibility_label("LightButton")
                    .track_focus(&focus)
                    .w(px(100.))
                    .h(px(40.))
                    .bg(white)
                    .hover(|s| s.bg(Self::FIRST))
                    .hover(|s| s.bg(Self::SECOND)),
            )
    }
}

/// The #501 review's P2 (#502): a [`c::LightButton`]'s hover style, set twice, is the second,
/// as a Button's is: Div's own `hover` asserts it is set once.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_light_buttons_second_hover_style_replaces_the_first_as_a_buttons_does() {
    use gpui_kit::InputEvent as _;
    let mut cx = support::paint::context();
    let window = cx
        .open_window(size(px(300.), px(200.)), |_, cx| cx.new(|_| HoveredTwice))
        .unwrap();
    let handle: gpui_kit::AnyWindowHandle = window.into();
    for label in ["Button", "LightButton"] {
        let at = cx
            .update_window(handle, |_, window, cx| {
                window.frame(cx);
                let at = window.find_by_label(label).bounds().center();
                window.dispatch_event(
                    gpui_kit::MouseMoveEvent {
                        position: at,
                        pressed_button: None,
                        modifiers: gpui_kit::Modifiers::default(),
                    }
                    .to_platform_input(),
                    cx,
                );
                window.frame(cx);
                at
            })
            .unwrap();
        cx.run_until_parked();
        cx.capture_screenshot(handle).unwrap();
        let frame = support::paint::last_frame();
        let at = gpui_kit::point(f32::from(at.x), f32::from(at.y));
        let fill = (frame.fills.iter())
            .filter(|f| f.bounds.contains(&at))
            .max_by_key(|f| f.order)
            .unwrap_or_else(|| panic!("{label}: no fill"));
        assert_eq!(fill.color, HoveredTwice::SECOND, "{label}");
    }
    cx.update_window(handle, |_, window, _| window.remove_window())
        .unwrap();
}
