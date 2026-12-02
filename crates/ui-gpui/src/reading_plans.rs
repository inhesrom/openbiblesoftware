//! Tools → Reading plans (#147): the egui app's `shell/reading_plans_tab.rs`. The Tool lists
//! each Reading plan with today's Readings to tick off (each Passage opens in the plan's
//! Bible), the Readings missed, and a "Behind by N days" bar with Catch up and Reschedule.
//! Its New plan form makes a plan from a template with a start day, a Bible and the days of
//! the week. The menu bar's Today's reading (#387, `menu_bar.rs`) opens the first plan's
//! reading in one click. The plans are the Session's, kept in memory
//! (`Session::reading_plans`): a frame reads no file or database.

use gpui_kit::base::input::InputState;
use gpui_kit::base::{Button, TestSupportExt as _, TestTextExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnchoredPositionMode, AnyElement, AnyWindowHandle, App, ClickEvent, Context, Div, ElementId,
    Entity, FocusHandle, FontWeight, KeyDownEvent, Render, Role, ScrollHandle, SharedString,
    Stateful, WeakEntity, Window, anchored, deferred, div, point, px,
};
use obs_engine::{PlanDate, ReadingPlan, TabId, WEEKDAY_NAMES, Weekdays, reading_plans};
use obs_model::ResourceType;
use obs_scripture::{RefStyle, Standard, format_passage};
use serde_json::{Value, json};

use crate::Shell;
use crate::components::{self, WithTip as _};
use crate::favorites::field_in;
use crate::home::behind_text;
use crate::icons::Icon;
use crate::menu_state::MenuState;
use crate::theme::{self, Look};
use crate::tokens::{inset, radius, rgba, size, space, text};
use crate::workspace::command_held;

/// The form's and the cards' labels, as the egui Tool's.
pub const NEW_PLAN: &str = "New plan…";
pub const NEW_PLAN_TITLE: &str = "New Reading plan";
pub const START_PLAN: &str = "Start plan";
pub const CUSTOM_LABEL: &str = "Custom: chosen books over N days";
pub const START_LABEL: &str = "Start";
pub const BOOKS_LABEL: &str = "Books";
pub const DAYS_LABEL: &str = "Over how many days";
pub const BIBLE_LABEL: &str = "Bible";
pub const FIRST_BIBLE: &str = "First Bible";
pub const FIRST_BIBLE_SHOWN: &str = "First Bible (in your Preferred order)";
pub const CATCH_UP: &str = "Catch up";
pub const RESCHEDULE: &str = "Reschedule";
pub const DELETE: &str = "Delete…";
pub const DELETE_ASK: &str = "Delete this plan and its progress?";
pub const PASSAGE_HINT: &str = "Open in the plan's Bible (Ctrl/Cmd-click: in a new split)";

/// Missed Readings listed under the plan (the rest are counted).
const MISSED_SHOWN: usize = 7;

/// One Reading as the Tool lists it.
struct Row {
    position: u32,
    read: bool,
    day: PlanDate,
    /// What the tick's name says ("Gen 1-3").
    label: String,
    /// Each Passage, as it is written.
    passages: Vec<String>,
}

fn rows<'a>(readings: impl IntoIterator<Item = &'a obs_engine::Reading>) -> Vec<Row> {
    readings
        .into_iter()
        .map(|r| Row {
            position: r.position,
            read: r.read,
            day: r.day,
            label: r.label.clone(),
            passages: r
                .passages
                .iter()
                .map(|p| format_passage(*p, &Standard, RefStyle::Short))
                .collect(),
        })
        .collect()
}

/// What the Tool shows of one plan.
struct PlanView {
    id: i64,
    name: String,
    summary: String,
    behind: usize,
    today: Vec<Row>,
    /// The first [`MISSED_SHOWN`] Readings missed, and how many there are.
    missed: Vec<Row>,
    missed_count: usize,
    next: Option<(PlanDate, Vec<Row>)>,
    finished: bool,
}

fn plan_view(shell: &Shell, plan: &ReadingPlan, today: PlanDate) -> PlanView {
    let s = shell.session();
    let bible = (s.library.abbreviation_of(&plan.bible_id))
        .map_or_else(|| "First Bible".to_string(), str::to_string);
    let summary = format!(
        "{bible} · {} · {} of {} read · ends {}",
        plan.weekdays.label(),
        plan.read_count(),
        plan.readings.len(),
        plan.end().label_with_year()
    );
    let next = (plan.readings.iter())
        .filter(|r| r.day > today)
        .map(|r| r.day)
        .min()
        .map(|d| (d, rows(plan.due_on(d))));
    let missed = plan.overdue(today);
    PlanView {
        id: plan.id,
        name: plan.name.clone(),
        summary,
        behind: plan.behind_days(today),
        today: rows(plan.due_on(today)),
        missed_count: missed.len(),
        missed: rows(missed.into_iter().take(MISSED_SHOWN)),
        next,
        finished: plan.is_finished(),
    }
}

/// "mon,tue,…" for `reading_plan.create`.
fn weekday_param(w: Weekdays) -> String {
    (0..7)
        .filter(|&i| w.has(i))
        .map(|i| WEEKDAY_NAMES[i][..3].to_ascii_lowercase())
        .collect::<Vec<_>>()
        .join(",")
}

/// The New plan form's text fields, made in the window that draws them (#388).
#[derive(Default)]
struct Fields {
    start: Option<(AnyWindowHandle, Entity<InputState>)>,
    books: Option<(AnyWindowHandle, Entity<InputState>)>,
    days: Option<(AnyWindowHandle, Entity<InputState>)>,
}

/// The Reading plans Tab's page and its New plan form.
pub struct PlansView {
    shell: WeakEntity<Shell>,
    tab: TabId,
    /// The form is open (it always shows when there are no plans).
    form_open: bool,
    /// A template id, or [`reading_plans::CUSTOM`].
    template: String,
    /// A Bible's resource id; none: the ★ Bible.
    bible: Option<String>,
    weekdays: Weekdays,
    fields: Fields,
    /// The plan whose Delete is being confirmed.
    confirm_remove: Option<i64>,
    /// The Bible drop-down.
    bible_menu: MenuState<()>,
    bible_button: FocusHandle,
    scroll: ScrollHandle,
}

impl PlansView {
    pub fn new(shell: WeakEntity<Shell>, tab: TabId, cx: &mut Context<Self>) -> Self {
        Self {
            shell,
            tab,
            form_open: false,
            template: "bible-canonical".into(),
            bible: None,
            weekdays: Weekdays::ALL,
            fields: Fields::default(),
            confirm_remove: None,
            bible_menu: MenuState::default(),
            bible_button: cx.focus_handle(),
            scroll: ScrollHandle::new(),
        }
    }

    /// Run command `id` in the Shell after this event; a plan made resets the form.
    fn run(&self, cx: &mut Context<Self>, id: &'static str, params: Value) {
        let shell = self.shell.clone();
        let this = cx.weak_entity();
        cx.defer(move |cx| {
            let Some(shell) = shell.upgrade() else {
                return;
            };
            let done = shell
                .update(cx, |s, cx| s.run_in(cx, id, &params))
                .is_some();
            if done && id == "reading_plan.create" {
                let _ = this.update(cx, |v, cx| {
                    v.form_open = false;
                    v.template = "bible-canonical".into();
                    v.bible = None;
                    v.weekdays = Weekdays::ALL;
                    v.fields = Fields::default();
                    cx.notify();
                });
            }
        });
    }

    fn field(&mut self, which: u8, window: &mut Window, cx: &mut App) -> Entity<InputState> {
        let (slot, placeholder, initial) = match which {
            0 => (&mut self.fields.start, "Today (or YYYY-MM-DD)", ""),
            1 => (&mut self.fields.books, "e.g. Rom-Gal; Jas", ""),
            _ => (&mut self.fields.days, "", "30"),
        };
        let fresh = slot.is_none();
        let (state, _) = field_in(slot, placeholder, window, cx);
        if fresh && !initial.is_empty() {
            state.update(cx, |s, cx| s.set_value(initial, window, cx));
        }
        state
    }

    /// The New plan form; with no plan yet there is no Cancel.
    fn plan_form(
        &mut self,
        first: bool,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        let bibles: Vec<(String, String)> = (self.shell.upgrade())
            .map(|s| {
                (s.read(cx).session().library.of_type(ResourceType::Bible))
                    .map(|e| {
                        (
                            e.manifest.resource_id.clone(),
                            format!("{} — {}", e.manifest.abbreviation, e.manifest.title),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut card = components::card(look)
            .id("reading-plan-form")
            .role(Role::Group)
            .aria_label(NEW_PLAN_TITLE)
            .child(
                div()
                    .text_size(px(look.pt(text::SUBTITLE)))
                    .child(NEW_PLAN_TITLE)
                    .test_text(NEW_PLAN_TITLE),
            )
            .child(components::section_header("Plan", look).test_support());
        let templates = reading_plans::templates();
        let choices = (templates.iter())
            .map(|t| (t.id.clone(), t.name.clone(), Some(t.about.clone())))
            .chain([(
                reading_plans::CUSTOM.to_string(),
                CUSTOM_LABEL.to_string(),
                None,
            )]);
        for (i, (id, name, about)) in choices.enumerate() {
            let chosen = self.template == id;
            let this = cx.weak_entity();
            let mut r = components::radio(
                ("plan-template", i),
                chosen,
                name,
                look,
                move |_, _, _, cx| {
                    let id = id.clone();
                    let _ = this.update(cx, |v, cx| {
                        v.template = id;
                        cx.notify();
                    });
                },
            );
            if let Some(about) = about {
                r = r.tooltip(move |_, cx| components::tip_view(about.clone(), cx));
            }
            card = card.child(r);
        }
        if let Some(t) = reading_plans::template(&self.template) {
            card = card.child(muted(t.about.clone(), look));
        }
        let custom = self.template == reading_plans::CUSTOM;
        if custom {
            let books = self.field(1, window, cx);
            let days = self.field(2, window, cx);
            card = card.child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(look.pt(space::S)))
                    .child(BOOKS_LABEL)
                    .child(components::text_field(
                        "plan-books",
                        &books,
                        BOOKS_LABEL,
                        look,
                        window,
                        cx,
                    ))
                    .child("over")
                    .child(div().w(px(look.pt(size::FIELD_NUMBER))).child(
                        components::text_field_filling(
                            "plan-days",
                            &days,
                            DAYS_LABEL,
                            look,
                            window,
                            cx,
                        ),
                    ))
                    .child("days"),
            );
        }
        let start = self.field(0, window, cx);
        card = card
            .child(components::section_header(START_LABEL, look).test_support())
            .child(components::text_field(
                "plan-start",
                &start,
                START_LABEL,
                look,
                window,
                cx,
            ))
            .child(components::section_header(BIBLE_LABEL, look).test_support())
            .child(self.bible_chooser(&bibles, look, cx))
            .child(components::section_header("Read on", look).test_support());
        let mut days = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(look.pt(space::XS)));
        for (i, name) in WEEKDAY_NAMES.iter().enumerate() {
            let on = self.weekdays.has(i);
            days = days.child(
                components::button(("plan-weekday", i), &name[..3], look)
                    .selected(on)
                    .when(on, |b| b.bg(rgba(ch.selection)))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.weekdays = v.weekdays.with(i, !on);
                        cx.notify();
                    })),
            );
        }
        card = card.child(days);
        let books_typed = (self.fields.books.as_ref())
            .is_some_and(|(_, f)| !f.read(cx).value().trim().is_empty());
        let ok = !self.weekdays.is_empty() && (!custom || books_typed);
        let mut buttons = div().flex().flex_row().gap(px(look.pt(space::S))).child(
            components::button("plan-start-plan", START_PLAN, look)
                .disabled(!ok)
                .when(!ok, |b| b.opacity(0.4))
                .on_click(cx.listener(|v, _, _, cx| {
                    let p = v.create_params(cx);
                    v.run(cx, "reading_plan.create", p);
                })),
        );
        if !first {
            buttons = buttons.child(components::button("plan-cancel", "Cancel", look).on_click(
                cx.listener(|v, _, _, cx| {
                    v.form_open = false;
                    cx.notify();
                }),
            ));
        }
        card.child(buttons).into_any_element()
    }

    /// `reading_plan.create`'s params from the form.
    fn create_params(&self, cx: &App) -> Value {
        let value = |slot: &Option<(AnyWindowHandle, Entity<InputState>)>| {
            slot.as_ref()
                .map(|(_, f)| f.read(cx).value().trim().to_string())
                .unwrap_or_default()
        };
        let mut p = json!({
            "template": self.template,
            "start": value(&self.fields.start),
            "weekdays": weekday_param(self.weekdays),
        });
        if let Some(b) = &self.bible {
            p["bible"] = json!(b);
        }
        if self.template == reading_plans::CUSTOM {
            p["books"] = json!(value(&self.fields.books));
            let days = match &self.fields.days {
                Some(_) => value(&self.fields.days),
                None => "30".into(),
            };
            p["days"] = json!(days.parse::<i64>().unwrap_or(0));
        }
        p
    }

    /// The Bible drop-down: ★ First Bible (in your Preferred order), then each Bible.
    fn bible_chooser(
        &mut self,
        bibles: &[(String, String)],
        look: &Look,
        cx: &mut Context<Self>,
    ) -> Div {
        let ch = look.chrome;
        let shown = (self.bible.as_ref())
            .and_then(|b| bibles.iter().find(|(id, _)| id == b))
            .map(|(_, l)| l.clone());
        let open = self.bible_menu.is_open(&());
        let ring_width = look.focus_width();
        let label = shown
            .clone()
            .unwrap_or_else(|| FIRST_BIBLE_SHOWN.to_string());
        let button = Button::new("plan-bible")
            .accessibility_label(format!("{BIBLE_LABEL}: {label}"))
            .track_focus(&self.bible_button)
            .aria_expanded(open)
            .flex()
            .items_center()
            .gap(px(look.pt(space::XS)))
            .h(px(look.pt(size::CONTROL)))
            .w(px(look.pt(size::FIELD_WIDE)))
            .px(px(look.pt(space::M)))
            .rounded(px(look.pt(radius::M)))
            .border(px(crate::tokens::stroke::HAIR))
            .border_color(rgba(ch.rule))
            .bg(rgba(ch.field))
            .hover(move |s| s.bg(rgba(ch.hover)))
            .focus_visible(move |s| s.border(px(ring_width)).border_color(rgba(ch.lapis)))
            .when(shown.is_none(), |b| {
                b.child(Icon::StarFilled.element(look.pt(size::ICON), rgba(ch.gilt)))
            })
            .child(div().flex_1().child(label.clone()).test_text(label))
            .child(Icon::ChevronDown.element(look.pt(size::ICON_SMALL), rgba(ch.muted)))
            .on_click(cx.listener(|v, _, window, cx| {
                let opener = v.bible_button.clone();
                v.bible_menu.toggle((), opener, window, cx);
                cx.notify();
            }));
        let menu = open.then(|| {
            let choices: Vec<(Option<String>, String)> =
                std::iter::once((None, FIRST_BIBLE.to_string()))
                    .chain(bibles.iter().map(|(id, l)| (Some(id.clone()), l.clone())))
                    .collect();
            self.bible_menu.set_len(choices.len());
            let mut m = components::menu(BIBLE_LABEL, look);
            for (i, (id, label)) in choices.into_iter().enumerate() {
                let chosen = self.bible == id;
                let focus = self.bible_menu.item(i, cx);
                m = m.child(
                    components::menu_item(("plan-bible-choice", i), label, None, look)
                        .track_focus(&focus)
                        .aria_selected(chosen)
                        .when(chosen, |b| b.bg(rgba(ch.selection)))
                        .on_click(cx.listener(move |v, _, window, cx| {
                            v.bible = id.clone();
                            v.bible_menu.close(window, cx);
                            cx.notify();
                        })),
                );
            }
            let m = m
                .occlude()
                .on_key_down(cx.listener(|v, ev: &KeyDownEvent, window, cx| {
                    if v.bible_menu.key_down(ev, window, cx) {
                        cx.stop_propagation();
                        cx.notify();
                    }
                }))
                .on_mouse_down_out(cx.listener(|v, _, window, cx| {
                    if v.bible_menu.clicked_away(window, cx) {
                        cx.notify();
                    }
                }));
            deferred(
                anchored()
                    .position_mode(AnchoredPositionMode::Local)
                    .position(point(
                        px(0.0),
                        px(look.pt(size::CONTROL) + look.pt(space::XXS)),
                    ))
                    .snap_to_window()
                    .child(m),
            )
            .with_priority(1)
        });
        div()
            .relative()
            .flex_none()
            .capture_any_mouse_down(cx.listener(|v, _, _, _| v.bible_menu.pressed_opener(())))
            .child(button)
            .children(menu)
    }

    fn plan_card(&self, v: &PlanView, look: &Look, cx: &mut Context<Self>) -> Stateful<Div> {
        let ch = look.chrome;
        let id = v.id;
        let mut head = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(look.pt(space::S)))
            .child(
                div()
                    .flex_1()
                    .text_size(px(look.pt(text::SUBTITLE)))
                    .child(v.name.clone())
                    .test_text(v.name.clone()),
            );
        if self.confirm_remove == Some(id) {
            head =
                head.child(div().child(DELETE_ASK).test_text(DELETE_ASK))
                    .child(
                        components::button(("plan-delete", id as u64), "Delete", look).on_click(
                            cx.listener(move |v, _, _, cx| {
                                v.confirm_remove = None;
                                v.run(cx, "reading_plan.remove", json!({ "plan": id }));
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        components::button(("plan-delete-cancel", id as u64), "Cancel", look)
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.confirm_remove = None;
                                cx.notify();
                            })),
                    );
        } else {
            head = head.child(
                flat_button(("plan-delete-ask", id as u64), DELETE, ch.muted, look).on_click(
                    cx.listener(move |v, _, _, cx| {
                        v.confirm_remove = Some(id);
                        cx.notify();
                    }),
                ),
            );
        }
        let mut card = components::card(look)
            .id(("plan", id as u64))
            .role(Role::Group)
            .aria_label(SharedString::from(v.name.clone()))
            .child(head)
            .child(muted(v.summary.clone(), look));
        if v.behind > 0 {
            let behind = behind_text(v.behind);
            card = card.child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(look.pt(space::S)))
                    .p(px(look.pt(inset::CARD.0)))
                    .rounded(px(look.pt(radius::S)))
                    .bg(rgba(ch.hover))
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgba(ch.warn))
                            .child(behind.clone())
                            .test_text(behind),
                    )
                    .child(
                        components::button(("plan-catch-up", id as u64), CATCH_UP, look)
                            .with_tip(
                                "Read the first missed Reading today and move the rest on; the \
                                 plan ends later",
                            )
                            .on_click(cx.listener(move |v, _, _, cx| {
                                v.run(cx, "reading_plan.catch_up", json!({ "plan": id }));
                            })),
                    )
                    .child(
                        components::button(("plan-reschedule", id as u64), RESCHEDULE, look)
                            .with_tip(
                                "Keep the end day and spread the Readings left over the days \
                                 left",
                            )
                            .on_click(cx.listener(move |v, _, _, cx| {
                                v.run(cx, "reading_plan.reschedule", json!({ "plan": id }));
                            })),
                    ),
            );
        }
        if v.finished {
            let done = "Finished: every Reading is read.";
            card = card.child(
                div()
                    .text_color(rgba(ch.verdigris))
                    .child(done)
                    .test_text(done),
            );
        }
        card = card.child(components::section_header("Today", look).test_support());
        if v.today.is_empty() {
            card = card.child(muted("Nothing to read today.", look));
        }
        for r in &v.today {
            card = card.child(self.reading_row(id, r, false, look));
        }
        if !v.missed.is_empty() {
            card = card.child(components::section_header("Missed", look).test_support());
            for r in &v.missed {
                card = card.child(self.reading_row(id, r, true, look));
            }
            if v.missed_count > MISSED_SHOWN {
                card = card.child(muted(
                    format!("and {} more", v.missed_count - MISSED_SHOWN),
                    look,
                ));
            }
        }
        if let Some((day, next)) = &v.next {
            card = card.child(
                components::section_header(format!("Next · {}", day.short_label()), look)
                    .test_support(),
            );
            for r in next {
                card = card.child(self.reading_row(id, r, false, look));
            }
        }
        card
    }

    /// A Reading's tick and its Passages, each one click from opening.
    fn reading_row(&self, plan: i64, r: &Row, dated: bool, look: &Look) -> Div {
        let ch = look.chrome;
        let position = r.position;
        let read = r.read;
        let shell = self.shell.clone();
        let tick_name = if read {
            format!("Mark {} unread", r.label)
        } else {
            format!("Mark {} read", r.label)
        };
        let tick = components::toggle(
            ElementId::Name(format!("plan-tick-{plan}-{position}").into()),
            read,
            "",
            look,
            move |on, _, _, cx| {
                let shell = shell.clone();
                cx.defer(move |cx| {
                    if let Some(shell) = shell.upgrade() {
                        shell.update(cx, |s, cx| {
                            s.run_in(
                                cx,
                                "reading_plan.mark",
                                &json!({ "plan": plan, "position": position, "read": on }),
                            );
                        });
                    }
                });
            },
        )
        .accessibility_label(tick_name)
        .tooltip(move |_, cx| {
            components::tip_view(if read { "Mark unread" } else { "Mark read" }, cx)
        });
        let mut row = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(look.pt(space::S)))
            .child(tick);
        if dated {
            let day = r.day.short_label();
            row = row.child(
                div()
                    .text_size(px(look.pt(text::SMALL)))
                    .text_color(rgba(ch.muted))
                    .child(day.clone())
                    .test_text(day),
            );
        }
        for (i, p) in r.passages.iter().enumerate() {
            let color = if read { ch.muted } else { ch.lapis };
            let shell = self.shell.clone();
            row = row.child(
                flat_button(
                    ElementId::Name(format!("plan-passage-{plan}-{position}-{i}").into()),
                    p,
                    color,
                    look,
                )
                .with_tip(PASSAGE_HINT)
                .on_click(move |e: &ClickEvent, _, cx| {
                    let split = command_held(&e.modifiers());
                    let params = json!({
                        "plan": plan, "position": position, "passage": i, "split": split
                    });
                    let shell = shell.clone();
                    cx.defer(move |cx| {
                        if let Some(shell) = shell.upgrade() {
                            shell.update(cx, |s, cx| {
                                s.run_in(cx, "reading_plan.open", &params);
                            });
                        }
                    });
                }),
            );
        }
        row
    }
}

impl Render for PlansView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = theme::look(cx);
        let Some(shell) = self.shell.upgrade() else {
            return div().into_any_element();
        };
        let page = components::page(&look)
            .id(("reading-plans", self.tab.0))
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll);
        let (user, today, views) = {
            let s = shell.read(cx);
            let today = s.session().plan_today();
            let views: Vec<PlanView> = (s.session().reading_plans().iter())
                .map(|p| plan_view(s, p, today))
                .collect();
            (s.session().user.is_some(), today, views)
        };
        if !user {
            return page
                .child(muted(
                    "Reading plans are kept in the User database, which is not open.",
                    &look,
                ))
                .into_any_element();
        }
        let form_open = self.form_open || views.is_empty();
        let today_text = format!("Today is {}", today.long_label());
        let mut top = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(look.pt(space::M)))
            .child(muted(today_text, &look));
        if !views.is_empty() && !form_open {
            top = top.child(
                components::button("plan-new", NEW_PLAN, &look).on_click(cx.listener(
                    |v, _, _, cx| {
                        v.form_open = true;
                        cx.notify();
                    },
                )),
            );
        }
        let mut page = page.child(top);
        if form_open {
            page = page.child(self.plan_form(views.is_empty(), &look, window, cx));
        }
        for v in &views {
            page = page.child(self.plan_card(v, &look, cx));
        }
        page.into_any_element()
    }
}

/// A flat button: `label` in `color`, a hover wash and the focus ring.
fn flat_button(
    id: impl Into<ElementId>,
    label: &str,
    color: obs_engine::Rgb,
    look: &Look,
) -> Button {
    let ch = look.chrome;
    let label: SharedString = label.to_string().into();
    let ring = rgba(ch.lapis);
    Button::new(id)
        .accessibility_label(label.clone())
        .min_h(px(look.pt(size::CONTROL_COMPACT)))
        .px(px(look.pt(space::XS)))
        .rounded(px(look.pt(radius::S)))
        .text_color(rgba(color))
        .border(px(look.focus_width()))
        .border_color(gpui_kit::transparent_black())
        .hover(move |s| s.bg(rgba(ch.hover)))
        .focus_visible(move |s| s.border_color(ring))
        .child(div().child(label.clone()).test_text(label))
}

fn muted(t: impl Into<SharedString>, look: &Look) -> impl IntoElement {
    let t: SharedString = t.into();
    div()
        .text_color(rgba(look.chrome.muted))
        .child(t.clone())
        .test_text(t)
}
