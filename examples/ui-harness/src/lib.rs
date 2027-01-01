//! See Cargo.toml. Everything the panels send is recorded in
//! `window.__harness` for a test to read.

use std::cell::RefCell;
use std::rc::Rc;

use awsm_renderer_settings::{
    AaMode, Advice, AdviceKind, AutoTuneHooks, Drawing, GpuInfo, GraphicsHooks, GraphicsPanel,
    SettingsConfig, SettingsHooks, SettingsOptions, SettingsPanel, SettingsStore, SettingsToPage,
    SettingsToWorker, SettingsUi, TuneSummary,
};
use awsm_renderer_stats::{
    FrameInput, SectionSpec, StatRow, StatsCollector, StatsConfig, StatsHooks, StatsPanel,
    StatsToPage,
};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

fn record(kind: &str, detail: JsValue) {
    let window = web_sys::window().unwrap();
    let log = js_sys::Reflect::get(&window, &"__harness".into()).unwrap();
    let log: js_sys::Array = if log.is_undefined() {
        let array = js_sys::Array::new();
        let _ = js_sys::Reflect::set(&window, &"__harness".into(), &array);
        array
    } else {
        log.unchecked_into()
    };
    let entry = js_sys::Array::of2(&kind.into(), &detail);
    log.push(&entry);
}

thread_local! {
    static SETTINGS: RefCell<Option<SettingsPanel>> = const { RefCell::new(None) };
    static GRAPHICS: RefCell<Option<GraphicsPanel>> = const { RefCell::new(None) };
}

#[wasm_bindgen(start)]
pub fn start() {
    let document = web_sys::window().unwrap().document().unwrap();
    let by_id = |id: &str| document.get_element_by_id(id).unwrap();
    let canvas: web_sys::HtmlCanvasElement = by_id("view").unchecked_into();
    let ui = by_id("ui");

    let store = SettingsStore::new("kit_harness_");
    if store.reset_if_asked() {
        record("log", "?reset".into());
    }
    let drawing = Drawing::of_page(&store, false);
    let config = drawing.settings(SettingsConfig::default());
    let options = SettingsOptions::new(&config, Some(GpuInfo::default()));
    // The worker's part is `window.harnessRenderer(message)`, in index.html.
    let graphics = GraphicsPanel::new(
        &ui,
        store.clone(),
        "Harness",
        drawing,
        GraphicsHooks {
            post: Box::new(|message| {
                record("to-worker", message.clone());
                let window = web_sys::window().unwrap();
                let worker = js_sys::Reflect::get(&window, &"harnessRenderer".into()).unwrap();
                let worker: js_sys::Function = worker.unchecked_into();
                let _ = worker.call1(&JsValue::NULL, message);
            }),
            freeze: Some(Box::new(|on| record("freeze", on.into()))),
        },
    );
    let settings = SettingsPanel::new(
        &ui,
        &canvas,
        store,
        &options,
        SettingsUi::default(),
        |line| record("log", line.into()),
    );
    let (w, h) = settings.backing();
    record("init", format!("{w}x{h} {}", settings.aa().id()).into());
    let row = document.create_element("div").unwrap();
    row.set_class_name("settings-row harness-extra");
    row.set_text_content(Some("an app row"));
    graphics.started(&settings);
    let (to_resize, to_mode) = (graphics.clone(), graphics.clone());
    settings.start(
        &canvas,
        SettingsHooks {
            on_resize: Box::new(move |width, height| {
                record("resize", format!("{width}x{height}").into());
                to_resize.post(&SettingsToWorker::Resize { width, height });
            }),
            on_anti_alias: Box::new(move |mode| {
                record("anti-alias", mode.id().into());
                to_mode.post(&SettingsToWorker::AntiAlias { mode });
            }),
            open_button: Some(by_id("settings-btn")),
            extra_rows: vec![graphics.settings_row(), row],
        },
    );
    // The auto-tuner with no hooks of the app's: its banner speaks (0.1.9).
    settings.auto_tune(AutoTuneHooks {
        post_taa_scale: Box::new(|scale| record("taa-scale", scale.into())),
        log: Some(Box::new(|line| record("tune", line.into()))),
        on_advice: None,
        on_struggling: None,
    });
    settings.tune_ready();
    SETTINGS.with_borrow_mut(|s| *s = Some(settings));
    GRAPHICS.with_borrow_mut(|g| *g = Some(graphics));

    // The stats: a collector here, fed fake 60 Hz frames.
    let collector = Rc::new(RefCell::new(StatsCollector::new(StatsConfig {
        phases: vec!["read".into(), "render (encode + submit)".into()],
        render_phase: Some(1),
        sections: vec![SectionSpec::new("app", "app (harness)", Some("sim"))],
        ..StatsConfig::default()
    })));
    let posted = collector.clone();
    let panel = StatsPanel::mount(
        "kit_harness_",
        &by_id("stats").unchecked_into(),
        Some(&by_id("stats-btn").unchecked_into()),
        StatsHooks {
            post: Box::new(move |message| {
                record("post", message.to_js().unwrap_or(JsValue::NULL));
                match posted.try_borrow_mut() {
                    Ok(mut collector) => collector.handle(message.clone()),
                    Err(_) => record("reentrant-post", JsValue::NULL),
                }
            }),
            on_help: Some(Box::new(|| record("help", JsValue::NULL))),
            page_part: "harness frame".into(),
            app_sections: None,
            // A page-side row under the app's group, as the C family adds.
            section_rows: Some(Box::new(|id, _| {
                if id == "app" {
                    vec![StatRow::new("page row", "3 balls")]
                } else {
                    Vec::new()
                }
            })),
            shown: None,
        },
    );
    let frames = Rc::new(RefCell::new(0u32));
    type FrameLoop = Rc<RefCell<Option<Closure<dyn FnMut(f64)>>>>;
    let tick: FrameLoop = Rc::new(RefCell::new(None));
    let again = tick.clone();
    *tick.borrow_mut() = Some(Closure::new(move |t: f64| {
        // The collector is released before the panel sees a report: the
        // panel's `post` hook reaches the same collector.
        let report = {
            let mut stats = collector.borrow_mut();
            let mut n = frames.borrow_mut();
            *n += 1;
            let ready = (*n == 3).then(|| stats.mark_ready());
            stats.begin_frame(t);
            stats.lap(0, t + 0.2);
            stats.lap(1, t + 0.7);
            ready.or_else(|| {
                stats.end_frame(FrameInput::new(t, 0.9), &()).map(|window| {
                    let section = SectionSpec::new("app", "app (harness)", Some("sim"))
                        .group()
                        .headline("12 µs / step")
                        .budget_ms(Some(0.1))
                        .row(StatRow::new("steps", "120 steps/s"))
                        .row(window.late.row("late frames"));
                    stats.report(&window, vec![section])
                })
            })
        };
        if let Some(report) = report {
            panel.handle(&StatsToPage::Stats(report));
        }
        panel.page_frame(0.05, None, true);
        if let Some(callback) = again.borrow().as_ref() {
            let _ = web_sys::window()
                .unwrap()
                .request_animation_frame(callback.as_ref().unchecked_ref());
        }
    }));
    let first = tick.borrow();
    if let Some(callback) = first.as_ref() {
        let _ = web_sys::window()
            .unwrap()
            .request_animation_frame(callback.as_ref().unchecked_ref());
    }
}

/// A message of the worker's for Advanced graphics, from index.html.
#[wasm_bindgen]
pub fn graphics(message: &JsValue) -> bool {
    GRAPHICS.with_borrow(|g| g.as_ref().unwrap().handle_js(message))
}

/// The scene is on screen, for Advanced graphics.
#[wasm_bindgen]
pub fn graphics_ready() {
    GRAPHICS.with_borrow(|g| g.as_ref().unwrap().ready());
}

/// What a worker would send around a mode change; the test drives it.
#[wasm_bindgen]
pub fn compile(mode: &str, phase: &str) {
    let mode = AaMode::from_id(mode).unwrap_or(AaMode::Msaa);
    let message = match phase {
        "start" => SettingsToPage::AaCompileStart {
            mode,
            label: mode.label().into(),
            compiles: true,
        },
        "progress" => SettingsToPage::AaCompileProgress {
            message: "Compiling pipelines (3 remaining)".into(),
        },
        "fallback" => SettingsToPage::AaCompileDone {
            ok: false,
            error: Some("test".into()),
            mode: AaMode::Msaa,
            taa_fallback: Some("a test fallback".into()),
        },
        _ => SettingsToPage::AaCompileDone {
            ok: true,
            error: None,
            mode,
            taa_fallback: None,
        },
    };
    SETTINGS.with_borrow(|s| s.as_ref().unwrap().handle(&message));
}

/// The scene is on screen (the notice, on a touch device).
#[wasm_bindgen]
pub fn ready() {
    SETTINGS.with_borrow(|s| s.as_ref().unwrap().ready());
}

/// The auto-tuner's banner now: `"slow"` (a user's 140%, about 110% fits)
/// or anything else (struggling). Once a session (`sessionStorage.clear()`
/// to see it again).
#[wasm_bindgen]
pub fn banner(kind: &str) {
    let advice = (kind == "slow").then_some(Advice {
        kind: AdviceKind::Slow,
        scale: 1.4,
        suggested: 1.1,
    });
    SETTINGS.with_borrow(|s| s.as_ref().unwrap().show_tune_banner(advice));
}

/// A stats report's figures for the auto-tuner (`may_raise`: `undefined`
/// for the input-idle default).
#[wasm_bindgen]
pub fn tune(gpu_ms: f64, fps: f64, may_raise: Option<bool>) {
    let summary = TuneSummary {
        gpu_ms: Some(gpu_ms),
        fps: Some(fps),
        refresh_ms: Some(1000.0 / 60.0),
    };
    SETTINGS.with_borrow(|s| s.as_ref().unwrap().tune_in(summary, may_raise, None));
}
