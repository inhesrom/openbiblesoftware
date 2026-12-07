//! Time Text size shortcuts through the Shell, until all three panes paint the new size.

use gpui_kit::{
    Entity, InputEvent as _, KeyDownEvent, KeyUpEvent, Keystroke, ScrollDelta, ScrollEvent,
    TouchPhase, point, px,
};
use obs_engine::{TabId, appearance::TEXT_SIZE_STEP};
use obs_reading::bench::BenchConfig;
use obs_ui_egui::bench::{text_size_bench_bibles, text_size_bench_resources};
use obs_ui_gpui::reading::ReadingPane;
use serde_json::json;
use std::time::Instant;

use super::{Driver, SETTLE_LIMIT, Samples};

const HELD_STEPS: usize = 10;

struct ReadingWorkload<'a> {
    driver: Driver<'a>,
    leader: TabId,
    panes: Vec<Entity<ReadingPane>>,
}

fn open_reading_workload<'a>(
    cfg: &'a BenchConfig,
    name: &str,
    resources: &[obs_model::Resource],
    splits: [&str; 2],
) -> Result<ReadingWorkload<'a>, String> {
    let mut driver = Driver::new(cfg, name, resources)?;
    let leader = driver
        .cx
        .update(|cx| {
            driver
                .shell
                .read(cx)
                .session()
                .workspace
                .tabs()
                .find(|t| t.kind.resource_id() == Some("bench-a"))
                .map(|t| t.id)
        })
        .ok_or("no preferred Bible Tab")?;
    let mut tabs = vec![leader];
    for id in splits {
        let tab = driver.command("resource.open", &json!({"id": id, "split": true}))?["tab"]
            .as_u64()
            .map(TabId)
            .ok_or_else(|| format!("{id} did not open"))?;
        tabs.push(tab);
        driver.frame(None, None, |_| Ok(()))?;
    }
    for tab in tabs.iter().copied() {
        driver.command("tab.go", &json!({"tab": tab.0, "text": "Ps 119:105"}))?;
    }
    driver.frame(None, None, |_| Ok(()))?;
    let panes = driver.cx.update(|cx| {
        let shell = driver.shell.read(cx);
        tabs.iter()
            .map(|&tab| {
                shell
                    .pane(tab)
                    .cloned()
                    .ok_or_else(|| format!("no reading pane for Tab {tab:?}"))
            })
            .collect::<Result<Vec<_>, _>>()
    })?;
    if panes
        .iter()
        .enumerate()
        .any(|(i, pane)| panes[..i].contains(pane))
    {
        return Err("text-size workload needs three distinct reading panes".into());
    }
    for pane in &panes {
        driver
            .cx
            .update(|cx| pane.update(cx, |pane, _| pane.observe_body_size()));
    }
    driver
        .cx
        .update_window(driver.window, |_, window, cx| {
            let focus = panes[0].read(cx).focus_handle().clone();
            window.focus(&focus, cx);
        })
        .map_err(|e| e.to_string())?;
    Ok(ReadingWorkload {
        driver,
        leader,
        panes,
    })
}

pub(crate) fn run(cfg: &BenchConfig) -> Result<Samples, String> {
    let resources = text_size_bench_resources()?;
    let ReadingWorkload {
        mut driver,
        leader,
        panes,
    } = open_reading_workload(
        cfg,
        "text-size",
        &resources,
        ["bench-b", "bench-commentary"],
    )?;
    let start = Instant::now();
    let initial = text_size(&mut driver);
    driver.wait_for("all three panes to paint at initial Text size", |d| {
        painted_at_sizes(d, &panes, [initial; 3], start)
    })?;

    shortcuts(
        &mut driver,
        leader,
        |d, target, started| painted_at_sizes(d, &panes, [target; 3], started),
        |d, samples, steps| scroll(d, leader, &panes[0], samples, steps),
    )
}

fn shortcuts(
    driver: &mut Driver<'_>,
    leader: TabId,
    ready: impl Fn(&mut Driver<'_>, f32, Instant) -> bool,
    wheel: impl Fn(&mut Driver<'_>, &mut Samples, usize) -> Result<(), String>,
) -> Result<Samples, String> {
    let mut samples = Samples::default();
    let scroll_steps = driver.config.tool_frames / 4;
    wheel(driver, &mut samples, scroll_steps)?;
    for step in 0..driver.config.tool_steps {
        let larger = step % 2 == 0;
        let key = size_key(driver, larger)?;
        let target = text_size(driver)
            + if larger {
                TEXT_SIZE_STEP
            } else {
                -TEXT_SIZE_STEP
            };
        let started = Instant::now();
        driver.sample(
            leader,
            &mut samples,
            None,
            |d| send_press(d, &key, false, true),
            true,
        )?;
        settle_when(driver, leader, &mut samples, started, |d| {
            (text_size(d) - target).abs() < 0.001 && ready(d, target, started)
        })?;
        wheel(driver, &mut samples, scroll_steps)?;
    }
    // Match egui's ten steps: key-repeat every second frame. Time the final step.
    let key = size_key(driver, true)?;
    let target = text_size(driver) + HELD_STEPS as f32 * TEXT_SIZE_STEP;
    for step in 0..HELD_STEPS - 1 {
        driver.sample(
            leader,
            &mut samples,
            None,
            |d| send_press(d, &key, step != 0, false),
            true,
        )?;
        driver.sample(leader, &mut samples, None, |_| Ok(()), true)?;
    }
    let started = Instant::now();
    driver.sample(
        leader,
        &mut samples,
        None,
        |d| send_press(d, &key, true, true),
        true,
    )?;
    settle_when(driver, leader, &mut samples, started, |d| {
        (text_size(d) - target).abs() < 0.001 && ready(d, target, started)
    })?;
    wheel(driver, &mut samples, scroll_steps)?;
    Ok(samples)
}

/// Resize whole-Bible Search and a Psalm 119 Text Comparison through the same shortcuts.
pub(crate) fn run_tools(cfg: &BenchConfig) -> Result<Samples, String> {
    let resources = text_size_bench_bibles()?;
    let ids = ["bench-a", "bench-b"];
    let mut driver = Driver::new(cfg, "text-size-tools", &resources)?;
    let cache = driver._fixture.0.join("search-cache");
    driver.cx.update(|cx| {
        driver.shell.update(cx, |s, _| {
            s.session_mut().set_search_cache_dir(cache);
            s.session_mut().refresh_search_indexes();
        });
    });
    driver.wait_for("both whole-Bible Search indexes", |d| {
        d.cx.update(|cx| {
            let search = &d.shell.read(cx).session().search;
            !search.is_building() && ids.iter().all(|id| search.is_ready(id))
        })
    })?;
    let search_tab = driver.command(
        "search.run",
        &json!({
            "text": "LORD", "bibles": ids.join(","), "scope": "Whole Bible", "split": true,
        }),
    )?["tab"]
        .as_u64()
        .map(TabId)
        .ok_or("no Search Tab")?;
    driver.wait_for("whole-Bible Search results", |d| {
        d.cx.update(|cx| {
            let session = d.shell.read(cx).session();
            !session.bible_search_running()
                && session
                    .search_tab(search_tab)
                    .and_then(|search| search.all_results())
                    .is_some_and(|r| !r.rows.is_empty())
        })
    })?;
    let comparison_tab = driver.command(
        "tool.text_comparison",
        &json!({
            "passage": "Ps 119:105", "split": true,
        }),
    )?["tab"]
        .as_u64()
        .map(TabId)
        .ok_or("no Text Comparison Tab")?;
    driver.frame(None, None, |_| Ok(()))?;
    let (search, comparison) = driver.cx.update(|cx| {
        let shell = driver.shell.read(cx);
        Ok::<_, String>((
            shell
                .search_tool(search_tab)
                .cloned()
                .ok_or("no Search results view")?,
            shell
                .comparison(comparison_tab)
                .cloned()
                .ok_or("no Text Comparison view")?,
        ))
    })?;
    driver.cx.update(|cx| {
        search.update(cx, |s, _| s.list.bench_text_paint.enable());
        comparison.update(cx, |p, _| p.bench_text_paint.enable());
    });
    driver
        .cx
        .update_window(driver.window, |_, window, cx| {
            let focus = comparison.read(cx).focus_handle().clone();
            window.focus(&focus, cx);
        })
        .map_err(|e| e.to_string())?;
    let ready = |d: &mut Driver<'_>, target: f32, start: Instant| {
        d.cx.update(|cx| {
            [
                search.read(cx).list.bench_text_paint.last(),
                comparison.read(cx).bench_text_paint.last(),
            ]
            .into_iter()
            .all(|sample| {
                sample.is_some_and(|(size, at)| (size - target).abs() < 0.001 && at >= start)
            })
        })
    };
    let start = Instant::now();
    let initial = text_size(&mut driver);
    driver.wait_for(
        "Search and Text Comparison to paint their initial Text size",
        |d| ready(d, initial, start),
    )?;
    shortcuts(&mut driver, comparison_tab, ready, |d, samples, steps| {
        let (at, before) = d.cx.update(|cx| {
            let pane = comparison.read(cx);
            (pane.bounds().center(), pane.view().anchor())
        });
        scroll_frames(d, comparison_tab, at, samples, steps)?;
        let after = d.cx.update(|cx| comparison.read(cx).view().anchor());
        if steps > 0 && before == after {
            return Err("Text size workload wheel did not move Text Comparison".into());
        }
        Ok(())
    })
}

/// Match egui's slider-command workload without including menu chrome in timing.
pub(crate) fn run_resource(cfg: &BenchConfig) -> Result<Samples, String> {
    let resources = text_size_bench_bibles()?;
    let ReadingWorkload {
        mut driver,
        leader,
        panes,
    } = open_reading_workload(
        cfg,
        "resource-text-size",
        &resources,
        ["bench-a", "bench-b"],
    )?;
    let own = |d: &mut Driver<'_>| {
        d.cx.update(|cx| d.shell.read(cx).session().text_size_of("bench-a"))
    };
    let global = text_size(&mut driver);
    let initial = own(&mut driver);
    let start = Instant::now();
    driver.wait_for("both copies of the Bible and its neighbour to paint", |d| {
        painted_at_sizes(d, &panes, [initial, initial, global], start)
    })?;
    let slide = |d: &mut Driver<'_>, target: f32| {
        d.command(
            "view.resource_text_size",
            &json!({"resource": "bench-a", "value": target as i64}),
        )?;
        Ok(())
    };
    let mut samples = Samples::default();
    let scroll_steps = cfg.tool_frames / 4;
    scroll(&mut driver, leader, &panes[0], &mut samples, scroll_steps)?;
    for step in 0..cfg.tool_steps {
        let target = own(&mut driver)
            + if step % 2 == 0 {
                TEXT_SIZE_STEP
            } else {
                -TEXT_SIZE_STEP
            };
        let started = Instant::now();
        driver.sample(leader, &mut samples, None, |d| slide(d, target), true)?;
        settle(
            &mut driver,
            leader,
            &panes,
            &mut samples,
            [target, target, global],
            started,
            own,
        )?;
        scroll(&mut driver, leader, &panes[0], &mut samples, scroll_steps)?;
    }
    let before = own(&mut driver);
    for step in 1..HELD_STEPS {
        driver.sample(
            leader,
            &mut samples,
            None,
            |d| slide(d, before + step as f32 * TEXT_SIZE_STEP),
            true,
        )?;
    }
    let target = before + HELD_STEPS as f32 * TEXT_SIZE_STEP;
    let started = Instant::now();
    driver.sample(leader, &mut samples, None, |d| slide(d, target), true)?;
    settle(
        &mut driver,
        leader,
        &panes,
        &mut samples,
        [target, target, global],
        started,
        own,
    )?;
    scroll(&mut driver, leader, &panes[0], &mut samples, scroll_steps)?;
    if (text_size(&mut driver) - global).abs() >= 0.001 {
        return Err("the Resource Text size slider changed global Text size".into());
    }
    Ok(samples)
}

fn text_size(driver: &mut Driver<'_>) -> f32 {
    driver
        .cx
        .update(|cx| driver.shell.read(cx).session().text.size)
}

fn painted_at_sizes(
    driver: &mut Driver<'_>,
    panes: &[Entity<ReadingPane>],
    targets: [f32; 3],
    started: Instant,
) -> bool {
    driver.cx.update(|cx| {
        panes.iter().zip(targets).all(|(p, target)| {
            p.read(cx)
                .last_body_paint()
                .is_some_and(|(size, when)| (size - target).abs() < 0.001 && when >= started)
        })
    })
}

fn settle(
    driver: &mut Driver<'_>,
    tab: TabId,
    panes: &[Entity<ReadingPane>],
    samples: &mut Samples,
    targets: [f32; 3],
    started: Instant,
    setting: impl Fn(&mut Driver<'_>) -> f32,
) -> Result<(), String> {
    settle_when(driver, tab, samples, started, |d| {
        (setting(d) - targets[0]).abs() < 0.001 && painted_at_sizes(d, panes, targets, started)
    })
    .map_err(|error| {
        let setting = setting(driver);
        let painted = driver.cx.update(|cx| {
            panes
                .iter()
                .map(|pane| pane.read(cx).last_body_paint().map(|(size, _)| size))
                .collect::<Vec<_>>()
        });
        format!("{error}: expected {targets:?}, setting {setting}, pane glyph sizes {painted:?}")
    })
}

fn settle_when(
    driver: &mut Driver<'_>,
    tab: TabId,
    samples: &mut Samples,
    started: Instant,
    mut ready: impl FnMut(&mut Driver<'_>) -> bool,
) -> Result<(), String> {
    for waited in 0..=SETTLE_LIMIT {
        if ready(driver) {
            samples
                .action_ms
                .push(driver.painted_at.duration_since(started).as_secs_f64() * 1000.0);
            samples.settle.push(waited);
            return Ok(());
        }
        if waited < SETTLE_LIMIT {
            driver.sample(tab, samples, None, |_| Ok(()), true)?;
        }
    }
    Err("Text size change did not paint in every target pane".into())
}

fn size_key(driver: &mut Driver<'_>, larger: bool) -> Result<Keystroke, String> {
    driver.cx.update(|cx| {
        let key = if larger { "secondary-=" } else { "secondary--" };
        Keystroke::parse_with_os(key, cx.platform_info().os).map_err(|e| e.to_string())
    })
}

fn send_press(
    driver: &mut Driver<'_>,
    key: &Keystroke,
    is_held: bool,
    release: bool,
) -> Result<(), String> {
    driver
        .cx
        .update_window(driver.window, |_, window, cx| {
            window.dispatch_event(
                KeyDownEvent {
                    keystroke: key.clone(),
                    is_held,
                    prefer_character_input: false,
                }
                .to_platform_input(),
                cx,
            );
            if release {
                window.dispatch_event(
                    KeyUpEvent {
                        keystroke: key.clone(),
                    }
                    .to_platform_input(),
                    cx,
                );
            }
        })
        .map_err(|e| e.to_string())
}

fn scroll(
    driver: &mut Driver<'_>,
    tab: TabId,
    pane: &Entity<ReadingPane>,
    samples: &mut Samples,
    steps: usize,
) -> Result<(), String> {
    let (at, before) = driver
        .cx
        .update(|cx| pane.update(cx, |p, _| (p.bounds().center(), p.view_mut().position().0)));
    scroll_frames(driver, tab, at, samples, steps)?;
    let after = driver
        .cx
        .update(|cx| pane.update(cx, |p, _| p.view_mut().position().0));
    if steps != 0 && before == after {
        return Err("Text size workload wheel did not move the preferred Bible".into());
    }
    Ok(())
}

fn scroll_frames(
    driver: &mut Driver<'_>,
    tab: TabId,
    at: gpui_kit::Point<gpui_kit::Pixels>,
    samples: &mut Samples,
    steps: usize,
) -> Result<(), String> {
    for _ in 0..steps {
        let event = ScrollEvent {
            position: at,
            delta: ScrollDelta::Pixels(point(px(0.0), px(-40.0))),
            touch_phase: TouchPhase::Moved,
            ..Default::default()
        };
        driver.sample(
            tab,
            samples,
            Some(event.to_platform_input()),
            |_| Ok(()),
            false,
        )?;
    }
    Ok(())
}
