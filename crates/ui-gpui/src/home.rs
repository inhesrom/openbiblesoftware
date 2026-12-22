//! Home (#178): a card each for Today's reading, Continue where you left off, History and
//! Favorites, the Verse of the day, Quick start and the library summary, in two columns when
//! there is room (the egui app's `shell/home_tab.rs`). Each card's header moves it up or down or hides it; the
//! line under the title turns "Open Home at launch" on or off, resets the cards, and shows
//! hidden cards again. Every row opens its place with one click (Ctrl/Cmd-click: in a new
//! split) through the same commands as the Tools it comes from.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::base::{Button, TestTextExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, ElementId, SharedString, WeakEntity, Window, div, px};
use obs_engine::{HomeCard, PlanDate, QUICK_STARTS, Session, TabId, day_heading};
use serde_json::{Value, json};

use crate::Shell;
use crate::components::{self, WithTip as _};
use crate::icons::Icon;
use crate::theme::{DISPLAY_FAMILY, Look};
use crate::tokens::{rgba, size, space, text};

/// The Home button's accessible name, on the menu bar.
pub const HOME_BUTTON: &str = "Home";

/// A History or Favorites row's tooltip.
const PLACE_HINT: &str = "Open (Ctrl/Cmd-click: in a new split)";

/// What clicking a Home control runs.
type Run = (&'static str, Value);

fn run_later(this: &WeakEntity<Shell>, tab: TabId, (id, params): Run, cx: &mut App) {
    let this = this.clone();
    cx.defer(move |cx| {
        if let Some(shell) = this.upgrade() {
            shell.update(cx, |s, cx| {
                s.session_mut().workspace.user_focused(tab);
                s.run_in(cx, id, &params);
            });
        }
    });
}

/// A link that runs `run` (egui's `components::link`: underlined at rest in High contrast).
fn link(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    run: Run,
    tab: TabId,
    this: &WeakEntity<Shell>,
    look: &Look,
) -> Button {
    let this = this.clone();
    components::link_underline(link_button(id, label, rgba(look.chrome.lapis), look), look)
        .on_click(move |_, _, cx| run_later(&this, tab, run.clone(), cx))
}

/// A link to a place: a click opens it, a Ctrl/Cmd-click in a new split (`split`).
fn place_link(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    (command, params): Run,
    tab: TabId,
    this: &WeakEntity<Shell>,
    look: &Look,
) -> Button {
    let this = this.clone();
    link_button(id, label, rgba(look.chrome.lapis), look).on_click(move |e, _, cx| {
        let mut params = params.clone();
        params["split"] = json!(e.modifiers().secondary(cx));
        run_later(&this, tab, (command, params), cx);
    })
}

/// `b` with `hint` as its tooltip.
fn with_hint(b: Button, hint: &'static str) -> Button {
    b.with_tip(hint)
}

/// A Home link's look, its label in `ink`.
fn link_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    ink: gpui_kit::Rgba,
    look: &Look,
) -> Button {
    let ch = look.chrome;
    let label: SharedString = label.into();
    let ring = rgba(ch.lapis);
    Button::new(id)
        .accessibility_label(label.clone())
        .justify_start()
        .min_h(px(look.pt(size::CONTROL_COMPACT)))
        .px(px(look.pt(space::XS)))
        .rounded(px(look.pt(crate::tokens::radius::S)))
        .text_color(ink)
        .border(px(look.focus_width()))
        .border_color(gpui_kit::transparent_black())
        .hover(move |s| s.bg(rgba(ch.hover)))
        .focus_visible(move |s| s.border_color(ring))
        .child(div().child(label.clone()).test_text(label))
}

/// "Behind by 3 days".
pub fn behind_text(days: usize) -> String {
    if days == 1 {
        "Behind by 1 day".to_string()
    } else {
        format!("Behind by {days} days")
    }
}

/// A plan's "Behind by N days", in the warning colour: it opens Reading plans, to catch up or
/// reschedule.
pub(crate) fn behind_link(
    id: impl Into<ElementId>,
    days: usize,
    this: &WeakEntity<Shell>,
    look: &Look,
) -> Button {
    let this = this.clone();
    with_hint(
        link_button(id, behind_text(days), rgba(look.chrome.warn), look),
        "Catch up or Reschedule in Reading plans",
    )
    .on_click(move |_, _, cx| {
        let this = this.clone();
        cx.defer(move |cx| {
            if let Some(shell) = this.upgrade() {
                shell.update(cx, |s, cx| {
                    s.run_in(cx, "tool.reading_plans", &json!({}));
                });
            }
        });
    })
}

fn muted(t: impl Into<SharedString>, look: &Look) -> impl IntoElement {
    let t: SharedString = t.into();
    div()
        .text_color(rgba(look.chrome.muted))
        .child(t.clone())
        .test_text(t)
}

impl Shell {
    /// Home's page in its Tab: two columns of cards when the page is `size::TWO_COLUMNS`
    /// wide or more, else one (as wide as the page was laid out in the last frame), and the
    /// Verse of the day's preview laid out as wide as its card was.
    pub(crate) fn home_content(
        &mut self,
        tab: TabId,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let page = self.tab_page(tab);
        let widths = Widths {
            page: Rc::clone(&page.width),
            verse_of_the_day: Rc::clone(&page.verse_of_the_day_width),
        };
        let votd = self.session.verse_of_the_day();
        let preview = votd.bible.is_some().then(|| {
            self.passage_preview(
                "home-votd-preview",
                votd.passage,
                widths.verse_of_the_day.get(),
                look,
                window,
                cx,
            )
        });
        content(self, &cx.weak_entity(), tab, look, widths, preview)
    }
}

/// Where Home's page and its Verse of the day card were laid out in the last frame: how wide.
struct Widths {
    page: Rc<Cell<f32>>,
    verse_of_the_day: Rc<Cell<f32>>,
}

/// Home's page in its Tab; `preview`, the Verse of the day's text.
fn content(
    shell: &Shell,
    this: &WeakEntity<Shell>,
    tab: TabId,
    look: &Look,
    widths: Widths,
    preview: Option<AnyElement>,
) -> AnyElement {
    let s = shell.session();
    let settings = s.home_settings().clone();
    let visible: Vec<HomeCard> = settings.visible().collect();
    let hidden: Vec<HomeCard> = settings.hidden().collect();
    let today = s.plan_today();
    let ch = look.chrome;
    let open_at_launch = settings.open_at_launch;
    let mut head = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(look.pt(space::L)))
        .child(muted(today.long_label(), look))
        .child(components::toggle(
            "home-open-at-launch",
            open_at_launch,
            "Open Home at launch",
            look,
            {
                let this = this.clone();
                move |on, _, _, cx| {
                    run_later(&this, tab, ("home.open_at_launch", json!({ "on": on })), cx)
                }
            },
        ))
        .child(link(
            "home-reset",
            "Reset cards",
            ("home.reset_cards", json!({})),
            tab,
            this,
            look,
        ));
    if !hidden.is_empty() {
        head = head.child(muted("Hidden:", look));
        for card in &hidden {
            head = head.child(link(
                ElementId::Name(format!("home-show-{}", card.id()).into()),
                format!("Show {}", card.title()),
                (
                    "home.hide_card",
                    json!({ "card": card.id(), "hidden": false }),
                ),
                tab,
                this,
                look,
            ));
        }
    }
    // Each column takes half the page, however long its lines: they wrap. Narrower than
    // `size::TWO_COLUMNS` (egui's `TWO_COLUMNS`), the cards stack in one column; before the
    // page's first layout, two.
    let column_of = || {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.0))
            .gap(px(look.pt(space::L)))
    };
    let page_width = widths.page.get();
    let across = if page_width > 0.0 && page_width < look.pt(size::TWO_COLUMNS) {
        1
    } else {
        2
    };
    let mut columns = [column_of(), column_of()];
    let mut preview = preview;
    for (i, card) in visible.iter().enumerate() {
        let c = std::mem::replace(&mut columns[i % across], div());
        let frame = card_frame(
            shell,
            *card,
            &visible,
            tab,
            this,
            look,
            &widths.verse_of_the_day,
            &mut preview,
        );
        columns[i % across] = c.child(frame);
    }
    let [left, right] = columns;
    components::page(look)
        .id(("home", tab.0))
        .size_full()
        .overflow_y_scroll()
        .child(
            div()
                .font_family(DISPLAY_FAMILY)
                .text_size(px(look.pt(text::DISPLAY)))
                .text_color(rgba(ch.ink))
                .child("Home")
                .test_text("Home"),
        )
        .child(head)
        .when(visible.is_empty(), |d| {
            d.child(muted("Every card is hidden.", look))
        })
        .child(
            div()
                .relative()
                .w_full()
                .flex()
                .flex_row()
                .items_start()
                .gap(px(look.pt(space::L)))
                .child(crate::guide::measure(widths.page))
                .child(left)
                .when(across == 2, |d| d.child(right)),
        )
        .into_any_element()
}

/// One card: its header (title, move up and down, hide) and its body; the Verse of the day's
/// takes `preview` and notes its width in `votd_width`.
#[allow(clippy::too_many_arguments)]
fn card_frame(
    shell: &Shell,
    card: HomeCard,
    visible: &[HomeCard],
    tab: TabId,
    this: &WeakEntity<Shell>,
    look: &Look,
    votd_width: &Rc<Cell<f32>>,
    preview: &mut Option<AnyElement>,
) -> AnyElement {
    let all = shell.session().home_settings();
    let place = visible.iter().position(|c| *c == card).unwrap_or(0);
    let title = card.title();
    // Moves are within the whole order, hidden cards included.
    let next = visible.get(place + 1).and_then(|c| all.position(*c));
    let prev = place
        .checked_sub(1)
        .and_then(|i| visible.get(i))
        .and_then(|c| all.position(*c));
    let button = |icon: Icon, name: String, to: Option<usize>, key: &str| {
        let this = this.clone();
        let run: Option<Run> = match key {
            "hide" => Some(("home.hide_card", json!({ "card": card.id() }))),
            _ => to.map(|to| ("home.move_card", json!({ "card": card.id(), "to": to }))),
        };
        components::icon_button(
            ElementId::Name(format!("home-{key}-{}", card.id()).into()),
            icon,
            name,
            look,
        )
        .disabled(run.is_none())
        .on_click(move |_, _, cx| {
            if let Some(r) = run.clone() {
                run_later(&this, tab, r, cx);
            }
        })
    };
    let header = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(look.pt(space::XS)))
        .child(
            div()
                .flex_1()
                .text_size(px(look.pt(text::SUBTITLE)))
                .child(title)
                .test_text(title),
        )
        .child(button(Icon::MoveUp, format!("Move {title} up"), prev, "up"))
        .child(button(
            Icon::MoveDown,
            format!("Move {title} down"),
            next,
            "down",
        ))
        .child(button(Icon::Close, format!("Hide {title}"), None, "hide"));
    let body = match card {
        HomeCard::TodaysReading => todays_reading(shell.session(), tab, this, look),
        HomeCard::ContinueReading => continue_reading(shell.session(), tab, this, look),
        HomeCard::HistoryAndFavorites => history_favorites(shell.session(), tab, this, look),
        HomeCard::VerseOfTheDay => verse_of_the_day(shell.session(), tab, this, look)
            .relative()
            .child(crate::guide::measure(Rc::clone(votd_width)))
            .children(preview.take()),
        HomeCard::QuickStart => quick_start(shell.session(), tab, this, look),
        HomeCard::LibrarySummary => library_summary(shell.session(), tab, this, look),
    };
    components::card(look)
        .id(ElementId::Name(format!("home-card-{}", card.id()).into()))
        .role(gpui_kit::Role::Group)
        .aria_label(SharedString::from(title))
        .child(header)
        .child(body)
        .into_any_element()
}

fn column(look: &Look) -> gpui_kit::Div {
    div().flex().flex_col().gap(px(look.pt(space::XS)))
}

fn todays_reading(s: &Session, tab: TabId, this: &WeakEntity<Shell>, look: &Look) -> gpui_kit::Div {
    let out = column(look);
    if s.user.is_none() {
        return out.child(muted(
            "Reading plans are kept in the User database, which is not open.",
            look,
        ));
    }
    let plans = s.home_plans();
    if plans.is_empty() {
        // egui's `components::empty_state` (#486): the message, then a Button under it.
        let this = this.clone();
        let start = components::button("home-start-plan", "Start a Reading plan…", look).on_click(
            move |_, _, cx| {
                run_later(&this, tab, ("tool.reading_plans", json!({})), cx);
            },
        );
        return out.child(components::empty_state("No Reading plan yet.", start, look));
    }
    let mut out = out;
    for plan in &plans {
        let mut row = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(look.pt(space::S)))
            .child(div().child(plan.name.clone()).test_text(plan.name.clone()));
        if plan.behind > 0 {
            row = row.child(behind_link(
                ElementId::Name(format!("home-behind-{}", plan.id).into()),
                plan.behind,
                this,
                look,
            ));
        }
        for r in &plan.readings {
            let label = if r.read {
                format!("{} · read", r.label)
            } else {
                r.label.clone()
            };
            row = row.child(with_hint(
                place_link(
                    ElementId::Name(format!("home-reading-{}-{}", plan.id, r.position).into()),
                    label,
                    (
                        "reading_plan.open",
                        json!({ "plan": plan.id, "position": r.position }),
                    ),
                    tab,
                    this,
                    look,
                ),
                "Open in the plan's Bible (Ctrl/Cmd-click: in a new split)",
            ));
        }
        if plan.readings.is_empty() {
            let next = plan.next.map(PlanDate::short_label).unwrap_or_default();
            row = row.child(muted(format!("Next reading: {next}"), look));
        }
        out = out.child(row);
    }
    out
}

fn continue_reading(
    s: &Session,
    tab: TabId,
    this: &WeakEntity<Shell>,
    look: &Look,
) -> gpui_kit::Div {
    let out = column(look);
    let Some(v) = s.home_continue() else {
        return out.child(muted(
            "Where you read last shows here once you have opened a Bible or a Guide.",
            look,
        ));
    };
    out.child(with_hint(
        place_link(
            "home-continue",
            v.label.clone(),
            ("history.open", json!({ "id": v.id })),
            tab,
            this,
            look,
        ),
        "Open it again (Ctrl/Cmd-click: in a new split)",
    ))
    .child(muted(
        format!("{}, {}", day_heading(&v.day, v.days_ago), v.time),
        look,
    ))
}

fn history_favorites(
    s: &Session,
    tab: TabId,
    this: &WeakEntity<Shell>,
    look: &Look,
) -> gpui_kit::Div {
    let mut out = column(look).child(components::section_header("History", look));
    let history = s.home_history();
    if history.is_empty() {
        let shown = s.home_continue().is_some();
        out = out.child(muted(
            if shown {
                "Nothing else yet."
            } else {
                "Nothing yet."
            },
            look,
        ));
    }
    for v in history {
        out = out.child(with_hint(
            place_link(
                ElementId::Name(format!("home-history-{}", v.id).into()),
                v.label.clone(),
                ("history.open", json!({ "id": v.id })),
                tab,
                this,
                look,
            ),
            PLACE_HINT,
        ));
    }
    out = out
        .child(link(
            "home-all-history",
            "All History…",
            ("tool.history", json!({})),
            tab,
            this,
            look,
        ))
        .child(components::section_header("Favorites", look));
    let favorites = s.home_favorites();
    if favorites.is_empty() {
        let star = crate::menus::with_key(
            s,
            "Star a place with the star in a Tab's header",
            "favorite.add",
        );
        out = out.child(muted(format!("{star} to keep it here."), look));
    }
    for f in favorites {
        out = out.child(with_hint(
            place_link(
                ElementId::Name(format!("home-favorite-{}", f.id).into()),
                f.label.clone(),
                ("favorite.open", json!({ "id": f.id })),
                tab,
                this,
                look,
            ),
            PLACE_HINT,
        ));
    }
    if !favorites.is_empty() {
        out = out.child(link(
            "home-all-favorites",
            "All Favorites…",
            ("tool.favorites", json!({})),
            tab,
            this,
            look,
        ));
    }
    out
}

fn verse_of_the_day(
    s: &Session,
    tab: TabId,
    this: &WeakEntity<Shell>,
    look: &Look,
) -> gpui_kit::Div {
    let votd = s.verse_of_the_day();
    // Underlined at rest in High contrast, as a link is (egui's, #224).
    let out = column(look).child(with_hint(
        components::link_underline(
            place_link(
                "home-votd",
                votd.label.clone(),
                ("home.read_verse_of_the_day", json!({})),
                tab,
                this,
                look,
            ),
            look,
        ),
        "Read it in the first Bible of your Preferred order (Ctrl/Cmd-click: in a new split)",
    ));
    if votd.bible.is_some() {
        // Its text follows (`passage_preview`, the egui `preview`).
        out
    } else {
        out.child(muted("Add a Bible to your library to read it here.", look))
            .child(link(
                "home-get-bibles",
                "Get Bibles…",
                ("library.get_resources", json!({ "type": "bibles" })),
                tab,
                this,
                look,
            ))
    }
}

fn quick_start(s: &Session, tab: TabId, this: &WeakEntity<Shell>, look: &Look) -> gpui_kit::Div {
    let mut out = column(look);
    for q in &QUICK_STARTS {
        let this = this.clone();
        let run = (q.command, s.quick_start_params(q));
        out = out.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(look.pt(space::M)))
                .child(
                    components::button(
                        ElementId::Name(format!("home-quick-{}", q.command).into()),
                        q.label,
                        look,
                    )
                    .min_w(px(look.pt(size::FIELD_NARROW)))
                    .on_click(move |_, _, cx| run_later(&this, tab, run.clone(), cx)),
                )
                // The help wraps beside its button.
                .child(div().flex_1().min_w(px(0.0)).child(muted(q.help, look))),
        );
    }
    out
}

fn library_summary(
    s: &Session,
    tab: TabId,
    this: &WeakEntity<Shell>,
    look: &Look,
) -> gpui_kit::Div {
    let mut out = column(look);
    for c in s.library_summary() {
        let name = obs_engine::library_search::type_plural(c.resource_type);
        let mut row = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(look.pt(space::L)))
            .child(
                div()
                    .w(px(look.pt(size::FIELD)))
                    .child(name)
                    .test_text(name),
            )
            .child(
                div()
                    .child(c.count.to_string())
                    .test_text(c.count.to_string()),
            );
        if c.count == 0 {
            row = row.child(match c.get {
                Some(f) => link(
                    ElementId::Name(format!("home-get-{name}").into()),
                    format!("Get {}…", f.label()),
                    (
                        "library.get_resources",
                        json!({ "type": f.id().unwrap_or_default() }),
                    ),
                    tab,
                    this,
                    look,
                ),
                None => link(
                    ElementId::Name(format!("home-starter-{name}").into()),
                    "Starter library",
                    ("library.starter", json!({})),
                    tab,
                    this,
                    look,
                ),
            });
        }
        out = out.child(row);
    }
    let starter = s.starter_summary();
    if starter.in_library == 0 {
        out = out
            .child(muted("The Starter library is not in your library.", look))
            .child(link(
                "home-add-starter",
                "Add the Starter library…",
                ("library.starter", json!({})),
                tab,
                this,
                look,
            ));
    } else {
        let of = match starter.offered {
            Some(n) if n != starter.in_library => format!(" of {n}"),
            _ => String::new(),
        };
        out = out
            .child(muted(
                format!("Starter library: {}{of} Resources", starter.in_library),
                look,
            ))
            .child(link(
                "home-starter",
                "Starter library",
                ("library.starter", json!({})),
                tab,
                this,
                look,
            ));
    }
    out.child(link(
        "home-open-library",
        "Open the Library",
        ("library.open", json!({})),
        tab,
        this,
        look,
    ))
}
