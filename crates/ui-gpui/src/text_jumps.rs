//! The engine's moves into a Resource Tab's text, and what a reading pane tells the engine of
//! where it is, as the egui Shell does them (#436):
//!
//! - `Effect::NavigateText` (a Library search hit's paragraph, #60; a Contents line the Key
//!   alone does not reach, #176), `Effect::RevealText` (the Notes Tool following a Text-range
//!   anchor, #64), `Effect::ShowUnit` (Back or Forward to a history entry that showed another
//!   unit at the same Verse or Key, #176) and `Effect::RestoreScroll` (a Tab reopened from
//!   Recently closed, #214) move only the pane of the Tab they name, when it is next drawn
//!   ([`ReadingPane::jump_later`]);
//! - a Tab switched to a parallel Resource (#151) parks where its pane was scrolled, and Back
//!   or Forward to that place scrolls there again ([`ParkedScroll`]);
//! - the unit at the top of each pane (`Workspace::view_shows`, #176) and where each pane drawn
//!   is scrolled (`Workspace::view_scrolled`, #214) are reported. Neither report lays text out:
//!   a pane whose top block is not laid out yet reports where it is scrolled once it is.

use std::ops::Range;

use gpui_kit::{App, Context, Entity};
use obs_engine::{ScrollPosition, TabId};
use obs_model::{Key, ResourceType, UnitId};
use obs_reading::view::TextAnchor;
use obs_scripture::Verse;

use crate::Shell;
use crate::reading::{Flash, ReadingPane, TextJump};
use crate::workspace::ResourcePane;

/// A Tab remembers at most this many parked scroll positions (the egui Shell's).
pub const PARKED_LIMIT: usize = 64;

/// A Resource Tab's location when it switched to a parallel Resource (#151), in that
/// Resource's own numbering or Keys, and where its pane was scrolled there.
#[derive(Debug, Clone, PartialEq)]
pub struct ParkedScroll {
    pub resource: String,
    pub at: ParkedAt,
    pub anchor: TextAnchor,
}

/// Where a parked Tab was: a Verse, or a Lexicon's or Dictionary's Key.
#[derive(Debug, Clone, PartialEq)]
pub enum ParkedAt {
    Verse(Verse),
    Entry(Key),
}

impl ParkedAt {
    fn verse(&self) -> Option<Verse> {
        match self {
            ParkedAt::Verse(v) => Some(*v),
            ParkedAt::Entry(_) => None,
        }
    }
}

/// The index of unit `id` in the pane's document.
fn unit_index(pane: &ReadingPane, id: &UnitId) -> Option<usize> {
    pane.view().doc.units.iter().position(|u| u.id == *id)
}

impl Shell {
    /// Where Tab `tab` is in its history: its Key if it keeps entries, else its Verse.
    fn here(&self, tab: TabId, entries: bool) -> Option<ParkedAt> {
        let t = self.session.workspace.tab(tab)?;
        if entries {
            t.entry_history.current().map(ParkedAt::Entry)
        } else {
            t.history.current().map(ParkedAt::Verse)
        }
    }

    /// `Effect::NavigateText`: the paragraph at `range` of `unit` goes to the top of Tab
    /// `tab`'s pane. Text the pane does not show (a note) falls back on its Key; with neither,
    /// a toast says so.
    pub(crate) fn navigate_text_pane(
        &mut self,
        tab: TabId,
        unit: &UnitId,
        range: Range<u32>,
        key: Option<&Key>,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.pane(tab).cloned() else {
            return;
        };
        let now = cx.background_executor().now();
        let shown = pane.update(cx, |p, cx| {
            cx.notify();
            let (byte, end) = (range.start as usize, range.end as usize);
            if let Some(unit) = unit_index(p, unit)
                && p.jump_later(TextJump::Text { unit, byte })
            {
                // The paragraph flashes where it lands, as egui's.
                p.flash_on(
                    Flash::Text {
                        unit,
                        range: byte..end,
                    },
                    now,
                );
                return true;
            }
            match key {
                Some(Key::Passage(passage)) => p.jump_to_now(passage.start()),
                Some(k) => p.jump_to_entry(k),
                None => false,
            }
        });
        if !shown {
            self.show_toast(format!("“{unit}” is not shown in this Resource"), cx);
        }
    }

    /// `Effect::ShowUnit`: Back or Forward returned Tab `tab` to a history entry whose view
    /// showed `unit` (#176). Where the location alone shows another unit, the pane goes to
    /// `unit`: where the Tab was parked in it at this location if it was, else to its start.
    pub(crate) fn show_unit_pane(&mut self, tab: TabId, unit: &UnitId, cx: &mut Context<Self>) {
        let entries = self
            .session
            .workspace
            .tab(tab)
            .is_some_and(obs_engine::Tab::keeps_entries);
        let here = self.here(tab, entries);
        let Some(pane) = self.pane(tab).cloned() else {
            return;
        };
        let parked = self.parked.get(&tab);
        pane.update(cx, |p, cx| {
            let Some(i) = unit_index(p, unit) else {
                return;
            };
            let showing = p
                .pending_jump()
                .map(|j| j.target().0)
                .or_else(|| p.view().top_unit());
            if showing == Some(i) {
                return;
            }
            let resource = &p.view().doc.manifest.resource_id;
            let spot = parked.and_then(|list| {
                list.iter().find(|s| {
                    s.resource == *resource && here.as_ref() == Some(&s.at) && s.anchor.unit == i
                })
            });
            let jump = match spot {
                Some(s) => TextJump::Restore {
                    at: s.anchor,
                    verse: s.at.verse(),
                },
                None => TextJump::Text { unit: i, byte: 0 },
            };
            if p.jump_later(jump) {
                // The location's flash marks a place in the unit the view has left (egui's).
                p.end_flash();
            }
            cx.notify();
        });
    }

    /// `Effect::RevealText`: byte `byte` of `unit` goes to the top of Tab `tab`'s pane (the
    /// Notes Tool following a Text-range anchor, #64); a toast says when it is gone.
    pub(crate) fn reveal_text_pane(
        &mut self,
        tab: TabId,
        unit: &UnitId,
        byte: usize,
        cx: &mut Context<Self>,
    ) {
        let now = cx.background_executor().now();
        let shown = self.pane(tab).cloned().is_some_and(|pane| {
            pane.update(cx, |p, cx| {
                cx.notify();
                let Some(unit) = unit_index(p, unit) else {
                    return false;
                };
                if !p.jump_later(TextJump::Reveal { unit, byte }) {
                    return false;
                }
                // The Verse holding the anchor flashes, as egui's.
                if let Some(verse) = p.view().doc.verse_containing(unit, byte) {
                    p.flash(verse, now);
                }
                true
            })
        });
        if !shown {
            self.show_toast("That text is no longer in this Resource".to_string(), cx);
        }
    }

    /// `Effect::RestoreScroll`: Tab `tab`, reopened from Recently closed (#214) at its Current
    /// location, goes back to where its pane was scrolled when it closed, once it is drawn at
    /// its width. A jump, a follow or a scroll before then wins.
    pub(crate) fn restore_scroll_pane(
        &mut self,
        tab: TabId,
        at: &ScrollPosition,
        cx: &mut Context<Self>,
    ) {
        let verse = (self.session.workspace.tab(tab))
            .filter(|t| !t.keeps_entries())
            .and_then(|t| t.history.current());
        if let Some(pane) = self.pane(tab).cloned() {
            pane.update(cx, |p, cx| {
                let Some(unit) = unit_index(p, &at.unit) else {
                    return;
                };
                let at = TextAnchor {
                    unit,
                    byte: at.byte,
                    into: at.into,
                };
                p.jump_later(TextJump::Restore { at, verse });
                cx.notify();
            });
        }
    }

    /// Tab `tab` switches to a parallel Resource (#151): park where its pane is scrolled, one
    /// place per unit at a location (a book introduction and the section sharing its first
    /// Verse are parked apart, #176). A pane with a move still waiting, or whose top block is
    /// not laid out, parks nothing: parking never lays text out.
    pub(crate) fn park_scroll(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let Some(pane) = self.pane(tab).cloned() else {
            return;
        };
        let spot = pane.update(cx, |p, _| {
            if p.pending_jump().is_some() {
                return None;
            }
            let view = p.view_mut();
            if !view.top_block_laid() {
                return None;
            }
            let at = if matches!(
                view.doc.manifest.resource_type,
                ResourceType::Lexicon | ResourceType::Dictionary
            ) {
                view.current_entry().map(ParkedAt::Entry)
            } else {
                view.current_location().map(ParkedAt::Verse)
            }?;
            let anchor = view.text_anchor()?;
            Some(ParkedScroll {
                resource: view.doc.manifest.resource_id.clone(),
                at,
                anchor,
            })
        });
        let Some(spot) = spot else {
            return;
        };
        let list = self.parked.entry(tab).or_default();
        list.retain(|s| {
            s.resource != spot.resource || s.at != spot.at || s.anchor.unit != spot.anchor.unit
        });
        list.push(spot);
        if list.len() > PARKED_LIMIT {
            list.remove(0);
        }
    }

    /// A pane just read for Tab `tab` (not one arriving from a parallel switch): Back or
    /// Forward to a place the Tab switched away from (#151) scrolls to where it was there.
    /// Where it was parked counts only in the unit the location alone shows (#176): another
    /// unit parked at the same Verse or Key is for `Effect::ShowUnit`.
    pub(crate) fn restore_parked(&self, tab: TabId, pane: &Entity<ReadingPane>, cx: &mut App) {
        let Some(list) = self.parked.get(&tab) else {
            return;
        };
        let kind = pane.read(cx).view().doc.manifest.resource_type;
        let entries = matches!(kind, ResourceType::Lexicon | ResourceType::Dictionary);
        let here = self.here(tab, entries);
        pane.update(cx, |p, _| {
            let view = p.view();
            let showing = (kind != ResourceType::Bible)
                .then(|| view.top_unit())
                .flatten();
            let resource = &view.doc.manifest.resource_id;
            let spot = list.iter().find(|s| {
                here.as_ref() == Some(&s.at)
                    && s.resource == *resource
                    && showing.is_none_or(|i| s.anchor.unit == i)
            });
            if let Some(s) = spot {
                let jump = TextJump::Restore {
                    at: s.anchor,
                    verse: s.at.verse(),
                };
                p.jump_later(jump);
            }
        });
    }

    /// Tell the Workspace the text unit at the top of each Resource Tab's pane (the egui
    /// Shell's `report_view_unit`, #176), which it snapshots into each history entry it pushes.
    /// A Bible's location alone always shows the unit it is in, so it reports none. A move
    /// still waiting reports the unit it goes to. Nothing is laid out.
    pub(crate) fn report_view_units(&mut self, cx: &App) {
        let shows: Vec<(TabId, Option<UnitId>)> = (self.panes.iter())
            .map(|(tab, pane)| {
                let unit = match pane {
                    ResourcePane::Reading(pane) => {
                        let p = pane.read(cx);
                        let view = p.view();
                        (view.doc.manifest.resource_type != ResourceType::Bible)
                            .then(|| {
                                p.pending_jump()
                                    .map(|j| j.target().0)
                                    .or_else(|| view.top_unit())
                            })
                            .flatten()
                            .and_then(|i| view.doc.units.get(i))
                            .map(|u| u.id.clone())
                    }
                    ResourcePane::Failed { .. } => None,
                };
                (*tab, unit)
            })
            .collect();
        let ws = &mut self.session.workspace;
        for (tab, unit) in shows {
            if ws.tab(tab).is_some_and(|t| t.view_unit != unit) {
                ws.view_shows(tab, unit);
            }
        }
    }
}

/// Where a pane drawn in the last frame is scrolled, for `Workspace::view_scrolled` (the egui
/// Shell's `report_scroll`, #214): `None` when it is not to report, because it has a move
/// still waiting or its top block is not laid out yet (asking would lay it out).
pub(crate) fn scroll_report(pane: &mut ReadingPane) -> Option<Option<ScrollPosition>> {
    if pane.pending_jump().is_some() {
        return None;
    }
    let view = pane.view_mut();
    if !view.top_block_laid() {
        return None;
    }
    let at = view.text_anchor().and_then(|a| {
        Some(ScrollPosition {
            unit: view.doc.units.get(a.unit)?.id.clone(),
            byte: a.byte,
            into: a.into,
        })
    });
    Some(at)
}
