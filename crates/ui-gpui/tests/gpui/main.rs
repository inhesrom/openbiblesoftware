//! The GPUI UI's headless tests on GPUI's TestPlatform, one module per surface, in one test
//! binary. Each integration test file used to be its own binary, and on Linux each links all of
//! GPUI with debug info (about 1.35 GB apiece), which filled CI's disk. `rendering` and
//! `previews` stay their own binaries: rendering has its own harness on the main thread, and
//! both draw with the headless renderer.
//!
//! A new test file goes in this folder with a `mod` line here. One file's tests:
//! `cargo test -p obs-ui-gpui --test gpui guides::`.
//!
//! The tests share one process under `cargo test` (threads), and nextest gives each its own.
//! What they count is per thread (`obs_ui_gpui::job_polls`, the fixed clock) and their scratch
//! folders are named by process and thread, so either runner gives the same results.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../support/mod.rs"]
mod support;

mod a11y_audit;
mod about;
mod annotations;
mod annotations_across;
mod atlas;
mod automation;
mod backups;
mod chrome;
mod components;
mod contents_pane;
mod context_menu;
mod copy_export;
mod cross_references;
mod drag_drop;
mod favorites;
mod find;
mod floating_windows;
mod fonts;
mod footnotes;
mod guides;
mod highlight_styles;
mod highlight_styles_window;
mod import;
mod interaction;
mod interlinear;
mod keyboard_navigation;
mod keyboard_shortcuts;
mod launch;
mod library;
mod library_page;
mod link_sets;
mod menu_look;
mod missing;
mod note_margin_editing;
mod notes;
mod notes_keyboard;
mod overlays;
mod page_tone;
mod page_tone_hint;
mod pane_states;
mod parallel_resources;
mod reading;
mod reading_layout;
mod reading_plans;
mod report_problem;
mod resource_tabs;
mod resources;
mod search;
mod selection;
mod settings;
mod strong_text;
mod tab_header;
mod text_comparison;
mod text_jumps;
mod theme_editor;
mod timeline;
mod tokens;
mod tool_tabs;
mod toolbar;
mod tour;
mod update_notice;
mod user_guide;
mod visual_filters;
mod visual_filters_window;
mod window_chrome;
mod windowed_bench;
mod word_info_tab;
mod word_study;
mod workspace;
