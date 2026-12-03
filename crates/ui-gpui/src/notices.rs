//! The Update notice (#276, ADR 0017) and toasts. The engine checks for, downloads, verifies
//! and installs updates ([`obs_engine::updates`]); this draws where that is, as the egui app's
//! `shell/update_notice.rs` does:
//!
//! - The launch Update check starts [`LAUNCH_CHECK_DELAY_SECS`] after the first frame, once the
//!   app armed it ([`Shell::arm_launch_update_check`]), so it never delays the first window.
//! - The notice sits at the window's bottom right and does not block the app: the new version,
//!   its release notes, Update now / Later / Skip this version; then the download's progress
//!   with Cancel; then Restart now. A failure says what went wrong in plain words and offers
//!   Open the download page.
//! - The first launch that checks automatically says so once, with Turn off.
//!
//! A toast (an engine `Message`) shows near the window's bottom for [`TOAST_SECS`].

use std::ffi::OsString;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::base::{TestSupportExt as _, TestTextExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, ElementId, SharedString, div, px};
use obs_engine::updates::{
    LAUNCH_CHECK_DELAY_SECS, NotesBlock, Release, UpdateError, UpdateStatus,
};
use serde_json::json;

use crate::Shell;
use crate::components;
use crate::theme::Look;
use crate::tokens::{rgba, size, space};

/// How long a toast shows.
pub const TOAST_SECS: f64 = 4.0;

/// The first-run note about automatic Update checks.
pub const FIRST_RUN_NOTE: &str = "Open Bible Software asks GitHub for its newest version a \
     few seconds after it starts. Only the release list is requested; nothing about you or your \
     data is sent.";

/// What the notice says about checking a download before it is installed (no release key is
/// compiled in yet, ADR 0017).
pub const CHECKSUM_NOTE: &str = "The download is checked against the release's SHA-256 \
     checksums (SHA256SUMS) before anything is replaced. Release signing is not set up yet.";

/// When the launch Update check is due.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum LaunchCheck {
    /// Not armed (tests): no automatic check.
    #[default]
    Off,
    /// Armed; the first frame starts the clock.
    Armed,
    /// Started, or not wanted.
    Done,
}

/// Starts the updated app (Restart now): the system's ([`system_relaunch`]) unless a test
/// replaces it ([`Shell::set_relaunch`]).
pub type Relaunch = Rc<dyn Fn(&Path) -> Result<(), String>>;

/// The notices' state between frames.
#[derive(Default)]
pub struct Notices {
    pub launch_check: LaunchCheck,
    /// Each toast's number, so the timer of an older one leaves a newer one.
    toast_seq: u64,
    /// Why Update now cannot replace this copy, probed once per release on offer (the probe
    /// writes a file in the install folder), keyed by its tag.
    cannot: Option<(String, Option<UpdateError>)>,
    /// Starts the updated app; `None`: [`system_relaunch`].
    relaunch: Option<Relaunch>,
}

/// The smoke-check automation settings: they drive this process only, so the restarted app
/// never replays them (the egui app's `AUTOMATION_VARS`).
pub const AUTOMATION_VARS: [&str; 5] = [
    "OBS_SCRIPT",
    "OBS_INPUT",
    "OBS_SHOT",
    "OBS_SHOT_FRAME",
    "OBS_STEPS",
];

/// `OBS_RELAUNCH_<NAME>` becomes `OBS_<NAME>` in the restarted app: the update end-to-end
/// test's automation for the new version.
pub const RELAUNCH_PREFIX: &str = "OBS_RELAUNCH_";

/// The restarted app's environment, from this one's `vars`: the variables to remove and the
/// ones to set (the egui app's `relaunch_env`).
pub fn relaunch_env(
    vars: impl IntoIterator<Item = (OsString, OsString)>,
) -> (Vec<OsString>, Vec<(String, OsString)>) {
    let mut remove: Vec<OsString> = AUTOMATION_VARS.iter().map(Into::into).collect();
    let mut set = Vec::new();
    for (name, value) in vars {
        if let Some(rest) = name.to_str().and_then(|n| n.strip_prefix(RELAUNCH_PREFIX)) {
            set.push((format!("OBS_{rest}"), value));
            remove.push(name);
        }
    }
    (remove, set)
}

/// Start `exe` with this process's arguments, without its automation settings.
pub fn system_relaunch(exe: &Path) -> Result<(), String> {
    let (remove, set) = relaunch_env(std::env::vars_os());
    let mut command = std::process::Command::new(exe);
    command.args(std::env::args_os().skip(1));
    for name in remove {
        command.env_remove(name);
    }
    command
        .envs(set)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// The notice's title for `status`.
pub fn notice_title(status: &UpdateStatus) -> &'static str {
    match status {
        UpdateStatus::Available(_) => "Update available",
        UpdateStatus::Downloading { .. } => "Updating Open Bible Software",
        UpdateStatus::Installed { .. } => "Update installed",
        UpdateStatus::Failed {
            release: Some(_), ..
        } => "Update not installed",
        UpdateStatus::Failed { release: None, .. } => "Could not check for updates",
        UpdateStatus::UpToDate => "No update available",
        UpdateStatus::Checking { .. } | UpdateStatus::Idle => "Check for updates",
    }
}

fn megabytes(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1_000_000.0)
}

/// What a notice's button does.
#[derive(Clone)]
enum Act {
    Run(&'static str),
    OpenPage,
    TurnOff,
}

impl Shell {
    /// Start the launch Update check [`LAUNCH_CHECK_DELAY_SECS`] after the first frame (the
    /// app does; tests do not).
    pub fn arm_launch_update_check(&mut self) {
        self.notices.launch_check = LaunchCheck::Armed;
    }

    /// The first frame arms the launch check's timer.
    fn launch_update_check(&mut self, cx: &mut Context<Self>) {
        if self.notices.launch_check != LaunchCheck::Armed {
            return;
        }
        self.notices.launch_check = LaunchCheck::Done;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs_f64(LAUNCH_CHECK_DELAY_SECS))
                .await;
            let _ = this.update(cx, |s, cx| {
                s.session.launch_update_check();
                cx.notify();
            });
        })
        .detach();
    }

    /// Show `message` as a toast for [`TOAST_SECS`].
    pub(crate) fn show_toast(&mut self, message: String, cx: &mut Context<Self>) {
        self.toast = Some(message);
        self.notices.toast_seq += 1;
        let seq = self.notices.toast_seq;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs_f64(TOAST_SECS))
                .await;
            let _ = this.update(cx, |s, cx| {
                if s.notices.toast_seq == seq {
                    s.toast = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// `Restart(exe)`: start the updated app and close this one, the Last session written
    /// first when the Shell writes it.
    pub(crate) fn restart_into(&mut self, exe: &Path, cx: &mut Context<Self>) {
        // A Note being written is saved first, as closing does; one that cannot be saved
        // stops the restart and shows why (#395, the egui `restart_now`).
        if !self.may_close(cx) {
            self.show_toast(
                "Save or discard the Note being written, then click Restart now again.".into(),
                cx,
            );
            return;
        }
        if self.save_session
            && let Err(e) = self.session.save_last_session()
        {
            log::warn!("Last session: {e}");
        }
        let started = match &self.notices.relaunch {
            Some(relaunch) => relaunch(exe),
            None => system_relaunch(exe),
        };
        match started {
            Ok(()) => {
                log::info!("restarting into the updated app");
                cx.quit();
            }
            Err(e) => self.show_toast(
                format!(
                    "Could not start the new version ({e}). Close Open Bible Software and start \
                     it again to use it."
                ),
                cx,
            ),
        }
    }

    /// Tests: start the updated app with `relaunch` instead of the system's.
    pub fn set_relaunch(&mut self, relaunch: Relaunch) {
        self.notices.relaunch = Some(relaunch);
    }

    /// Why Update now cannot replace this copy for the release on offer, probed once per
    /// release.
    fn cannot_update(&mut self) -> Option<UpdateError> {
        let UpdateStatus::Available(release) = self.session.updates().status() else {
            return None;
        };
        let tag = release.tag.clone();
        if let Some((t, why)) = &self.notices.cannot
            && *t == tag
        {
            return why.clone();
        }
        let why = self.session.updates().cannot_update();
        self.notices.cannot = Some((tag, why.clone()));
        why
    }

    fn act(&mut self, act: &Act, cx: &mut Context<Self>) {
        match act {
            Act::Run(command) => {
                self.run_in(cx, command, &json!({}));
            }
            Act::TurnOff => {
                self.run_in(cx, "updates.auto_check", &json!({ "on": false }));
            }
            Act::OpenPage => {
                let page = self.session.updates().download_page();
                cx.open_url(&page);
            }
        }
    }

    fn notice_button(
        &self,
        id: &'static str,
        label: &'static str,
        act: Act,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> gpui_kit::base::Button {
        components::button(ElementId::Name(id.into()), label, look)
            .on_click(cx.listener(move |s, _, _, cx| s.act(&act, cx)))
    }

    /// The Update notice and the first-run note, at the window's bottom right (the toast is
    /// drawn with the Workspace's overlays).
    pub(crate) fn notices_overlay(
        &mut self,
        look: &Look,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.launch_update_check(cx);
        // A check or download on a worker: frames keep coming until it is done.
        if self.session.updates().is_busy() {
            window.request_animation_frame();
        }
        let cannot = self.cannot_update();
        let updates = self.session.updates();
        let ch = look.chrome;
        let mut notice = if updates.first_run_note() && !updates.notice_shown() {
            components::dialog("Update checks", look)
                .child(muted(FIRST_RUN_NOTE, look))
                .child(muted("Settings → Updates turns this on or off.", look))
                .child(
                    row(look)
                        .child(self.notice_button(
                            "update-ok",
                            "OK",
                            Act::Run("updates.explained"),
                            look,
                            cx,
                        ))
                        .child(self.notice_button(
                            "update-turn-off",
                            "Turn off",
                            Act::TurnOff,
                            look,
                            cx,
                        )),
                )
        } else if updates.notice_shown() && updates.status() != &UpdateStatus::Idle {
            let status = updates.status().clone();
            let current = updates.current().to_string();
            let signed = updates.source.public_key.is_some();
            let d = components::dialog(notice_title(&status), look);
            match &status {
                UpdateStatus::Idle => d,
                UpdateStatus::Checking { .. } => d.child(muted("Checking for updates…", look)),
                UpdateStatus::UpToDate => d
                    .child(muted(
                        format!("You have the newest version of Open Bible Software ({current})."),
                        look,
                    ))
                    .child(self.notice_button(
                        "update-ok",
                        "OK",
                        Act::Run("update.later"),
                        look,
                        cx,
                    )),
                UpdateStatus::Available(release) => {
                    let d = available(d, release, &current, look);
                    match cannot {
                        Some(why) => d.child(muted(why.message(), look)).child(
                            row(look)
                                .child(self.notice_button(
                                    "update-page",
                                    "Open the download page",
                                    Act::OpenPage,
                                    look,
                                    cx,
                                ))
                                .children(self.later_and_skip(look, cx)),
                        ),
                        None => d
                            .when(!signed, |d| d.child(muted(CHECKSUM_NOTE, look)))
                            .child(
                                row(look)
                                    .child(
                                        components::primary_button(
                                            "update-now",
                                            "Update now",
                                            look,
                                        )
                                        .on_click(
                                            cx.listener(|s, _, _, cx| {
                                                s.act(&Act::Run("update.install"), cx)
                                            }),
                                        ),
                                    )
                                    .children(self.later_and_skip(look, cx)),
                            ),
                    }
                }
                UpdateStatus::Downloading {
                    release,
                    done,
                    total,
                } => {
                    let fraction = if *total > 0 {
                        *done as f32 / *total as f32
                    } else {
                        0.0
                    };
                    d.child(
                        components::loading_state(
                            format!(
                                "Downloading Open Bible Software {}… {} of {}",
                                release.version,
                                megabytes(*done),
                                megabytes(*total)
                            ),
                            Some(fraction),
                            look,
                        )
                        .test_support(),
                    )
                    .child(muted(
                        "Nothing is replaced until the download is complete and checked.",
                        look,
                    ))
                    .child(self.notice_button(
                        "update-cancel",
                        "Cancel",
                        Act::Run("update.cancel"),
                        look,
                        cx,
                    ))
                }
                UpdateStatus::Installed {
                    release,
                    backup,
                    verification,
                    ..
                } => d
                    .child(strong(
                        format!("Open Bible Software {} is installed", release.version),
                        look,
                    ))
                    .child(muted(
                        if backup.is_some() {
                            "Restart to use it. Your Library, Notes and settings were not \
                             changed; a backup of your data was taken first (File → Back up & \
                             restore…)."
                        } else {
                            "Restart to use it. Your Library, Notes and settings were not \
                             changed."
                        },
                        look,
                    ))
                    .child(muted(verification.describe(), look))
                    .child(
                        row(look)
                            .child(self.notice_button(
                                "update-restart",
                                "Restart now",
                                Act::Run("update.restart"),
                                look,
                                cx,
                            ))
                            .child(self.notice_button(
                                "update-later",
                                "Later",
                                Act::Run("update.later"),
                                look,
                                cx,
                            )),
                    ),
                UpdateStatus::Failed { error, release } => {
                    let retry = match (release, error) {
                        (
                            _,
                            UpdateError::NotWritable(_)
                            | UpdateError::NotUpdatable
                            | UpdateError::RollbackIncomplete(_),
                        ) => None,
                        (Some(_), _) => Some("update.install"),
                        (None, _) => Some("help.check_for_updates"),
                    };
                    d.child(muted(error.message(), look))
                        .when(release.is_some() || error != &UpdateError::NoRelease, |d| {
                            d.child(muted(
                                "You can download the new version yourself from the \
                                     download page.",
                                look,
                            ))
                        })
                        .child(
                            row(look)
                                .child(self.notice_button(
                                    "update-page",
                                    "Open the download page",
                                    Act::OpenPage,
                                    look,
                                    cx,
                                ))
                                .children(retry.map(|command| {
                                    self.notice_button(
                                        "update-retry",
                                        "Try again",
                                        Act::Run(command),
                                        look,
                                        cx,
                                    )
                                }))
                                .child(self.notice_button(
                                    "update-close",
                                    "Close",
                                    Act::Run("update.later"),
                                    look,
                                    cx,
                                )),
                        )
                }
            }
        } else {
            return None;
        };
        notice = notice.w(px(look.pt(size::PROSE))).bg(rgba(ch.surface));
        Some(
            div()
                .absolute()
                .bottom(px(look.pt(space::XL)))
                .right(px(look.pt(space::XL)))
                .occlude()
                .child(notice.test_support())
                .into_any_element(),
        )
    }

    fn later_and_skip(&self, look: &Look, cx: &mut Context<Self>) -> [gpui_kit::base::Button; 2] {
        [
            self.notice_button("update-later", "Later", Act::Run("update.later"), look, cx),
            self.notice_button(
                "update-skip",
                "Skip this version",
                Act::Run("update.skip"),
                look,
                cx,
            ),
        ]
    }
}

fn row(look: &Look) -> gpui_kit::Div {
    div()
        .flex()
        .flex_row()
        .flex_wrap()
        .gap(px(look.pt(space::S)))
}

fn muted(t: impl Into<SharedString>, look: &Look) -> AnyElement {
    coloured(t, look.chrome.muted, gpui_kit::FontWeight::NORMAL)
}

fn ink(t: impl Into<SharedString>, look: &Look) -> AnyElement {
    coloured(t, look.chrome.ink, gpui_kit::FontWeight::NORMAL)
}

fn strong(t: impl Into<SharedString>, look: &Look) -> AnyElement {
    coloured(t, look.chrome.ink, gpui_kit::FontWeight::SEMIBOLD)
}

fn coloured(
    t: impl Into<SharedString>,
    colour: obs_engine::Rgb,
    weight: gpui_kit::FontWeight,
) -> AnyElement {
    let t: SharedString = t.into();
    div()
        .text_color(rgba(colour))
        .font_weight(weight)
        .child(t.clone())
        .test_text(t)
        .into_any_element()
}

/// The release on offer: its version, the one this is, and its notes.
fn available(
    d: gpui_kit::Stateful<gpui_kit::Div>,
    release: &Release,
    current: &str,
    look: &Look,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let mut notes = div()
        .flex()
        .flex_col()
        .gap(px(look.pt(space::XXS)))
        .p(px(look.pt(space::M)))
        .bg(rgba(look.chrome.field));
    for block in &release.notes_blocks {
        notes = notes.child(match block {
            NotesBlock::Heading(t) => strong(t.clone(), look),
            NotesBlock::Paragraph(t) => ink(t.clone(), look),
            NotesBlock::Item(t) => ink(format!("· {t}"), look),
            NotesBlock::Code(t) => div()
                .font_family("monospace")
                .child(ink(t.clone(), look))
                .into_any_element(),
        });
    }
    d.child(strong(
        format!("Open Bible Software {} is available", release.version),
        look,
    ))
    .child(muted(format!("You have {current}."), look))
    .when(!release.notes_blocks.is_empty(), |d| d.child(notes))
}
