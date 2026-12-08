//! The Update check and Update now (#276) on GPUI, against a mock release source (no request
//! reaches the network), on the TestPlatform. Each test ports the egui
//! `update_notice_tests` test of the same name.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui_base::test_support::texts;
use gpui_kit::{AnyWindowHandle, AppContext as _, Bounds, Entity, TestAppContext, point, px, size};
use obs_engine::testing::{MockRelease, MockReleases, app_exe_name, installed_archive};
use obs_engine::updates::{LAUNCH_CHECK_DELAY_SECS, Version};
use obs_engine::{JobMode, Session};
use obs_formats::sword_repo::FetchError;
use obs_ui_gpui::Shell;
use obs_ui_gpui::notices::{AUTOMATION_VARS, CHECKSUM_NOTE, FIRST_RUN_NOTE, relaunch_env};
use serde_json::json;
use support::Driver;

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "obs-gpui-update-{name}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn release(tag: &str) -> MockRelease {
    MockRelease::with_archive(
        tag,
        "## What's new\n\nSearch is faster.\n\n- Notes are kept when a Resource is updated\n- A crash on start is fixed",
        b"new app",
    )
}

fn published(releases: &[MockRelease]) -> Arc<MockReleases> {
    let m = Arc::new(MockReleases::new());
    m.publish(releases);
    m
}

/// Launch as the desktop app does, with jobs on a worker thread: the User database at
/// `dir/user.db`, the mock release source, version 1.2.3, the install in `dir/app` (when there
/// is one) and the launch check armed.
fn launch(
    cx: &mut TestAppContext,
    dir: &Path,
    releases: &Arc<MockReleases>,
) -> (AnyWindowHandle, Entity<Shell>) {
    let mut session = Session::new(JobMode::Threads(1));
    let (store, _) = obs_store::UserStore::open(&dir.join("user.db")).unwrap();
    session.attach_user(Box::new(store));
    session.set_fetch(releases.clone());
    session.set_update_source(MockReleases::source());
    session.set_current_version(Version::parse("1.2.3").unwrap());
    let exe = dir.join("app").join(app_exe_name());
    if exe.exists() {
        session.set_install(obs_engine::updates::Install::of_exe(&exe));
    }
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
    cx.update(|cx| {
        shell.update(cx, |s, _| {
            s.restore_at_launch();
            s.arm_launch_update_check();
        })
    });
    frame(cx, handle);
    (handle, shell)
}

fn close(cx: &mut TestAppContext, handle: AnyWindowHandle, shell: Entity<Shell>) {
    drop(shell);
    cx.update_window(handle, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
}

fn frame(cx: &mut TestAppContext, handle: AnyWindowHandle) {
    cx.update_window(handle, |_, window, cx| window.frame(cx))
        .unwrap();
    cx.run_until_parked();
}

/// The texts drawn in the last frame.
fn shown(cx: &mut TestAppContext, handle: AnyWindowHandle) -> Vec<String> {
    frame(cx, handle);
    cx.update_window(handle, |_, window, _| {
        texts(window)
            .into_iter()
            .map(|t| t.text().to_string())
            .collect()
    })
    .unwrap()
}

/// Whether `text` is drawn, or names an element (a dialog's title, a progress bar).
fn has(cx: &mut TestAppContext, handle: AnyWindowHandle, text: &str) -> bool {
    shown(cx, handle).iter().any(|t| t == text)
        || cx
            .update_window(handle, |_, window, _| {
                window.elements().iter().any(|e| e.label() == Some(text))
            })
            .unwrap()
}

/// Lets held requests go however the test ends, so the worker (and the Session's drop) never
/// waits on one.
struct Unhold(Arc<MockReleases>);

impl Drop for Unhold {
    fn drop(&mut self) {
        self.0.hold(false);
    }
}

/// Frames, with real time for the worker between them, until `done`, at most `n`.
fn frames_until(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    n: usize,
    done: impl Fn(&mut TestAppContext) -> bool,
) {
    for _ in 0..n {
        if done(cx) {
            return;
        }
        frame(cx, handle);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        done(cx),
        "not done after {n} frames: {:?}",
        shown(cx, handle)
    );
}

/// The launch check's delay after the first frame, on the executor's clock.
fn past_launch_delay(cx: &mut TestAppContext, handle: AnyWindowHandle) {
    cx.executor()
        .advance_clock(Duration::from_secs_f64(LAUNCH_CHECK_DELAY_SECS + 0.1));
    frame(cx, handle);
}

/// Click the control named `label`.
fn click(cx: &mut TestAppContext, handle: AnyWindowHandle, label: &str) {
    frame(cx, handle);
    cx.update_window(handle, |_, window, cx| window.click_label(label, cx))
        .unwrap();
    cx.run_until_parked();
    frame(cx, handle);
}

/// Help → Check for updates, through the menu bar's Help menu.
fn check_for_updates(cx: &mut TestAppContext, handle: AnyWindowHandle) {
    frame(cx, handle);
    let at = cx
        .update_window(handle, |_, window, _| {
            window
                .elements()
                .into_iter()
                .find(|e| {
                    e.label() == Some("Help") && format!("{:?}", e.path()).contains("menu-Help")
                })
                .expect("the Help menu")
                .bounds()
                .center()
        })
        .unwrap();
    cx.update_window(handle, |_, window, cx| {
        window.pointer_move(at, cx);
        window.pointer_down(at, cx);
        window.pointer_up(at, cx);
    })
    .unwrap();
    cx.run_until_parked();
    click(cx, handle, "Check for updates");
}

#[gpui_kit::test]
fn the_launch_check_runs_once_on_a_worker_after_the_first_frame_and_never_delays_it(
    cx: &mut TestAppContext,
) {
    let dir = folder("launch");
    let releases = published(&[release("v1.3.0")]);
    // A slow network: every request waits until released.
    releases.hold(true);
    let _unhold = Unhold(releases.clone());
    let (handle, shell) = launch(cx, &dir, &releases);
    assert!(releases.requests().is_empty());
    cx.executor()
        .advance_clock(Duration::from_secs_f64(LAUNCH_CHECK_DELAY_SECS - 1.0));
    frame(cx, handle);
    assert!(releases.requests().is_empty(), "not before the delay");
    // The frame that starts the check returns at once, though the request hangs.
    let started = std::time::Instant::now();
    past_launch_delay(cx, handle);
    assert!(started.elapsed() < Duration::from_secs(2));
    frames_until(cx, handle, 300, |_| releases.requests().len() == 1);
    assert_ne!(
        releases.request_threads()[0],
        std::thread::current().id(),
        "off the UI thread"
    );
    releases.hold(false);
    frames_until(cx, handle, 300, |cx| {
        has(cx, handle, "Open Bible Software 1.3.0 is available")
    });
    // Exactly one check this launch.
    cx.executor().advance_clock(Duration::from_secs(60));
    for _ in 0..20 {
        frame(cx, handle);
    }
    assert_eq!(releases.requests(), [MockReleases::latest_url()]);
    close(cx, handle, shell);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[gpui_kit::test]
fn with_automatic_checks_off_a_launch_makes_no_request(cx: &mut TestAppContext) {
    let dir = folder("off");
    let releases = published(&[release("v1.3.0")]);
    let (handle, shell) = launch(cx, &dir, &releases);
    cx.update(|cx| {
        shell.update(cx, |s, _| {
            s.run("updates.auto_check", &json!({ "on": false }))
                .unwrap();
        })
    });
    close(cx, handle, shell);
    let (handle, shell) = launch(cx, &dir, &releases);
    past_launch_delay(cx, handle);
    for _ in 0..20 {
        frame(cx, handle);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(releases.requests().is_empty(), "{:?}", releases.requests());
    assert!(!has(cx, handle, "Update checks"));
    assert!(!has(cx, handle, "Update available"));
    assert!(!cx.update(|cx| shell.read(cx).session().updates().auto_check()));
    close(cx, handle, shell);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[gpui_kit::test]
fn the_notice_shows_the_release_notes_and_skip_this_version_persists(cx: &mut TestAppContext) {
    let dir = folder("notice");
    let releases = published(&[release("v1.3.0")]);
    let (handle, shell) = launch(cx, &dir, &releases);
    past_launch_delay(cx, handle);
    frames_until(cx, handle, 300, |cx| has(cx, handle, "Update available"));
    for text in [
        "Open Bible Software 1.3.0 is available",
        "You have 1.2.3.",
        "What's new",
        "Search is faster.",
        "· Notes are kept when a Resource is updated",
        "· A crash on start is fixed",
    ] {
        assert!(
            has(cx, handle, text),
            "{text:?} not in {:?}",
            shown(cx, handle)
        );
    }
    let labels: Vec<String> = cx
        .update_window(handle, |_, w, _| {
            w.elements()
                .into_iter()
                .filter_map(|e| e.label().map(str::to_string))
                .collect()
        })
        .unwrap();
    for button in ["Later", "Skip this version", "Open the download page"] {
        assert!(labels.iter().any(|l| l == button), "{button} in {labels:?}");
    }
    // Not installed from an archive here: the download page instead of Update now.
    assert!(!labels.iter().any(|l| l == "Update now"));
    click(cx, handle, "Skip this version");
    assert!(!has(cx, handle, "Update available"));
    // The first launch that checks says so once.
    assert!(has(cx, handle, FIRST_RUN_NOTE), "{:?}", shown(cx, handle));
    click(cx, handle, "OK");
    assert!(!has(cx, handle, FIRST_RUN_NOTE));
    close(cx, handle, shell);

    // The next launch remembers both.
    let (handle, shell) = launch(cx, &dir, &releases);
    assert_eq!(
        cx.update(|cx| shell
            .read(cx)
            .session()
            .updates()
            .skipped()
            .map(str::to_string)),
        Some("v1.3.0".to_string())
    );
    past_launch_delay(cx, handle);
    frames_until(cx, handle, 300, |cx| {
        releases.requests().len() == 2
            && !cx.update(|cx| shell.read(cx).session().updates().is_busy())
    });
    frame(cx, handle);
    assert!(
        !has(cx, handle, "Update available"),
        "a skipped version stays quiet"
    );
    assert!(!has(cx, handle, FIRST_RUN_NOTE));
    // Help → Check for updates still shows it.
    check_for_updates(cx, handle);
    frames_until(cx, handle, 300, |cx| has(cx, handle, "Update available"));
    close(cx, handle, shell);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The notice is an egui window with no Close (#477): its heading "Update available" centred
/// in its title band across the notice's top, the band `inset::WINDOW` round the title row.
#[gpui_kit::test]
fn the_notice_heads_with_its_title_centred_in_egui_s_title_band(cx: &mut TestAppContext) {
    let dir = folder("notice-band");
    let releases = published(&[release("v1.3.0")]);
    let (handle, shell) = launch(cx, &dir, &releases);
    past_launch_delay(cx, handle);
    frames_until(cx, handle, 300, |cx| has(cx, handle, "Update available"));
    let (notice, heading, closes) = cx
        .update_window(handle, |_, window, cx| {
            window.frame(cx);
            let notice = (window.elements().into_iter())
                .find(|e| {
                    e.role() == Some(gpui_kit::Role::Dialog)
                        && e.label() == Some("Update available")
                })
                .expect("the notice")
                .bounds();
            let heading = (texts(window).into_iter())
                .find(|t| t.visible() && t.text() == "Update available")
                .expect("its heading")
                .bounds();
            let closes = (window.elements().into_iter())
                .any(|e| e.label().is_some_and(|l| l.starts_with("Close Update")));
            (notice, heading, closes)
        })
        .unwrap();
    assert!(!closes, "egui's notice has no Close");
    let centre = |b: Bounds<gpui_kit::Pixels>| f32::from(b.center().x);
    assert!(
        (centre(heading) - centre(notice)).abs() < 1.0,
        "the heading {heading:?} centred in the notice {notice:?}"
    );
    let margin = obs_ui_gpui::tokens::inset::WINDOW.1;
    assert!(
        f32::from(heading.top() - notice.top()) >= margin,
        "the heading {heading:?} inside the band's margin, from the notice's top {notice:?}"
    );
    close(cx, handle, shell);
}

#[gpui_kit::test]
fn update_now_shows_progress_then_restart_now_starts_the_new_version(cx: &mut TestAppContext) {
    if obs_engine::updates::platform_target().is_none() {
        return;
    }
    let dir = folder("install");
    installed_archive(&dir.join("app"), b"old app");
    let releases = published(&[release("v1.3.0")]);
    let (handle, shell) = launch(cx, &dir, &releases);
    let relaunched = Rc::new(RefCell::new(Vec::<PathBuf>::new()));
    let log = relaunched.clone();
    cx.update(|cx| {
        shell.update(cx, |s, _| {
            s.set_relaunch(Rc::new(move |exe: &Path| {
                log.borrow_mut().push(exe.to_path_buf());
                Ok(())
            }))
        })
    });
    past_launch_delay(cx, handle);
    let labelled = |cx: &mut TestAppContext, label: &str| {
        frame(cx, handle);
        cx.update_window(handle, |_, w, _| {
            w.elements().iter().any(|e| e.label() == Some(label))
        })
        .unwrap()
    };
    frames_until(cx, handle, 300, |cx| labelled(cx, "Update now"));
    assert!(has(cx, handle, CHECKSUM_NOTE), "{:?}", shown(cx, handle));
    // A slow download shows its progress and Cancel.
    releases.hold(true);
    let _unhold = Unhold(releases.clone());
    click(cx, handle, "Update now");
    frames_until(cx, handle, 300, |cx| {
        cx.update_window(handle, |_, w, _| {
            w.elements().iter().any(|e| {
                e.label()
                    .is_some_and(|l| l.starts_with("Downloading Open Bible Software 1.3.0…"))
            })
        })
        .unwrap()
    });
    assert!(labelled(cx, "Cancel"));
    releases.hold(false);
    frames_until(cx, handle, 600, |cx| has(cx, handle, "Update installed"));
    assert!(has(cx, handle, "Open Bible Software 1.3.0 is installed"));
    assert!(
        shown(cx, handle)
            .iter()
            .any(|t| t.contains("a backup of your data was taken first")),
        "{:?}",
        shown(cx, handle)
    );
    let exe = dir.join("app").join(app_exe_name());
    assert_eq!(std::fs::read(&exe).unwrap(), b"new app");
    click(cx, handle, "Restart now");
    assert_eq!(*relaunched.borrow(), [exe]);
    close(cx, handle, shell);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[gpui_kit::test]
fn offline_and_rate_limited_checks_say_so_and_offer_the_download_page(cx: &mut TestAppContext) {
    let dir = folder("offline");
    let releases = published(&[release("v1.3.0")]);
    releases.fail(
        &MockReleases::latest_url(),
        FetchError::Network("failed to lookup address information".into()),
    );
    let (handle, shell) = launch(cx, &dir, &releases);
    cx.update(|cx| {
        shell.update(cx, |s, _| {
            s.run("updates.auto_check", &json!({ "on": false }))
                .unwrap();
        })
    });
    check_for_updates(cx, handle);
    frames_until(cx, handle, 300, |cx| {
        has(cx, handle, "Could not check for updates")
    });
    assert!(
        has(
            cx,
            handle,
            "Could not reach GitHub. Check your internet connection and try again."
        ),
        "{:?}",
        shown(cx, handle)
    );
    click(cx, handle, "Open the download page");
    assert_eq!(cx.opened_url(), Some(MockReleases::source().page));

    releases.fail(&MockReleases::latest_url(), FetchError::RateLimited);
    click(cx, handle, "Try again");
    frames_until(cx, handle, 300, |cx| {
        shown(cx, handle)
            .iter()
            .any(|t| t.starts_with("GitHub is limiting"))
    });
    click(cx, handle, "Close");
    assert!(!has(cx, handle, "Could not check for updates"));
    close(cx, handle, shell);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[gpui_kit::test]
fn check_for_updates_during_the_launch_check_shows_its_failure_not_a_spinner(
    cx: &mut TestAppContext,
) {
    let dir = folder("launch-then-manual");
    let releases = published(&[release("v1.3.0")]);
    releases.hold(true);
    let _unhold = Unhold(releases.clone());
    let (handle, shell) = launch(cx, &dir, &releases);
    past_launch_delay(cx, handle);
    frames_until(cx, handle, 300, |_| releases.requests().len() == 1);
    check_for_updates(cx, handle);
    frames_until(cx, handle, 60, |cx| {
        has(cx, handle, "Checking for updates…")
    });
    releases.fail(
        &MockReleases::latest_url(),
        FetchError::Network("failed to lookup address information".into()),
    );
    releases.hold(false);
    frames_until(cx, handle, 300, |cx| {
        has(cx, handle, "Could not check for updates")
    });
    assert!(has(
        cx,
        handle,
        "Could not reach GitHub. Check your internet connection and try again."
    ));
    assert!(!has(cx, handle, "Checking for updates…"));
    assert_eq!(releases.requests(), [MockReleases::latest_url()]);
    close(cx, handle, shell);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[cfg(unix)]
#[gpui_kit::test]
fn an_install_folder_without_write_permission_offers_only_the_download_page(
    cx: &mut TestAppContext,
) {
    use std::os::unix::fs::PermissionsExt;
    if obs_engine::updates::platform_target().is_none() {
        return;
    }
    let dir = folder("read-only");
    installed_archive(&dir.join("app"), b"old app");
    let releases = published(&[release("v1.3.0")]);
    /// Gives the folder its permissions back however the test ends.
    struct Writable(PathBuf);
    impl Drop for Writable {
        fn drop(&mut self) {
            let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o755));
        }
    }
    let restore = Writable(dir.join("app"));
    std::fs::set_permissions(dir.join("app"), std::fs::Permissions::from_mode(0o555)).unwrap();
    // Root may write anywhere; then there is nothing to test.
    let writable = std::fs::write(dir.join("app/probe"), b"").is_ok();
    let (handle, shell) = launch(cx, &dir, &releases);
    check_for_updates(cx, handle);
    frames_until(cx, handle, 300, |cx| has(cx, handle, "Update available"));
    if !writable {
        assert!(
            shown(cx, handle)
                .iter()
                .any(|t| t.contains("you do not have permission")),
            "{:?}",
            shown(cx, handle)
        );
        let update_now = cx
            .update_window(handle, |_, w, _| {
                w.elements().iter().any(|e| e.label() == Some("Update now"))
            })
            .unwrap();
        assert!(!update_now);
        click(cx, handle, "Open the download page");
        assert_eq!(
            cx.opened_url(),
            Some(format!(
                "{}/releases/tag/v1.3.0",
                obs_engine::testing::MOCK_UPDATE_BASE
            ))
        );
    }
    close(cx, handle, shell);
    drop(restore);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn restart_now_drops_this_runs_automation_and_hands_on_only_the_relaunch_settings() {
    use std::ffi::OsString;
    let vars = [
        ("OBS_SCRIPT", "30 help.check_for_updates"),
        ("OBS_STEPS", r#"[{"click":"Update now"}]"#),
        ("OBS_RELAUNCH_STEPS", r#"[{"shot":"restarted.ppm"}]"#),
        ("OBS_RELAUNCH_SCRIPT", "20 help.about"),
        ("OBS_USER_DB", "/tmp/user.db"),
    ]
    .map(|(k, v)| (OsString::from(k), OsString::from(v)));
    let (remove, set) = relaunch_env(vars);
    for name in AUTOMATION_VARS {
        assert!(remove.contains(&OsString::from(name)), "{name}");
    }
    assert!(remove.contains(&OsString::from("OBS_RELAUNCH_STEPS")));
    assert!(!remove.contains(&OsString::from("OBS_USER_DB")));
    assert_eq!(
        set,
        [
            (
                "OBS_STEPS".to_string(),
                OsString::from(r#"[{"shot":"restarted.ppm"}]"#)
            ),
            ("OBS_SCRIPT".to_string(), OsString::from("20 help.about")),
        ]
    );
}

/// As egui draws it (its Shell's `overlays`, in the main viewport only): the Update notice
/// shows in the main window with a floating window open, never in the floating one.
#[gpui_kit::test]
fn the_notice_shows_in_the_main_window_with_a_floating_window_open(cx: &mut TestAppContext) {
    let dir = folder("notice-floating");
    let releases = published(&[release("v1.3.0")]);
    let (handle, shell) = launch(cx, &dir, &releases);
    let library = cx.update(|cx| {
        shell.update(cx, |s, cx| {
            cx.notify();
            s.run("library.open", &json!({}))
        })
    });
    let library = library
        .and_then(|v| v["tab"].as_u64())
        .expect("the Library opens");
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            s.run("tab.float", &json!({ "tab": library }))
                .expect("the Library floats");
            cx.notify();
        })
    });
    frame(cx, handle);
    let fh = cx
        .update(|cx| {
            let s = shell.read(cx);
            s.floating_windows()
                .first()
                .and_then(|w| s.floating_window(*w))
        })
        .expect("the floating window is open");
    past_launch_delay(cx, handle);
    frames_until(cx, handle, 300, |cx| has(cx, handle, "Update available"));
    frame(cx, fh);
    assert!(!has(cx, fh, "Update available"), "{:?}", shown(cx, fh));
    let _ = cx.update_window(fh, |_, window, _| window.remove_window());
    close(cx, handle, shell);
    std::fs::remove_dir_all(&dir).unwrap();
}
