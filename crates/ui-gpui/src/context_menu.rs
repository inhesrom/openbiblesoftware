//! The right-click menu of a reading pane (#142, on GPUI #381): two columns, as in the egui
//! app. The left column lists what the click can act on (the selected text, the Verse, and
//! for a Tagged word its Lemma, Strong's number and Morphology); the right column the actions
//! for the one chosen (hovering a target chooses it).
//!
//! | Target | Actions |
//! |---|---|
//! | Selection | the active palette's Highlight styles, Highlight styles, Note…, Copy, Search this, Look up in Dictionary, Word Study… |
//! | Verse | Passage Guide, Exegetical Guide, Cross-references, Text Comparison, Copy with reference, Add Note on verse |
//! | Lemma, Strong's number | Word Study, Open in preferred Lexicon, Pin in Word Info, Search Bible for it |
//! | Morphology | Copy, Pin in Word Info |
//!
//! A Search Tab's Bible hit has the same menu with only its Verse (#394, the egui
//! `search_menu`): Copy with reference copies the hit as shown, with its reference in the
//! Bible's own numbering.
//!
//! Actions run engine commands (`word_study.open`, `search.run`, …); with Ctrl/Cmd held they
//! open a new Tab. Shift+F10 opens it from the keyboard. The Highlight styles (#382) highlight
//! the selection; Note… and Add Note on verse open the popup Note editor (#395).

use std::sync::Arc;

use gpui_kit::base::{FocusTrapElement, TestSupportExt};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, ClipboardItem, Context, Entity, FocusHandle, KeyDownEvent, MouseButton,
    MouseDownEvent, Pixels, Point, SharedString, Window, anchored, div, px,
};
use obs_engine::TabId;
use obs_engine::link::{ToStandard, to_standard};
use obs_model::ResourceType;
use obs_reading::{ReadingDoc, copy_text, selected_text};
use obs_scripture::{
    Passage, RefStyle, Standard, StrongsNumber, Verse, Versification, format_passage,
};
use serde_json::json;

use crate::Shell;
use crate::components;
use crate::reading::{MenuRequest, ReadingPane, WordHit, has_text, verse_selection};
use crate::theme::Look;
use crate::tokens::{self, space};

/// One thing the menu can act on: a row of its left column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Selection,
    Verse,
    Lemma,
    Strongs,
    Morphology,
}

impl Target {
    /// What the left column calls it, above its value.
    pub fn kind(self) -> &'static str {
        match self {
            Target::Selection => "Selection",
            Target::Verse => "Verse",
            Target::Lemma => "Lemma",
            Target::Strongs => "Strong's number",
            Target::Morphology => "Morphology",
        }
    }
}

/// The Verse the menu was opened on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerseTarget {
    /// "Jn 3:16", in the numbering of where it was clicked.
    pub label: String,
    /// In the Standard versification; `None` for an Unmapped verse.
    pub standard: Option<Verse>,
    /// In a Bible's reading pane: the Bible's own Verse (Copy with reference copies it).
    pub native: Option<Verse>,
    /// Elsewhere (a Search hit): a Bible's own Verses, for Copy with reference.
    pub copy: Option<VerseCopy>,
}

/// A Bible's own Verses that Copy with reference copies from a Search hit (the egui
/// `VerseCopy`): the reference is in the Bible's numbering, which can differ from the
/// Standard Verse shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerseCopy {
    /// The Bible's resource id (its versification writes the reference) and abbreviation.
    pub bible: String,
    pub abbreviation: String,
    /// Its own Verses, with the last verse number each covers (`\v 1-2` → 2).
    pub natives: Vec<(Verse, u16)>,
    /// The text as shown; `None`: read from the Bible.
    pub text: Option<String>,
}

/// The reference of a Bible's own Verses in its numbering (the egui `native_reference`):
/// "Genesis 32:1", a bridge "Genesis 1:1-2", several Verses "Genesis 31:55-32:1".
pub fn native_reference<V: Versification + ?Sized>(
    natives: &[(Verse, u16)],
    v11n: &V,
) -> Option<String> {
    let &(first, _) = natives.first()?;
    let &(last, last_n) = natives.last()?;
    let end = Verse::new(last.book, last.chapter, last_n.max(last.verse));
    let passage = Passage::new(first, end).unwrap_or(Passage::verse(first));
    Some(format_passage(passage, v11n, RefStyle::Long))
}

/// The Tagged word the menu was opened on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WordTarget {
    pub hit: WordHit,
    pub strongs: StrongsNumber,
    pub lemma: Option<String>,
    /// The Bible tags the word with its Lemma (an English Bible's Lemma comes from a
    /// Lexicon, and its text cannot be searched by Lemma: it is searched by number instead).
    pub tagged_lemma: bool,
    /// Plain English where the code is one we read, else the code as tagged.
    pub morphology: Option<String>,
}

/// Everything the menu offers, gathered when it opens and kept while it is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuTargets {
    /// The selected text, as selected.
    pub selection: Option<String>,
    pub verse: Option<VerseTarget>,
    pub word: Option<WordTarget>,
    /// The Resource clicked in (id and type), for Search this.
    pub resource: Option<(String, ResourceType)>,
    /// The target whose actions the right column shows.
    pub chosen: Target,
    /// The active Highlight palette's styles, in its order (#181), for the selection.
    pub styles: Vec<StyleItem>,
    /// There is a User database to keep Annotations in.
    pub can_annotate: bool,
    /// The Note Selection key, as the platform writes it (#395).
    pub note_key: String,
}

/// A Highlight style as the menu offers it: its id, name, look and Selection key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyleItem {
    pub id: String,
    pub label: String,
    pub appearance: obs_engine::StyleAppearance,
    pub key: String,
}

impl MenuTargets {
    fn new(
        selection: Option<String>,
        verse: Option<VerseTarget>,
        word: Option<WordTarget>,
        resource: Option<(String, ResourceType)>,
    ) -> Self {
        let mut m = Self {
            selection,
            verse,
            word,
            resource,
            chosen: Target::Selection,
            styles: Vec::new(),
            can_annotate: false,
            note_key: String::new(),
        };
        // A Tagged word's study comes first; then the selection; then the Verse.
        let targets = m.targets();
        m.chosen = [Target::Lemma, Target::Strongs, Target::Selection]
            .into_iter()
            .find(|t| targets.contains(t))
            .or_else(|| targets.first().copied())
            .unwrap_or(Target::Selection);
        m
    }

    /// The left column, in order.
    pub fn targets(&self) -> Vec<Target> {
        let mut out = Vec::new();
        if self.selection.is_some() {
            out.push(Target::Selection);
        }
        if self.verse.is_some() {
            out.push(Target::Verse);
        }
        if let Some(w) = &self.word {
            if w.lemma.is_some() {
                out.push(Target::Lemma);
            }
            out.push(Target::Strongs);
            if w.morphology.is_some() {
                out.push(Target::Morphology);
            }
        }
        out
    }

    /// A target's value as the left column shows it.
    pub fn value(&self, target: Target) -> String {
        match target {
            Target::Selection => {
                let text = self.selection.as_deref().unwrap_or_default();
                let words: Vec<&str> = text.split_whitespace().collect();
                let mut shown = words.join(" ");
                if shown.chars().count() > 28 {
                    shown = shown.chars().take(27).collect::<String>() + "…";
                }
                format!("“{shown}”")
            }
            Target::Verse => self
                .verse
                .as_ref()
                .map(|v| v.label.clone())
                .unwrap_or_default(),
            Target::Lemma => self
                .word
                .as_ref()
                .and_then(|w| w.lemma.clone())
                .unwrap_or_default(),
            Target::Strongs => self
                .word
                .as_ref()
                .map(|w| w.strongs.to_string())
                .unwrap_or_default(),
            Target::Morphology => self
                .word
                .as_ref()
                .and_then(|w| w.morphology.clone())
                .unwrap_or_default(),
        }
    }

    /// The selection is a word or short phrase: the English-word chooser can take it.
    fn short_selection(&self) -> Option<&str> {
        let text = self.selection.as_deref()?.trim();
        let words = text.split_whitespace().count();
        (1..=3).contains(&words).then_some(text)
    }

    /// The chosen target's actions, in order: each with its label and whether it can run now.
    pub fn actions(&self) -> Vec<(MenuAction, String, bool)> {
        let mut out = Vec::new();
        match self.chosen {
            Target::Selection => {
                // The active Highlight palette, in its order (#181).
                for (i, style) in self.styles.iter().enumerate() {
                    out.push((
                        MenuAction::Highlight(i),
                        style.label.clone(),
                        self.can_annotate,
                    ));
                }
                // Its window (#396), as egui's: with a User database.
                out.push((
                    MenuAction::HighlightStyles,
                    "Highlight styles".into(),
                    self.can_annotate,
                ));
                // The popup Note editor (#395).
                out.push((MenuAction::Note, "Note…".into(), self.can_annotate));
                out.push((MenuAction::Copy, "Copy".into(), true));
                out.push((MenuAction::SearchThis, "Search this".into(), true));
                out.push((MenuAction::LookUp, "Look up in Dictionary".into(), true));
                out.push((
                    MenuAction::ChooseWord,
                    "Word Study…".into(),
                    self.short_selection().is_some(),
                ));
            }
            Target::Verse => {
                let Some(v) = &self.verse else {
                    return out;
                };
                let mapped = v.standard.is_some();
                for (action, label) in [
                    (MenuAction::PassageGuide, "Passage Guide"),
                    (MenuAction::ExegeticalGuide, "Exegetical Guide"),
                    (MenuAction::CrossReferences, "Cross-references"),
                    (MenuAction::TextComparison, "Text Comparison"),
                ] {
                    out.push((action, label.into(), mapped));
                }
                out.push((
                    MenuAction::CopyVerse,
                    "Copy with reference".into(),
                    v.native.is_some() || v.copy.is_some(),
                ));
                out.push((
                    MenuAction::NoteOnVerse,
                    "Add Note on verse".into(),
                    self.can_annotate && (v.native.is_some() || mapped),
                ));
            }
            Target::Lemma | Target::Strongs => {
                let Some(w) = &self.word else {
                    return out;
                };
                out.push((MenuAction::WordStudy, "Word Study".into(), true));
                out.push((
                    MenuAction::OpenLexicon,
                    "Open in preferred Lexicon".into(),
                    true,
                ));
                out.push((MenuAction::PinWordInfo, "Pin in Word Info".into(), true));
                let (shown, action) = match (self.chosen, &w.lemma) {
                    (Target::Lemma, Some(lemma)) => (lemma.clone(), MenuAction::SearchLemma),
                    _ => (w.strongs.to_string(), MenuAction::SearchStrongs),
                };
                out.push((action, format!("Search Bible for {shown}"), true));
            }
            Target::Morphology => {
                out.push((MenuAction::CopyMorphology, "Copy".into(), true));
                out.push((MenuAction::PinWordInfo, "Pin in Word Info".into(), true));
            }
        }
        out
    }
}

/// Something done from the menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuAction {
    /// Highlight the selection with the menu's style at this place.
    Highlight(usize),
    /// Open the Highlight styles window (#181).
    HighlightStyles,
    /// Write a Note on the selection (#395).
    Note,
    Copy,
    SearchThis,
    LookUp,
    ChooseWord,
    PassageGuide,
    ExegeticalGuide,
    CrossReferences,
    TextComparison,
    CopyVerse,
    /// Write a Note on the Verse (#395).
    NoteOnVerse,
    WordStudy,
    OpenLexicon,
    PinWordInfo,
    SearchLemma,
    SearchStrongs,
    CopyMorphology,
}

/// The icon egui's right-click menu shows before an action (`with_icon`, #479); Highlight
/// styles has none, and a Highlight style its swatch.
fn action_icon(action: MenuAction) -> Option<crate::icons::Icon> {
    use crate::icons::Icon;
    Some(match action {
        MenuAction::Highlight(_) | MenuAction::HighlightStyles => return None,
        MenuAction::Note | MenuAction::NoteOnVerse => Icon::Note,
        MenuAction::Copy | MenuAction::CopyVerse | MenuAction::CopyMorphology => Icon::Copy,
        MenuAction::SearchThis | MenuAction::SearchLemma | MenuAction::SearchStrongs => {
            Icon::Search
        }
        MenuAction::LookUp => Icon::Articles,
        MenuAction::ChooseWord | MenuAction::WordStudy => Icon::WordStudy,
        MenuAction::PassageGuide => Icon::PassageGuide,
        MenuAction::ExegeticalGuide => Icon::ExegeticalGuide,
        MenuAction::CrossReferences => Icon::CrossReferences,
        MenuAction::TextComparison => Icon::TextComparison,
        MenuAction::OpenLexicon => Icon::Lexicon,
        MenuAction::PinWordInfo => Icon::Pin,
    })
}

/// An open right-click menu.
pub struct ContextMenu {
    pub tab: TabId,
    pub targets: MenuTargets,
    /// Where it opens, in window points.
    pub at: Point<Pixels>,
    focus: FocusHandle,
    /// The keyboard was put in it.
    focused: bool,
    /// The pane it was opened on: the keyboard goes back there when it closes.
    return_focus: FocusHandle,
    /// The left column's rows, by target index: the keyboard moving onto one chooses it.
    target_focus: Vec<FocusHandle>,
    /// The left column's row the keyboard was on when last drawn.
    keyed: Option<usize>,
}

/// "Jn 3:16" in `doc`'s own numbering.
fn short_label(doc: &ReadingDoc, verse: Verse) -> String {
    format_passage(Passage::verse(verse), &doc.versification, RefStyle::Short)
}

impl Shell {
    /// What a reading pane's menu offers (the egui Shell's `reading_targets`): its selection
    /// (the word right-clicked, or the selection it was in), the Verse there, and the Tagged
    /// word there.
    fn reading_targets(&self, pane: &ReadingPane, req: &MenuRequest) -> MenuTargets {
        let view = pane.view();
        let doc = Arc::clone(&view.doc);
        let sel = pane.selection().filter(|s| has_text(view, s));
        let selection = sel.map(|s| selected_text(&doc, &s).trim().to_string());
        // Where the click was: the word under the pointer, else the text under it, else (the
        // menu opened from the keyboard with the pointer off the text) the selection's start.
        let at = req
            .word
            .as_ref()
            .map(|w| (w.unit, w.range.start))
            .or_else(|| req.pointer_at.map(|p| (p.unit, p.byte)))
            .or_else(|| sel.map(|s| s.range(&doc).0).map(|p| (p.unit, p.byte)));
        let word = req
            .word
            .clone()
            .or_else(|| {
                let (unit, byte) = at?;
                let (range, _) = doc.tagged_word_at(unit, byte)?;
                Some(WordHit { unit, range })
            })
            .and_then(|hit| {
                let shown = crate::word_info::shown_word(&self.session, &doc, &hit)?;
                let main = shown.main;
                let tagged_lemma =
                    doc.tagged_word_at(hit.unit, hit.range.start)
                        .is_some_and(|(_, parts)| {
                            parts
                                .iter()
                                .any(|p| p.strongs == main.strongs && p.lemma.is_some())
                        });
                Some(WordTarget {
                    hit,
                    strongs: main.strongs,
                    lemma: main.lemma,
                    tagged_lemma,
                    morphology: main.morphology.or(main.morph_code),
                })
            });
        let verse = verse_target(&doc, at, req.reference);
        let resource = Some((doc.manifest.resource_id.clone(), doc.manifest.resource_type));
        MenuTargets::new(selection, verse, word, resource)
    }

    /// The active palette's styles, as the menu offers them (#181).
    fn menu_styles(&mut self) -> Vec<StyleItem> {
        let keys = crate::annotate::SelectionKeyText::of(&self.session);
        let book = self.marks.styles(&self.session);
        book.active_styles()
            .into_iter()
            .enumerate()
            .map(|(i, s)| StyleItem {
                id: s.id.clone(),
                label: obs_engine::style_label(s, &book.all),
                appearance: s.appearance,
                key: keys.slot(i).to_string(),
            })
            .collect()
    }

    /// Open Tab `tab`'s menu for what its pane asked: with nothing to act on, it stays shut
    /// (and never shows the last menu).
    pub(crate) fn open_context_menu(
        &mut self,
        tab: TabId,
        pane: &Entity<ReadingPane>,
        req: MenuRequest,
        cx: &mut Context<Self>,
    ) {
        let mut targets = self.reading_targets(pane.read(cx), &req);
        targets.styles = self.menu_styles();
        targets.can_annotate = self.session.is_enabled("annotation.highlight");
        targets.note_key = crate::annotate::SelectionKeyText::of(&self.session)
            .note()
            .to_string();
        let return_focus = pane.read(cx).focus_handle().clone();
        self.context_menu = (!targets.targets().is_empty()).then(|| ContextMenu {
            tab,
            target_focus: targets
                .targets()
                .iter()
                .map(|_| cx.focus_handle())
                .collect(),
            keyed: None,
            targets,
            at: req.at,
            focus: cx.focus_handle(),
            focused: false,
            return_focus,
        });
        cx.notify();
    }

    /// Close the menu; the keyboard goes back to the pane it was opened on.
    pub fn close_context_menu(&mut self, cx: &mut Context<Self>) {
        if let Some(menu) = self.context_menu.take() {
            self.focus_after_in(menu.tab, menu.return_focus);
            cx.notify();
        }
    }

    /// The open menu, if any.
    pub fn context_menu(&self) -> Option<&ContextMenu> {
        self.context_menu.as_ref()
    }

    /// Run a menu action, as the egui Shell's `menu_action`.
    pub fn menu_action(&mut self, action: MenuAction, new_tab: bool, cx: &mut Context<Self>) {
        let Some(menu) = self.context_menu.take() else {
            return;
        };
        cx.notify();
        self.focus_after_in(menu.tab, menu.return_focus.clone());
        let tab = menu.tab;
        let m = &menu.targets;
        self.session.workspace.user_focused(tab);
        let selection = m.selection.clone().unwrap_or_default();
        let passage = m
            .verse
            .as_ref()
            .and_then(|v| v.standard)
            .map(|v| format_passage(Passage::verse(v), &Standard, RefStyle::Long));
        let strongs = m.word.as_ref().map(|w| w.strongs.to_string());
        let bible = m
            .resource
            .as_ref()
            .filter(|(_, ty)| *ty == ResourceType::Bible)
            .map(|(id, _)| id.clone());
        let open_at = |id: &'static str| (id, json!({ "passage": passage, "new_tab": new_tab }));
        let run: Option<(&'static str, serde_json::Value)> = match action {
            MenuAction::Highlight(i) => {
                if let Some(style) = m.styles.get(i) {
                    let style = style.id.clone();
                    self.annotate(tab, crate::annotate::Annotate::Highlight(style), false, cx);
                }
                None
            }
            MenuAction::HighlightStyles => {
                self.run_in(cx, "view.highlight_styles", &json!({}));
                None
            }
            MenuAction::Copy => {
                if let Some(text) = self.pane(tab).and_then(|p| p.read(cx).copy_text()) {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
                None
            }
            MenuAction::Note => {
                self.annotate(tab, crate::annotate::Annotate::Note, false, cx);
                None
            }
            MenuAction::NoteOnVerse => {
                let (native, standard) = m
                    .verse
                    .as_ref()
                    .map_or((None, None), |v| (v.native, v.standard));
                self.note_on_verse(tab, native, standard, menu.at, cx);
                None
            }
            MenuAction::SearchThis => {
                let words: Vec<&str> = selection.split_whitespace().collect();
                match (&m.resource, words.is_empty()) {
                    (Some((id, ty)), false) => {
                        let query = format!("\"{}\"", words.join(" ").replace('"', ""));
                        Some((
                            "search.run",
                            if *ty == ResourceType::Bible {
                                json!({ "text": query, "mode": "bible", "bibles": id, "split": new_tab })
                            } else {
                                json!({ "text": query, "mode": "library", "resources": id, "split": new_tab })
                            },
                        ))
                    }
                    _ => None,
                }
            }
            MenuAction::LookUp => Some((
                "dictionary.lookup",
                json!({ "text": selection, "new_tab": new_tab }),
            )),
            MenuAction::ChooseWord => Some((
                "word_study.choose",
                json!({ "words": selection, "new_tab": new_tab }),
            )),
            MenuAction::PassageGuide => passage.is_some().then(|| open_at("guide.passage_guide")),
            MenuAction::ExegeticalGuide => {
                passage.is_some().then(|| open_at("guide.exegetical_guide"))
            }
            MenuAction::CrossReferences => {
                passage.is_some().then(|| open_at("tool.cross_references"))
            }
            MenuAction::TextComparison => {
                passage.is_some().then(|| open_at("tool.text_comparison"))
            }
            MenuAction::CopyVerse if m.verse.as_ref().is_some_and(|v| v.copy.is_some()) => {
                if let Some(text) = m
                    .verse
                    .as_ref()
                    .and_then(|v| self.copied_hit(v.copy.as_ref()?))
                {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
                None
            }
            MenuAction::CopyVerse => {
                let text = self.pane(tab).and_then(|p| {
                    let doc = Arc::clone(&p.read(cx).view().doc);
                    let native = m.verse.as_ref()?.native?;
                    Some(copy_text(&doc, &verse_selection(&doc, native)?))
                });
                if let Some(text) = text {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
                None
            }
            MenuAction::WordStudy => strongs.map(|n| {
                (
                    "word_study.open",
                    json!({ "strongs": n, "new_tab": new_tab }),
                )
            }),
            MenuAction::OpenLexicon => {
                strongs.map(|n| ("lexicon.open", json!({ "strongs": n, "new_tab": new_tab })))
            }
            MenuAction::PinWordInfo => {
                let shown = m.word.as_ref().and_then(|w| {
                    let doc = Arc::clone(&self.pane(tab)?.read(cx).view().doc);
                    crate::word_info::shown_word(&self.session, &doc, &w.hit)
                });
                if let Some(shown) = shown {
                    self.session.word_info.pin(shown);
                    self.run("tool.word_info", &json!({}));
                }
                None
            }
            MenuAction::SearchLemma | MenuAction::SearchStrongs => {
                let query = match (action, m.word.as_ref()) {
                    (MenuAction::SearchLemma, Some(w)) if w.tagged_lemma => {
                        w.lemma.as_ref().map(|l| format!("lemma:{l}"))
                    }
                    (_, Some(w)) => Some(format!("strong:{}", w.strongs)),
                    _ => None,
                };
                query.map(|q| {
                    let mut params = json!({ "text": q, "mode": "bible", "split": new_tab });
                    if let Some(b) = &bible {
                        params["bibles"] = json!(b);
                    }
                    ("search.run", params)
                })
            }
            MenuAction::CopyMorphology => {
                if let Some(text) = m.word.as_ref().and_then(|w| w.morphology.clone()) {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
                None
            }
        };
        if let Some((id, params)) = run {
            self.run_in(cx, id, &params);
        }
    }

    /// After an action chosen from the keyboard: a Tab it showed (a Guide, a Tool) takes the
    /// keyboard, to its tab, so the keys go on to the Tab that is focused, as egui's act on it
    /// (Ctrl+W closes the Passage Guide just opened, not the Bible; #398). The Command box and
    /// a Guide's controls do the same.
    fn keyboard_to_shown_tab(&mut self, tab: TabId) {
        if let Some(t) = self.session.workspace.focused()
            && t != tab
        {
            self.session
                .workspace
                .push_effect(obs_engine::Effect::KeyboardToTab(t));
        }
    }

    /// Copy with reference from a Search hit (the egui `copy_verse`): its text as shown (else
    /// read from the Bible), then its reference in the Bible's numbering and the Bible.
    fn copied_hit(&self, c: &VerseCopy) -> Option<String> {
        let doc = crate::reading::open_doc(&self.session, &c.bible)
            .ok()
            .map(|(doc, _)| doc);
        let text = c.text.clone().or_else(|| {
            let doc = doc.as_ref()?;
            let texts: Vec<&str> = c
                .natives
                .iter()
                .filter_map(|(n, _)| doc.verse_text(*n))
                .collect();
            Some(
                texts
                    .join(" ")
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" "),
            )
        })?;
        let reference = match &doc {
            Some(doc) => native_reference(&c.natives, &doc.versification),
            None => native_reference(&c.natives, &Standard),
        }?;
        Some(format!("{}\n{reference} ({})", text.trim(), c.abbreviation))
    }

    /// Open Search Tab `tab`'s menu on result row `row`'s hit `hit` (the egui `search_menu`):
    /// the Verse of a Bible hit, with Copy with reference copying the hit as shown. A Library
    /// result has none: the menu stays shut.
    pub(crate) fn open_search_menu(
        &mut self,
        tab: TabId,
        (row, hit): (usize, usize),
        at: Point<Pixels>,
        return_focus: FocusHandle,
        cx: &mut Context<Self>,
    ) {
        let verse = (|| {
            let st = self
                .session
                .search_tab(tab)
                .filter(|st| st.mode == obs_engine::SearchMode::Bible)?;
            let results = st.results.as_ref()?;
            let r = results.rows.get(row)?;
            let (hit, h) = r
                .hits
                .get(hit)
                .map(|h| (hit, h))
                .or_else(|| Some((0, r.hits.first()?)))?;
            let bible = results.bibles.get(h.bible)?;
            let standard = r.standard;
            let label = match standard {
                Some(v) => format_passage(Passage::verse(v), &Standard, RefStyle::Short),
                None => format!("{} ({})", h.native.osis(), bible.abbreviation),
            };
            let copy = VerseCopy {
                bible: bible.id.clone(),
                abbreviation: bible.abbreviation.clone(),
                natives: vec![(h.native, h.last)],
                text: st.snippet(row, hit).map(|s| s.text.clone()),
            };
            Some(VerseTarget {
                label,
                standard,
                native: None,
                copy: Some(copy),
            })
        })();
        let mut targets = MenuTargets::new(None, verse, None, None);
        targets.can_annotate = self.session.is_enabled("annotation.highlight");
        self.context_menu = (!targets.targets().is_empty()).then(|| ContextMenu {
            tab,
            target_focus: targets
                .targets()
                .iter()
                .map(|_| cx.focus_handle())
                .collect(),
            keyed: None,
            targets,
            at,
            focus: cx.focus_handle(),
            focused: false,
            return_focus,
        });
        cx.notify();
    }

    /// Open Text Comparison `tab`'s menu on a Verse block (the egui `comparison_menu`, #393):
    /// its Standard Verse, with Copy with reference copying the row right-clicked as shown, in
    /// that Bible's own numbering.
    pub(crate) fn open_comparison_menu(
        &mut self,
        tab: TabId,
        req: crate::comparison::ComparisonMenuRequest,
        return_focus: FocusHandle,
        cx: &mut Context<Self>,
    ) {
        let verse = VerseTarget {
            label: format_passage(Passage::verse(req.verse), &Standard, RefStyle::Short),
            standard: Some(req.verse),
            native: None,
            copy: req.copy,
        };
        let mut targets = MenuTargets::new(None, Some(verse), None, None);
        targets.can_annotate = self.session.is_enabled("annotation.highlight");
        self.context_menu = Some(ContextMenu {
            tab,
            target_focus: targets
                .targets()
                .iter()
                .map(|_| cx.focus_handle())
                .collect(),
            keyed: None,
            targets,
            at: req.at,
            focus: cx.focus_handle(),
            focused: false,
            return_focus,
        });
        cx.notify();
    }

    /// The open menu, drawn at where it was opened, over a backdrop a click on closes it.
    pub(crate) fn context_menu_overlay(
        &mut self,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let menu = self.context_menu.as_mut()?;
        if !menu.focused {
            menu.focused = true;
            window.focus(&menu.focus, cx);
        }
        // The keyboard moving onto a target chooses it, as the pointer moving onto one does;
        // a pointer resting elsewhere does not take it back.
        let keyed = menu.target_focus.iter().position(|f| f.is_focused(window));
        if keyed != menu.keyed {
            menu.keyed = keyed;
            if let Some(target) = keyed.and_then(|i| menu.targets.targets().get(i).copied()) {
                menu.targets.chosen = target;
            }
        }
        let target_focus = menu.target_focus.clone();
        let m = menu.targets.clone();
        let tab = menu.tab;
        let ch = look.chrome;
        // Both columns are egui `ui.vertical`s: egui's item spacing (`space::S`) between rows.
        let mut left = div()
            .flex()
            .flex_col()
            .gap(px(look.pt(space::S)))
            .min_w(px(look.pt(tokens::size::LABEL_COLUMN_WIDE)));
        for (i, target) in m.targets().into_iter().enumerate() {
            let value = m.value(target);
            let chosen = m.chosen == target;
            left = left.child(
                div()
                    .text_size(px(look.pt(tokens::text::SMALL)))
                    .text_color(tokens::rgba(ch.muted))
                    .child(target.kind()),
            );
            left = left.child(
                components::menu_item(
                    SharedString::from(format!("menu-target-{i}")),
                    value.clone(),
                    None,
                    look,
                )
                .accessibility_label(format!("{}: {value}", target.kind()))
                .when_some(target_focus.get(i), |b, f| b.track_focus(f))
                .selected(chosen)
                .when(chosen, |b| b.bg(tokens::rgba(ch.selection)))
                .on_hover(cx.listener(move |s, hovered: &bool, _, cx| {
                    if *hovered && let Some(menu) = s.context_menu.as_mut() {
                        menu.targets.chosen = target;
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |s, _, _, cx| {
                    if let Some(menu) = s.context_menu.as_mut() {
                        menu.targets.chosen = target;
                        cx.notify();
                    }
                })),
            );
        }
        let mut right = div().flex().flex_col().gap(px(look.pt(space::S)));
        for (i, (action, label, enabled)) in m.actions().into_iter().enumerate() {
            let id = SharedString::from(format!("menu-action-{i}"));
            let item = match action {
                // A swatch of the style's colour, its name and its Selection key (#181).
                MenuAction::Highlight(s) => match m.styles.get(s) {
                    Some(style) => crate::annotate::style_menu_item(
                        id,
                        &style.label,
                        &style.appearance,
                        &style.key,
                        look,
                    ),
                    None => components::menu_item(id, label, None, look),
                },
                // Note… with its Selection key, as egui's (#395).
                MenuAction::Note => {
                    let key = (!m.note_key.is_empty()).then_some(m.note_key.as_str());
                    components::menu_item_with_icon(id, label, key, action_icon(action), look)
                }
                _ => components::menu_item_with_icon(id, label, None, action_icon(action), look),
            };
            right = right.child(
                item.disabled(!enabled)
                    .when(!enabled, |b| b.text_color(tokens::rgba(ch.muted)))
                    .on_click(cx.listener(move |s, ev: &gpui_kit::ClickEvent, _, cx| {
                        let m = ev.modifiers();
                        s.menu_action(action, crate::workspace::command_held(&m), cx);
                        if matches!(ev, gpui_kit::ClickEvent::Keyboard(_)) {
                            s.keyboard_to_shown_tab(tab);
                        }
                    })),
            );
            // egui's separators: after Highlight styles and after the Verse Guides
            // (egui `context_menu.rs` `actions_ui`).
            if matches!(
                action,
                MenuAction::HighlightStyles | MenuAction::TextComparison
            ) {
                right = right.child(components::menu_separator(look));
            }
        }
        let at = menu.at;
        let focus = menu.focus.clone();
        let close = cx.listener(|s, _: &MouseDownEvent, _, cx| s.close_context_menu(cx));
        let close_right = cx.listener(|s, _: &MouseDownEvent, _, cx| s.close_context_menu(cx));
        Some(
            div()
                .id("context-menu-backdrop")
                .absolute()
                .size_full()
                .occlude()
                .on_mouse_down(MouseButton::Left, close)
                .on_mouse_down(MouseButton::Right, close_right)
                // Kept inside the window: a right-click near its bottom or right edge opens
                // the menu above or to the left of the pointer.
                .child(
                    anchored().position(at).snap_to_window().child(
                        components::menu("Context menu", look)
                            .track_focus(&focus)
                            .occlude()
                            // A click inside the menu is not a click on the backdrop.
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                            .on_key_down(cx.listener(|s, ev: &KeyDownEvent, _, cx| {
                                if ev.keystroke.key == "escape" {
                                    s.close_context_menu(cx);
                                    cx.stop_propagation();
                                }
                            }))
                            .flex()
                            .flex_row()
                            .gap(px(look.pt(space::M)))
                            .child(left)
                            .child(div().w(px(1.0)).self_stretch().bg(tokens::rgba(ch.rule)))
                            .child(right)
                            .test_support()
                            // Tab and Shift+Tab go round the menu's rows and never leave it
                            // for the controls behind the backdrop.
                            .focus_trap("context-menu-trap", &focus),
                    ),
                )
                .into_any_element(),
        )
    }
}

/// The Verse a reading pane's menu offers (the egui Shell's `verse_target`): the first target
/// of a Scripture reference under the pointer, else the Bible's or Commentary's Verse at the
/// click.
fn verse_target(
    doc: &ReadingDoc,
    at: Option<(usize, usize)>,
    reference: Option<(usize, usize)>,
) -> Option<VerseTarget> {
    if let Some((unit, span)) = reference {
        let (passage, label) = crate::references::first_target(doc, unit, span)?;
        return Some(VerseTarget {
            label,
            standard: Some(passage.start()),
            native: None,
            copy: None,
        });
    }
    let (unit, byte) = at?;
    let verse = doc.verse_containing(unit, byte)?;
    if doc.manifest.resource_type == ResourceType::Bible {
        let standard = match to_standard(doc.verse_map.as_deref(), verse) {
            ToStandard::Verse(v) => Some(v),
            ToStandard::Unmapped => None,
        };
        return Some(VerseTarget {
            label: short_label(doc, verse),
            standard,
            native: Some(verse),
            copy: None,
        });
    }
    // A Commentary's sections are keyed in the Standard versification.
    Some(VerseTarget {
        label: format_passage(Passage::verse(verse), &Standard, RefStyle::Short),
        standard: Some(verse),
        native: None,
        copy: None,
    })
}
