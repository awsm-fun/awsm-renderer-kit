//! The web-sys settings panel: the Settings modal (resolution slider,
//! anti-aliasing menu, the app's own rows), the reduced-quality notice and
//! the "compiling pipelines" overlay. No framework. The twin of
//! `js/settings.js`'s `Settings`: the same DOM (ids `settings`, `res-label`,
//! `res-slider`, `aa-select`, `quality-notice`, `aa-compile`,
//! `aa-compile-line`; classes `settings-overlay`, `settings-modal`,
//! `settings-row`, `settings-label`, `settings-auto`, `res-slider`,
//! `settings-select`, `settings-hint`, `notice-text`, `notice-ok`,
//! `compile-overlay`), so one stylesheet serves both families.
//!
//! The app owns where the panel lives (`container`), the button that opens
//! it, and the CSS.
//!
//! **The auto-tuner** ([`SettingsPanel::auto_tune`], 0.1.8) runs on the
//! panel: the app feeds it the stats reports ([`SettingsPanel::tune`],
//! [`SettingsPanel::tune_in`]) and forwards its `taa-scale` messages to the
//! render worker; the panel tells it about resizes, slider moves, mode
//! changes and the Auto button itself. The policy is
//! [`crate::TunePolicy`]'s. Without the app's `on_struggling` / `on_advice`
//! the panel shows a banner ([`crate::TuneBannerUi`], 0.1.9; the twin of
//! `js/tune-banner.js`: `.tune-banner`, `.tune-banner-text`,
//! `.tune-banner-actions`, `.tune-banner-action`, `.tune-banner-dismiss`).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use awsm_renderer_kit_web::coarse_pointer;
use awsm_renderer_kit_web::dom::{
    append, attr, el, el_text, on, on_with_capture, set_shown, Modal, ModalOptions,
};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{
    AddEventListenerOptions, Element, Gamepad, GamepadButton, HtmlButtonElement, HtmlCanvasElement,
    HtmlElement, HtmlInputElement, HtmlSelectElement, KeyboardEvent,
};

use crate::banner::{TUNE_BANNER_CSS, TUNE_BANNER_SESSION_KEY, TUNE_BANNER_STYLE_ID};
use crate::store::{observe_canvas, CanvasSize};
use crate::{
    show_quality_notice, AaMode, AaSource, Advice, AdviceKind, DeviceClass, GpuInfo,
    ResolutionPolicy, ResolutionState, SettingsConfig, SettingsOptions, SettingsStore,
    SettingsToPage, Struggle, TuneBannerUi, TuneContext, TuneOutcome, TunePolicy, TuneSummary,
    TuneView,
};
use awsm_renderer_kit_web::now_ms;

/// The words and DOM knobs. `Default` is what the templates shipped.
#[derive(Clone, Debug)]
pub struct SettingsUi {
    pub title: String,
    /// The line under the controls (`None`: no line).
    pub hint: Option<String>,
    /// The class of the × buttons (`about-close` in the C family and the
    /// Rust v1 projects, `settings-close` in v2).
    pub close_class: String,
    pub notice_title: String,
    pub notice_text: String,
    pub compile_title: String,
    pub compile_text: String,
    /// `false`: no anti-aliasing menu (an app with a fixed mode).
    pub show_aa: bool,
    /// Escape that closes the modal or the notice stops there (a game that
    /// pauses on Escape).
    pub escape_stops: bool,
}

impl Default for SettingsUi {
    fn default() -> Self {
        Self {
            title: "Settings".into(),
            hint: Some("Adjust these settings if your framerate is low.".into()),
            close_class: "about-close".into(),
            notice_title: "Display Quality Reduced".into(),
            notice_text: "Display quality was reduced to keep the frame rate up on touch \
                          devices. You can adjust the resolution and anti-aliasing any time \
                          in Settings (bottom right)."
                .into(),
            compile_title: "Compiling Pipelines".into(),
            compile_text: "Rebuilding the render pipelines for the new anti-aliasing \
                           settings. The first switch in each direction compiles shaders; \
                           after that it's cached and instant."
                .into(),
            show_aa: true,
            escape_stops: false,
        }
    }
}

/// Where the panel's changes go.
pub struct SettingsHooks {
    /// Every new backing-store size (device pixels): post `resize`.
    pub on_resize: Box<dyn FnMut(u32, u32)>,
    /// Every mode the user picks: post `anti-alias`.
    pub on_anti_alias: Box<dyn FnMut(AaMode)>,
    /// An element that opens the modal on click.
    pub open_button: Option<Element>,
    /// The app's own rows (audio, a stats toggle, game options), inserted
    /// after the anti-aliasing row.
    pub extra_rows: Vec<Element>,
}

/// A log line sink.
pub type LogLine = Box<dyn Fn(&str)>;

/// Where the auto-tuner's moves go ([`SettingsPanel::auto_tune`]). Canvas
/// moves need nothing: they come out of `SettingsHooks::on_resize` like any
/// other size.
pub struct AutoTuneHooks {
    /// Post `SettingsToWorker::TaaScale { scale }` to the render worker
    /// (which applies it with `apply_taa_scale`).
    pub post_taa_scale: Box<dyn FnMut(f32)>,
    /// A line for the console or a log (`auto-tune: resolution 140%`).
    pub log: Option<LogLine>,
    /// A user's resolution looks well off: the app may offer Auto
    /// ([`SettingsPanel::use_auto`]). Once per choice. `None`: a "slow" one
    /// shows the panel's banner ([`SettingsPanel::set_tune_banner`]).
    pub on_advice: Option<Box<dyn FnMut(Advice)>>,
    /// Still too slow with every lever at its floor: the app's last resort
    /// (lighter graphics). Once. `None`: the panel's banner says so.
    pub on_struggling: Option<Box<dyn FnMut(Struggle)>>,
}

/// With no `may_raise` from the app ([`SettingsPanel::tune_in`]), a good
/// moment is this long (ms) without input (keys, pointer, wheel, touch, a
/// gamepad), and nothing held down. The banner waits for it too.
pub const INPUT_IDLE_MS: f64 = 3000.0;

/// Play's cost relative to a menu's, kept across sessions (the store's
/// `tune_play`, `tune_play:<scene>`), is believed this long (ms); so is the
/// last settled start (`tune_start[:<scene>]:<display>`).
pub const PLAY_RATIO_TTL_MS: f64 = 30.0 * 24.0 * 3600.0 * 1000.0;

/// The levers count as settled after this long (ms) without a move, the
/// frame rate held and any lowering proven
/// ([`crate::TunePolicy::start_proven`]), or at the levers where the last
/// resort fired ([`crate::TunePolicy::floor_start`]): remembered as the
/// display's start.
pub const START_SAVE_MS: f64 = 30_000.0;

/// The display's remembered start, under the store's prefix (0.1.9:
/// versioned; 0.1.9's first `tune_start:…` keys are dropped):
/// `<prefix>tune_start2[:<scene>]:<css w>x<css h>@<dpr>`.
pub const START_KEY: &str = "tune_start2";

/// The input that makes a moment busy, and what is held down until let go.
const INPUT_EVENTS: [&str; 10] = [
    "keydown",
    "keyup",
    "pointerdown",
    "pointerup",
    "pointercancel",
    "pointermove",
    "wheel",
    "touchstart",
    "touchend",
    "touchcancel",
];

/// The banner, once built.
struct Banner {
    root: HtmlElement,
    text: HtmlElement,
    action: HtmlElement,
    /// What it shows: the slow advice (Auto), or struggling (Settings).
    slow: Rc<Cell<bool>>,
}

/// The auto-tuner's page state apart from the policy: input, the banner,
/// play's cost kept across sessions.
struct TuneExtra {
    last_input: Cell<f64>,
    /// Keys, pointers and touches down.
    held: RefCell<std::collections::HashSet<String>>,
    /// `None`: no banner.
    banner_ui: RefCell<Option<TuneBannerUi>>,
    banner: RefCell<Option<Banner>>,
    /// Waiting for a good moment: the slow advice, or `None` for struggling.
    queued: RefCell<Option<Option<Advice>>>,
    /// Shown on this page, per kind (slow, struggling): without session
    /// storage, still once.
    shown: Cell<(bool, bool)>,
    /// The scene key for play's cost, and the ratio stored under it.
    scene: RefCell<String>,
    stored_ratio: Cell<Option<f64>>,
    /// The display's remembered start, applied (once); the last lever move;
    /// the start last stored.
    resumed: Cell<bool>,
    last_change: Cell<Option<f64>>,
    saved_start: RefCell<Option<String>>,
}

struct Dom {
    settings: Modal,
    notice: Modal,
    compiling: Modal,
    compiling_line: HtmlElement,
    res_label: HtmlElement,
    res_auto: HtmlButtonElement,
    res_slider: HtmlInputElement,
    aa_select: HtmlSelectElement,
    hint: Option<HtmlElement>,
    card: HtmlElement,
}

struct Inner {
    store: SettingsStore,
    config: SettingsConfig,
    resolution: ResolutionState,
    aa: AaMode,
    /// Where the mode came from: a default follows the display's density
    /// when the window moves to another display.
    aa_source: AaSource,
    device: DeviceClass,
    /// The auto-tuner, once [`SettingsPanel::auto_tune`] turned it on.
    tuner: Option<TunePolicy>,
    /// After a mode pick, reports wait for its pipelines (`aa-compile-done`)
    /// until this time at the most.
    compiling_until: Option<f64>,
    /// The mode of the latest `aa-compile-start`. A `done` says what runs
    /// only when that start was for the current pick: otherwise it answers
    /// an older one (a quick second pick between TAA presets, which raise no
    /// overlay), the newer one follows, and showing it would move the menu
    /// back for a moment. (Workers coalesce picks, so starts and picks need
    /// not pair up.)
    started: Option<AaMode>,
    show_notice: bool,
    log: Rc<dyn Fn(&str)>,
    dom: Dom,
    on_resize: Option<Box<dyn FnMut(u32, u32)>>,
    on_anti_alias: Option<Box<dyn FnMut(AaMode)>>,
}

/// See the module docs. Cheap to clone (a handle).
#[derive(Clone)]
pub struct SettingsPanel {
    inner: Rc<RefCell<Inner>>,
    /// The auto-tuner's hooks, apart from `inner`: they are called with no
    /// borrow held (they may call back into the panel).
    tune_hooks: Rc<RefCell<Option<AutoTuneHooks>>>,
    tune_extra: Rc<TuneExtra>,
}

impl SettingsPanel {
    /// Reads the stored choices and works out the defaults, and builds the
    /// modal, the notice and the overlay into `container` (hidden). Call it
    /// after [`SettingsStore::reset_if_asked`] and before the canvas goes to
    /// the renderer: the first size and mode come from here ([`Self::backing`],
    /// [`Self::aa`]). `options`: the worker's `settings-options`, or
    /// `SettingsOptions::new(&config, None)` on a page that has the config
    /// itself (then a later `gpu-info` goes to [`Self::handle`]). `log`: a
    /// line for the loading log.
    pub fn new(
        container: &Element,
        canvas: &HtmlCanvasElement,
        store: SettingsStore,
        options: &SettingsOptions,
        ui: SettingsUi,
        log: impl Fn(&str) + 'static,
    ) -> Self {
        let log: Rc<dyn Fn(&str)> = Rc::new(log);
        let config = options.config();
        let policy = config.resolution;
        let device = DeviceClass {
            coarse: coarse_pointer(),
            software: options.gpu.is_some_and(|gpu| gpu.is_fallback),
        };
        let size = CanvasSize::of(canvas);
        // 0.1.6's supersampling, stored on, is the user's scale now.
        store.migrate_supersample(&policy, size.native_w * size.native_h, size.dpr);
        let stored_scale = store.res_scale(&policy);
        let mut resolution = ResolutionState::new(
            policy,
            size.native_w,
            size.native_h,
            size.dpr,
            DeviceClass {
                coarse: device.coarse,
                software: false,
            },
            stored_scale,
        )
        // The size it was chosen at: it holds while the canvas is not much
        // bigger (one stored before 0.1.5 has none, and holds nowhere).
        .with_stored_pixels(store.res_pixels());
        // The software GPU is known already: taken like a late report, so it
        // logs the same line.
        if let Some(gpu) = options.gpu {
            if resolution.gpu_info(&gpu) {
                log(&format!(
                    "software GPU detected — starting at {}% resolution",
                    resolution.percent()
                ));
            }
        }
        let stored_aa = store.aa_id();
        let url_aa = store.url_aa();
        let (aa, source) =
            config.initial_aa(device, size.dpr, stored_aa.as_deref(), url_aa.as_deref());
        if let (Some(id), false) = (&url_aa, source == AaSource::Url) {
            log(&format!("?aa={id} is not one of the modes; ignored"));
        }
        let stored_aa_valid = stored_aa
            .as_deref()
            .and_then(|id| config.parse(id))
            .is_some();
        let show_notice = show_quality_notice(device, stored_scale.is_some(), stored_aa_valid);
        let dom = build(container, options, &ui, &policy);
        Self {
            inner: Rc::new(RefCell::new(Inner {
                store,
                config,
                resolution,
                aa,
                aa_source: source,
                device,
                tuner: None,
                compiling_until: None,
                started: None,
                show_notice,
                log,
                dom,
                on_resize: None,
                on_anti_alias: None,
            })),
            tune_hooks: Rc::new(RefCell::new(None)),
            tune_extra: Rc::new(TuneExtra {
                last_input: Cell::new(f64::NEG_INFINITY),
                banner_ui: RefCell::new(Some(TuneBannerUi::default())),
                banner: RefCell::new(None),
                queued: RefCell::new(None),
                shown: Cell::new((false, false)),
                held: RefCell::new(std::collections::HashSet::new()),
                scene: RefCell::new(String::new()),
                stored_ratio: Cell::new(None),
                resumed: Cell::new(false),
                last_change: Cell::new(None),
                saved_start: RefCell::new(None),
            }),
        }
    }

    /// The canvas's backing-store size in device pixels.
    pub fn backing(&self) -> (u32, u32) {
        self.inner.borrow().resolution.backing()
    }

    /// The chosen mode.
    pub fn aa(&self) -> AaMode {
        self.inner.borrow().aa
    }

    /// The resolution scale in effect.
    pub fn scale(&self) -> f64 {
        self.inner.borrow().resolution.scale()
    }

    /// Whether the resolution scale is the user's (stored, or set with the
    /// slider). An auto-tuner never moves it.
    pub fn is_user_scale(&self) -> bool {
        self.inner.borrow().resolution.is_user()
    }

    /// The top of the resolution's range here (the slider's maximum: above 1
    /// on a display of under two device pixels per CSS pixel).
    pub fn ceiling(&self) -> f64 {
        self.inner.borrow().resolution.ceiling()
    }

    /// What an auto-tuner reads at a report.
    pub fn tune_view(&self) -> TuneView {
        self.inner.borrow().tune_view()
    }

    /// Whether the Settings modal is open (a good moment to raise the
    /// resolution: the game behind it is paused).
    pub fn is_open(&self) -> bool {
        self.inner.borrow().dom.settings.is_open()
    }

    /// `devicePixelRatio` (at least 1) as of the last resize.
    pub fn dpr(&self) -> f64 {
        self.inner.borrow().resolution.dpr()
    }

    /// An app's auto-tuner sets the canvas scale (under a mode whose
    /// [`crate::retune_target`] is `CanvasScale`; under TAA move
    /// `set_taa_render_scale` in the worker instead). See
    /// [`ResolutionState::set_auto_scale`]: ignored for a user scale,
    /// clamped, remembered as canvas pixels across resizes, never stored.
    /// Shows it and calls `on_resize`. Returns the scale applied, `None` if
    /// nothing changed.
    pub fn set_auto_scale(&self, scale: f64) -> Option<f64> {
        let applied = {
            let mut inner = self.inner.borrow_mut();
            let applied = inner.resolution.set_auto_scale(scale);
            if applied.is_some() {
                inner.show_scale();
            }
            applied
        };
        if applied.is_some() {
            self.emit_resize();
        }
        applied
    }

    /// Forgets the auto-tuner's scale: back to the policy's default unless
    /// the scale is the user's (call it when the cost per pixel changes,
    /// such as an anti-aliasing change).
    pub fn clear_auto_scale(&self) {
        let changed = {
            let mut inner = self.inner.borrow_mut();
            let changed = inner.resolution.clear_auto_scale();
            if changed {
                inner.show_scale();
            }
            changed
        };
        if changed {
            self.emit_resize();
        }
    }

    /// The Auto button, pressed: forgets the user's stored choice, goes back
    /// to the default, and the auto-tuner (if on) tunes from scratch, at once
    /// (an app's "Use Auto" offer can call this too).
    pub fn use_auto(&self) {
        let changed = {
            let mut inner = self.inner.borrow_mut();
            inner.store.clear_res_scale();
            let changed = inner.resolution.use_auto();
            inner.show_scale();
            changed
        };
        if changed {
            self.emit_resize();
        }
        *self.tune_extra.queued.borrow_mut() = None;
        self.forget_starts();
        self.tune_extra.resumed.set(true);
        self.tune_extra.last_change.set(Some(now_ms()));
        let reset_taa = {
            let mut inner = self.inner.borrow_mut();
            inner
                .tuner
                .as_mut()
                .is_some_and(|tuner| tuner.recalibrate(now_ms()))
        };
        self.restart_from_default(reset_taa, "Auto: tuning from scratch");
    }

    /// The app changed what a frame costs (switched to lighter graphics,
    /// loaded another kind of scene): the auto-tuner tunes afresh from the
    /// default, TAA back at the mode's own scale (posted to the worker).
    pub fn cost_changed(&self) {
        *self.tune_extra.queued.borrow_mut() = None;
        // Another display's key, maybe.
        *self.tune_extra.saved_start.borrow_mut() = None;
        self.tune_extra.resumed.set(true);
        self.tune_extra.last_change.set(Some(now_ms()));
        let reset_taa = {
            let mut inner = self.inner.borrow_mut();
            inner
                .tuner
                .as_mut()
                .is_some_and(|tuner| tuner.cost_changed(now_ms()))
        };
        self.seed_play_ratio();
        self.restart_from_default(reset_taa, "cost changed: tuning afresh");
    }

    /// Another kind of scene whose play cost is kept apart (0.1.9): play's
    /// GPU cost relative to a menu's is stored under `tune_play:<scene>`
    /// (`""`: one for the app, `tune_play`).
    pub fn set_tune_scene(&self, scene: &str) {
        *self.tune_extra.scene.borrow_mut() = scene.to_string();
        self.seed_play_ratio();
    }

    fn ratio_key(&self) -> String {
        let scene = self.tune_extra.scene.borrow();
        let key = self.inner.borrow().store.key("tune_play");
        if scene.is_empty() {
            key
        } else {
            format!("{key}:{scene}")
        }
    }

    /// The stored play ratio for this scene, if recent, into the tuner.
    fn seed_play_ratio(&self) {
        let stored = awsm_renderer_kit_web::storage::get(&self.ratio_key())
            .and_then(|value| parse_play_ratio(&value, js_sys::Date::now()));
        self.tune_extra.stored_ratio.set(stored);
        if let Some(tuner) = self.inner.borrow_mut().tuner.as_mut() {
            tuner.seed_play_ratio(stored);
        }
    }

    /// A learned play ratio 2% or more off the stored one: stored.
    fn persist_play_ratio(&self) {
        let Some(ratio) = self
            .inner
            .borrow()
            .tuner
            .as_ref()
            .and_then(|tuner| tuner.play_ratio())
        else {
            return;
        };
        if self
            .tune_extra
            .stored_ratio
            .get()
            .is_some_and(|stored| (ratio - stored).abs() < 0.02 * stored)
        {
            return;
        }
        self.tune_extra.stored_ratio.set(Some(ratio));
        awsm_renderer_kit_web::storage::set(
            &self.ratio_key(),
            &format!("{ratio:.3},{}", js_sys::Date::now()),
        );
    }

    fn restart_from_default(&self, reset_taa: bool, line: &str) {
        if self.tune_hooks.borrow().is_none() {
            return;
        }
        self.clear_auto_scale();
        self.tune_log(line);
        let own = self.inner.borrow().tune_view().taa_scale;
        if let (true, Some(scale)) = (reset_taa, own) {
            if let Some(hooks) = self.tune_hooks.borrow_mut().as_mut() {
                (hooks.post_taa_scale)(scale as f32);
            }
        }
    }

    /// A mode was picked (or followed the display): the auto-tuner starts
    /// over from the default, and waits for the mode's pipelines.
    fn tuner_mode_changed(&self) {
        *self.tune_extra.queued.borrow_mut() = None;
        let tuned = {
            let mut inner = self.inner.borrow_mut();
            let now = now_ms();
            let tuned = inner.tuner.as_mut().map(|tuner| tuner.mode_changed(now));
            if tuned.is_some() {
                inner.compiling_until = Some(now + COMPILE_WAIT_MS);
            }
            tuned
        };
        if tuned.is_some() {
            self.clear_auto_scale();
        }
    }

    /// Another display: a default mode follows the density (no upscaling
    /// preset under 1.5 device pixels per CSS pixel), and the auto-tuner
    /// starts over (another cost, maybe another GPU).
    fn density_changed(&self) {
        let switch = {
            let inner = self.inner.borrow();
            let dpr = inner.resolution.dpr();
            let (mode, _) = inner.config.initial_aa(inner.device, dpr, None, None);
            (inner.aa_source == AaSource::Default && mode != inner.aa).then_some(mode)
        };
        let Some(mode) = switch else {
            self.cost_changed();
            return;
        };
        {
            let mut inner = self.inner.borrow_mut();
            inner.aa = mode;
            inner.dom.aa_select.set_value(mode.id());
            inner.show_mode();
        }
        let hook = self.inner.borrow_mut().on_anti_alias.take();
        if let Some(mut hook) = hook {
            hook(mode);
            self.inner.borrow_mut().on_anti_alias = Some(hook);
        }
        self.tuner_mode_changed();
    }

    /// Turns the resolution auto-tuner on ([`crate::TunePolicy`]): from the
    /// stats reports the app feeds [`Self::tune`], it moves the canvas scale
    /// (below the default, and above native as far as the GPU has time for)
    /// and, under TAA, TAA's render scale (through `hooks.post_taa_scale`).
    /// It never moves the user's choice. Call [`Self::tune_ready`] when the
    /// scene is on screen.
    pub fn auto_tune(&self, hooks: AutoTuneHooks) {
        self.inner.borrow_mut().tuner = Some(TunePolicy::new());
        *self.tune_hooks.borrow_mut() = Some(hooks);
        let Some(window) = web_sys::window() else {
            return;
        };
        // Hidden, the figures mean nothing; back, they settle first.
        if let Some(document) = window.document() {
            let panel = self.clone();
            on(&document, "visibilitychange", move |_| {
                if let Some(tuner) = panel.inner.borrow_mut().tuner.as_mut() {
                    tuner.restart(now_ms());
                }
            });
        }
        // Input, for a good moment when the app names none (`tune_in`) and
        // for the banner: the last, and what is held down.
        let extra = self.tune_extra.clone();
        let input = Closure::<dyn FnMut(web_sys::Event)>::new(move |event: web_sys::Event| {
            extra.last_input.set(now_ms());
            let key = |prefix: &str, id: String| format!("{prefix}{id}");
            let mut held = extra.held.borrow_mut();
            match event.type_().as_str() {
                "keydown" | "keyup" => {
                    if let Some(k) = event.dyn_ref::<KeyboardEvent>() {
                        let id = key("k", k.code());
                        if event.type_() == "keydown" {
                            held.insert(id);
                        } else {
                            held.remove(&id);
                        }
                    }
                }
                "pointerdown" | "pointerup" | "pointercancel" => {
                    if let Some(p) = event.dyn_ref::<web_sys::PointerEvent>() {
                        let id = key("p", p.pointer_id().to_string());
                        if event.type_() == "pointerdown" {
                            held.insert(id);
                        } else {
                            held.remove(&id);
                        }
                    }
                }
                "touchstart" | "touchend" | "touchcancel" => {
                    if let Some(t) = event.dyn_ref::<web_sys::TouchEvent>() {
                        let touches = t.changed_touches();
                        for index in 0..touches.length() {
                            if let Some(touch) = touches.get(index) {
                                let id = key("t", touch.identifier().to_string());
                                if event.type_() == "touchstart" {
                                    held.insert(id);
                                } else {
                                    held.remove(&id);
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        });
        let options = AddEventListenerOptions::new();
        options.set_capture(true);
        options.set_passive(true);
        for event in INPUT_EVENTS {
            let _ = window.add_event_listener_with_callback_and_add_event_listener_options(
                event,
                input.as_ref().unchecked_ref(),
                &options,
            );
        }
        input.forget();
        self.drop_old_starts();
        let extra = self.tune_extra.clone();
        on(&window, "blur", move |_| extra.held.borrow_mut().clear());
        if let Some(document) = window.document() {
            let extra = self.tune_extra.clone();
            on(&document, "visibilitychange", move |_| {
                extra.held.borrow_mut().clear()
            });
        }
        self.seed_play_ratio();
    }

    /// The auto-tuner's banner (0.1.9): shown when the tuner runs out of
    /// levers (no `on_struggling`) or a user's resolution is too heavy (no
    /// `on_advice`), at a good moment, at most once a session. On by
    /// default with [`TuneBannerUi::default`]'s words; `None` turns it off.
    pub fn set_tune_banner(&self, ui: Option<TuneBannerUi>) {
        if let Some(banner) = self.tune_extra.banner.borrow_mut().take() {
            banner.root.remove();
        }
        *self.tune_extra.banner_ui.borrow_mut() = ui;
    }

    /// The scene is on screen, after start-up and after every reload (the
    /// tuner's warm-ups start again).
    pub fn tune_ready(&self) {
        if let Some(tuner) = self.inner.borrow_mut().tuner.as_mut() {
            tuner.ready(now_ms());
        }
    }

    /// A stats report's figures (skip reports that still have a `status`).
    /// `may_raise`: a good moment for a canvas resize (between rounds, a
    /// menu); its context is [`TuneContext::from_may_raise`]. The Settings
    /// modal being open counts as one. `tune_in(summary, Some(may_raise),
    /// None)`.
    pub fn tune(&self, summary: TuneSummary, may_raise: bool) {
        self.tune_in(summary, Some(may_raise), None);
    }

    /// A stats report's figures, with what the app knows of the moment
    /// (0.1.9). `may_raise`: a good moment for a canvas resize (a menu,
    /// between rounds, a countdown, a pause); `None`: when there has been no
    /// input for [`INPUT_IDLE_MS`]. `context`: what the frames show; `None`:
    /// a good moment the app named is a menu and the rest play (as
    /// [`Self::tune`]), and with no `may_raise` either, play. The Settings
    /// modal being open counts as a good moment.
    pub fn tune_in(
        &self,
        summary: TuneSummary,
        may_raise: Option<bool>,
        context: Option<TuneContext>,
    ) {
        let hidden = web_sys::window()
            .and_then(|w| w.document())
            .is_some_and(|d| d.hidden());
        if hidden {
            return;
        }
        let idle = self.input_idle();
        // Nothing, not even the remembered start, while a mode compiles (as
        // js/tune.js).
        if self
            .inner
            .borrow()
            .compiling_until
            .is_some_and(|until| now_ms() < until)
        {
            return;
        }
        if !self.tune_extra.resumed.get() {
            self.resume_start(&summary);
        }
        let (outcome, may, open) = {
            let mut inner = self.inner.borrow_mut();
            let open = inner.dom.settings.is_open();
            let may = may_raise.unwrap_or(idle) || open;
            // The Settings open make a good moment, not a menu: the frames
            // behind are still the app's.
            let context = context.unwrap_or(match may_raise {
                Some(named) => TuneContext::from_may_raise(named),
                None => TuneContext::Play,
            });
            let view = inner.tune_view();
            let Some(tuner) = inner.tuner.as_mut() else {
                return;
            };
            (
                tuner.report_in(now_ms(), &summary, &view, may, context),
                may,
                open,
            )
        };
        if outcome.canvas.is_some() || outcome.taa.is_some() {
            self.tune_extra.last_change.set(Some(now_ms()));
        }
        // The banner: a good moment with no input (an app that passes `true`
        // for every report still gets no banner over the action).
        self.apply_tune(outcome, may && (idle || open));
        self.persist_play_ratio();
        self.remember_start(&summary);
    }

    fn start_key(&self) -> String {
        let inner = self.inner.borrow();
        let (w, h) = inner.resolution.native_size();
        let dpr = inner.resolution.dpr();
        let scene = self.tune_extra.scene.borrow();
        let scene = if scene.is_empty() {
            String::new()
        } else {
            format!(":{scene}")
        };
        format!(
            "{}{scene}:{}x{}@{dpr}",
            inner.store.key(START_KEY),
            (w / dpr).round(),
            (h / dpr).round()
        )
    }

    /// The display's last settled start, if lower than the default (never
    /// higher: a raise is earned by measurement), at the first report (when
    /// the refresh is known): a machine that needed the lowering does not
    /// replay the missed frames each visit. The figures still raise it later.
    /// Resumed and unchanged, it is not stored again: its 30 days run from
    /// when a session proved it, so one bad session cannot hold a display
    /// low for good.
    fn resume_start(&self, summary: &TuneSummary) {
        self.tune_extra.resumed.set(true);
        self.tune_extra.last_change.set(Some(now_ms()));
        let view = self.inner.borrow().tune_view();
        if view.user {
            return;
        }
        let Some((canvas, taa, budget)) = awsm_renderer_kit_web::storage::get(&self.start_key())
            .and_then(|value| parse_start(&value, js_sys::Date::now()))
        else {
            return;
        };
        if (budget - crate::frame_budget(summary.refresh_ms)).abs() > 0.3 {
            return;
        }
        if let (Some(taa), Some(own)) = (taa, view.taa_scale) {
            if taa < own - 1e-3 {
                if let Some(tuner) = self.inner.borrow_mut().tuner.as_mut() {
                    tuner.resume_taa(Some(taa));
                }
                if let Some(hooks) = self.tune_hooks.borrow_mut().as_mut() {
                    (hooks.post_taa_scale)(taa as f32);
                }
                self.tune_log(&format!(
                    "resumed: TAA render scale {}% (this display's last)",
                    ResolutionPolicy::percent(taa)
                ));
            }
        }
        if canvas < view.scale - 1e-3 {
            if let Some(applied) = self.set_auto_scale(canvas) {
                self.tune_log(&format!(
                    "resumed: resolution {}% (this display's last)",
                    ResolutionPolicy::percent(applied)
                ));
            }
        }
        *self.tune_extra.saved_start.borrow_mut() = Some(self.start_levers());
    }

    /// The levers as a stored start has them: `"<canvas>,<taa or empty>"`.
    fn start_levers(&self) -> String {
        let inner = self.inner.borrow();
        let taa = inner.tuner.as_ref().and_then(|tuner| tuner.taa_scale());
        format!(
            "{:.2},{}",
            inner.tune_view().scale,
            taa.map_or(String::new(), |t| format!("{t:.2}"))
        )
    }

    /// Settled (no move for [`START_SAVE_MS`], the scale the tuner's), and
    /// either the frame rate held with any lowering proven, or the levers
    /// where the last resort fired (a device that never reaches the rate
    /// would otherwise replay its descent each load): remembered for this
    /// display.
    fn remember_start(&self, summary: &TuneSummary) {
        let (view, proven, at_floor) = {
            let inner = self.inner.borrow();
            let view = inner.tune_view();
            let tuner = inner.tuner.as_ref();
            let proven = tuner.is_some_and(|tuner| tuner.start_proven());
            let taa = view
                .taa_scale
                .map(|own| tuner.and_then(|t| t.taa_scale()).unwrap_or(own));
            let at_floor = tuner.and_then(|t| t.floor_start()).is_some_and(|(c, t)| {
                (c - view.scale).abs() < 1e-3
                    && match (t, taa) {
                        (Some(a), Some(b)) => (a - b).abs() < 1e-3,
                        (a, b) => a.is_none() && b.is_none(),
                    }
            });
            (view, proven, at_floor)
        };
        let settled = self
            .tune_extra
            .last_change
            .get()
            .is_some_and(|at| now_ms() - at >= START_SAVE_MS);
        let budget = crate::frame_budget(summary.refresh_ms);
        let holding = summary
            .fps
            .is_some_and(|fps| fps >= 1000.0 / budget * crate::tune::FPS_MISS_SHARE);
        if view.user || !settled || !(at_floor || (holding && proven)) {
            return;
        }
        let levers = self.start_levers();
        if self.tune_extra.saved_start.borrow().as_deref() == Some(levers.as_str()) {
            return;
        }
        awsm_renderer_kit_web::storage::set(
            &self.start_key(),
            &format!("{levers},{budget:.2},{}", js_sys::Date::now()),
        );
        *self.tune_extra.saved_start.borrow_mut() = Some(levers);
    }

    /// 0.1.9's first remembered starts (`tune_start:…`), written by a build
    /// whose opening ratcheted them down: never resumed, dropped.
    fn drop_old_starts(&self) {
        let old = format!("{}:", self.inner.borrow().store.key("tune_start"));
        for key in awsm_renderer_kit_web::storage::keys() {
            if key.starts_with(&old) {
                awsm_renderer_kit_web::storage::remove(&key);
            }
        }
    }

    /// Auto: every remembered start goes.
    fn forget_starts(&self) {
        *self.tune_extra.saved_start.borrow_mut() = None;
        let prefix = self.inner.borrow().store.key("tune_start");
        for key in awsm_renderer_kit_web::storage::keys() {
            if key.starts_with(&prefix) {
                awsm_renderer_kit_web::storage::remove(&key);
            }
        }
    }

    /// No input for [`INPUT_IDLE_MS`] and nothing held (a gamepad in use
    /// counts as input now).
    fn input_idle(&self) -> bool {
        let now = now_ms();
        if gamepad_active() {
            self.tune_extra.last_input.set(now);
        }
        self.tune_extra.held.borrow().is_empty()
            && now - self.tune_extra.last_input.get() >= INPUT_IDLE_MS
    }

    fn tune_log(&self, line: &str) {
        if let Some(log) = self
            .tune_hooks
            .borrow()
            .as_ref()
            .and_then(|h| h.log.as_ref())
        {
            log(line);
        }
    }

    fn apply_tune(&self, outcome: TuneOutcome, quiet: bool) {
        if let Some(scale) = outcome.canvas {
            if let Some(applied) = self.set_auto_scale(scale) {
                self.tune_log(&format!(
                    "auto-tune: resolution {}%",
                    ResolutionPolicy::percent(applied)
                ));
            }
        }
        if let Some(scale) = outcome.taa {
            if let Some(hooks) = self.tune_hooks.borrow_mut().as_mut() {
                (hooks.post_taa_scale)(scale as f32);
            }
            self.tune_log(&format!(
                "auto-tune: TAA render scale {}%",
                ResolutionPolicy::percent(scale)
            ));
        }
        if let Some(advice) = outcome.advice {
            self.tune_log(&format!(
                "advice: the chosen resolution {}% looks {} (about {}% fits)",
                ResolutionPolicy::percent(advice.scale),
                match advice.kind {
                    AdviceKind::Slow => "too heavy",
                    AdviceKind::Sharper => "low",
                },
                ResolutionPolicy::percent(advice.suggested)
            ));
            let hook = self
                .tune_hooks
                .borrow_mut()
                .as_mut()
                .and_then(|h| h.on_advice.take());
            if let Some(mut hook) = hook {
                hook(advice);
                if let Some(hooks) = self.tune_hooks.borrow_mut().as_mut() {
                    hooks.on_advice = Some(hook);
                }
            } else if advice.kind == AdviceKind::Slow {
                let mut queued = self.tune_extra.queued.borrow_mut();
                if queued.is_none() {
                    *queued = Some(Some(advice));
                }
            }
        }
        if let Some(struggle) = outcome.struggling {
            self.tune_log(&format!(
                "struggling: every lever at its floor, still over budget (GPU {}, {} fps, budget {:.1} ms)",
                struggle
                    .gpu_ms
                    .map_or("n/a".to_string(), |ms| format!("{ms:.1} ms")),
                struggle.fps.map_or("n/a".to_string(), |fps| format!("{fps:.0}")),
                struggle.budget
            ));
            let hook = self
                .tune_hooks
                .borrow_mut()
                .as_mut()
                .and_then(|h| h.on_struggling.take());
            if let Some(mut hook) = hook {
                hook(struggle);
                if let Some(hooks) = self.tune_hooks.borrow_mut().as_mut() {
                    hooks.on_struggling = Some(hook);
                }
            } else {
                *self.tune_extra.queued.borrow_mut() = Some(None);
            }
        }
        // At a good moment with no input, not over the action.
        if quiet {
            let queued = self.tune_extra.queued.borrow_mut().take();
            if let Some(advice) = queued {
                self.show_tune_banner(advice);
            }
        }
    }

    /// Shows the auto-tuner's banner now: for a user's resolution that is
    /// too heavy (`Some(advice)`, offering Auto) or for every lever at its
    /// floor (`None`, pointing at Settings). At most once a session per kind
    /// and page; nothing after `set_tune_banner(None)`. The panel calls it
    /// itself for a missing hook; an app's own hook may call it too.
    pub fn show_tune_banner(&self, advice: Option<Advice>) {
        let Some(ui) = self.tune_extra.banner_ui.borrow().clone() else {
            return;
        };
        let kind = if advice.is_some() {
            "slow"
        } else {
            "struggling"
        };
        let window = web_sys::window();
        let path = window
            .as_ref()
            .and_then(|w| w.location().pathname().ok())
            .unwrap_or_default();
        let key = format!("{TUNE_BANNER_SESSION_KEY}:{path}:{kind}");
        let storage = window.and_then(|w| w.session_storage().ok().flatten());
        let (slow_shown, struggling_shown) = self.tune_extra.shown.get();
        let shown = if advice.is_some() {
            slow_shown
        } else {
            struggling_shown
        };
        if shown
            || storage
                .as_ref()
                .and_then(|s| s.get_item(&key).ok().flatten())
                .as_deref()
                == Some("1")
        {
            return;
        }
        if self.tune_extra.banner.borrow().is_none() {
            let Some(banner) = self.build_banner(&ui) else {
                return;
            };
            *self.tune_extra.banner.borrow_mut() = Some(banner);
        }
        // Shown: only now that it is built.
        self.tune_extra.shown.set(if advice.is_some() {
            (true, struggling_shown)
        } else {
            (slow_shown, true)
        });
        if let Some(storage) = &storage {
            let _ = storage.set_item(&key, "1");
        }
        self.tune_log(&format!("banner: {kind}"));
        if let Some(banner) = self.tune_extra.banner.borrow().as_ref() {
            banner.slow.set(advice.is_some());
            banner.text.set_text_content(Some(""));
            banner.action.set_text_content(Some(if advice.is_some() {
                &ui.auto_label
            } else {
                &ui.settings_label
            }));
            set_shown(&banner.root, true);
            // The text once it is displayed: a live region announces a
            // change, not a node that appears with its text.
            let (text, root, words) = (
                banner.text.clone(),
                banner.root.clone(),
                ui.text(advice.as_ref()),
            );
            let later = Closure::once_into_js(move || {
                if !root.hidden() {
                    text.set_text_content(Some(&words));
                }
            });
            if let Some(window) = web_sys::window() {
                let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(
                    later.unchecked_ref(),
                    50,
                );
            }
        }
    }

    fn build_banner(&self, ui: &TuneBannerUi) -> Option<Banner> {
        let document = web_sys::window()?.document()?;
        add_banner_style(&document);
        let root = el("div", "tune-banner");
        let _ = root.style().set_property("z-index", "24");
        let text = el("p", "tune-banner-text");
        attr(&text, "role", "status");
        attr(&text, "aria-live", "polite");
        let actions = el("div", "tune-banner-actions");
        let action = el("button", "tune-banner-action");
        attr(&action, "type", "button");
        let dismiss = el_text("button", "tune-banner-dismiss", &ui.dismiss_label);
        attr(&dismiss, "type", "button");
        append(&actions, &action);
        append(&actions, &dismiss);
        append(&root, &text);
        append(&root, &actions);
        // Keys pressed on its buttons stay here, down and up (a game
        // listening on the window does not see Enter or Space).
        for kind in ["keydown", "keyup"] {
            on(&root, kind, |event| {
                if event
                    .dyn_ref::<KeyboardEvent>()
                    .is_some_and(|key| key.key() != "Escape")
                {
                    event.stop_propagation();
                }
            });
        }
        // Escape, while it shows: dismissed here, first (capture on the
        // window), and the page sees neither the key nor its release.
        let shown = root.clone();
        let swallowed = Rc::new(RefCell::new(std::collections::HashSet::<String>::new()));
        if let Some(window) = web_sys::window() {
            let gone = swallowed.clone();
            on_with_capture(&window, "keydown", true, move |event| {
                let Some(key) = event.dyn_ref::<KeyboardEvent>() else {
                    return;
                };
                if key.key() != "Escape" || shown.hidden() {
                    return;
                }
                set_shown(&shown, false);
                gone.borrow_mut().insert(key.code());
                event.prevent_default();
                event.stop_immediate_propagation();
            });
            on_with_capture(&window, "keyup", true, move |event| {
                let Some(key) = event.dyn_ref::<KeyboardEvent>() else {
                    return;
                };
                if swallowed.borrow_mut().remove(&key.code()) {
                    event.prevent_default();
                    event.stop_immediate_propagation();
                }
            });
        }
        let slow = Rc::new(Cell::new(false));
        let (panel, shown, is_slow) = (self.clone(), root.clone(), slow.clone());
        on(&action, "click", move |_| {
            set_shown(&shown, false);
            if is_slow.get() {
                panel.use_auto();
            } else {
                panel.open();
            }
        });
        let shown = root.clone();
        on(&dismiss, "click", move |_| set_shown(&shown, false));
        set_shown(&root, false);
        let body: Element = document.body()?.into();
        append(&body, &root);
        Some(Banner {
            root,
            text,
            action,
            slow,
        })
    }

    /// Starts following the canvas size and the controls.
    pub fn start(&self, canvas: &HtmlCanvasElement, hooks: SettingsHooks) {
        {
            let mut inner = self.inner.borrow_mut();
            inner.on_resize = Some(hooks.on_resize);
            inner.on_anti_alias = Some(hooks.on_anti_alias);
            for row in &hooks.extra_rows {
                match &inner.dom.hint {
                    Some(hint) => {
                        let _ = inner.dom.card.insert_before(row, Some(hint));
                    }
                    None => append(&inner.dom.card, row),
                }
            }
            inner.show_scale();
            inner.dom.aa_select.set_value(inner.aa.id());
            inner.show_mode();
        }
        if let Some(button) = &hooks.open_button {
            let panel = self.clone();
            on(button, "click", move |_| panel.open());
        }

        let panel = self.clone();
        observe_canvas(canvas, move |size| {
            let density = {
                let mut inner = panel.inner.borrow_mut();
                let before = (inner.resolution.native_pixels(), inner.resolution.dpr());
                inner
                    .resolution
                    .resized(size.native_w, size.native_h, size.dpr);
                inner.show_scale();
                let after = (inner.resolution.native_pixels(), inner.resolution.dpr());
                if before != after {
                    if let Some(tuner) = inner.tuner.as_mut() {
                        tuner.resized(now_ms());
                    }
                    // The start key names the display's CSS size.
                    *panel.tune_extra.saved_start.borrow_mut() = None;
                }
                before.1 != after.1
            };
            panel.emit_resize();
            if density {
                panel.density_changed();
            }
        });

        let (slider, select) = {
            let inner = self.inner.borrow();
            (inner.dom.res_slider.clone(), inner.dom.aa_select.clone())
        };
        // Up to 100% the slider applies as it moves; above, only where it is
        // let go (a scale above native costs the square of it: not every
        // step of a drag to 200% should be rendered, nor stored before it is
        // seen to run).
        let preview = slider.clone();
        let label = self.inner.borrow().dom.res_label.clone();
        let panel = self.clone();
        on(&slider.clone(), "input", move |_| {
            let percent = preview.value().parse::<f64>().unwrap_or(f64::NAN);
            if percent > 100.0 {
                label.set_text_content(Some(&resolution_label(percent.round() as u32, false)));
            } else {
                panel.choose_scale();
            }
        });
        let panel = self.clone();
        on(&slider.clone(), "change", move |_| panel.choose_scale());
        let auto = self.inner.borrow().dom.res_auto.clone();
        let panel = self.clone();
        on(&auto, "click", move |_| {
            panel.use_auto();
            let _ = panel.inner.borrow().dom.res_slider.focus();
        });
        let panel = self.clone();
        on(&select.clone(), "change", move |_| {
            let mode = {
                let mut inner = panel.inner.borrow_mut();
                let Some(mode) = inner.config.parse(&select.value()) else {
                    return;
                };
                if mode == inner.aa {
                    return;
                }
                inner.aa = mode;
                inner.aa_source = AaSource::Stored;
                inner.store.set_aa(mode);
                inner.show_mode();
                mode
            };
            let hook = panel.inner.borrow_mut().on_anti_alias.take();
            if let Some(mut hook) = hook {
                hook(mode);
                panel.inner.borrow_mut().on_anti_alias = Some(hook);
            }
            // Another cost per pixel: the auto-tuner starts over, from the
            // default (the worker builds the mode at its own render scale).
            panel.tuner_mode_changed();
        });
    }

    /// The slider's value, chosen: the user's scale, stored.
    fn choose_scale(&self) {
        *self.tune_extra.queued.borrow_mut() = None;
        {
            let mut inner = self.inner.borrow_mut();
            let percent = inner
                .dom
                .res_slider
                .value()
                .parse::<f64>()
                .unwrap_or(f64::NAN);
            let scale = inner.resolution.set_percent(percent);
            inner.store.set_res_scale(scale);
            let pixels = inner.resolution.native_pixels();
            inner.store.set_res_pixels(pixels);
            inner.show_scale();
            if let Some(tuner) = inner.tuner.as_mut() {
                tuner.user_chose(now_ms());
            }
        }
        self.emit_resize();
    }

    pub fn open(&self) {
        self.inner.borrow().dom.settings.open();
    }

    pub fn close(&self) {
        self.inner.borrow().dom.settings.close();
    }

    /// The first frames are on screen (call it again after every scene
    /// reload; the notice shows once).
    pub fn ready(&self) {
        let mut inner = self.inner.borrow_mut();
        if std::mem::take(&mut inner.show_notice) {
            inner.dom.notice.open();
        }
    }

    /// A worker message: the kit's settings messages (`gpu-info`,
    /// `aa-compile-*`).
    pub fn handle(&self, message: &SettingsToPage) {
        match message {
            SettingsToPage::SettingsOptions(_) => {}
            SettingsToPage::GpuInfo(info) => self.gpu_info(info),
            SettingsToPage::AaCompileStart {
                mode,
                label,
                compiles,
            } => {
                let mut inner = self.inner.borrow_mut();
                inner.started = Some(*mode);
                inner.dom.compiling_line.set_text_content(Some(label));
                if *compiles {
                    inner.dom.compiling.open();
                }
            }
            SettingsToPage::AaCompileProgress { message } => {
                let inner = self.inner.borrow();
                inner.dom.compiling_line.set_text_content(Some(message));
            }
            SettingsToPage::AaCompileDone {
                mode, taa_fallback, ..
            } => {
                let mut inner = self.inner.borrow_mut();
                inner.dom.compiling.close();
                // The new mode runs: the auto-tuner's figures start now.
                inner.compiling_until = None;
                if let Some(tuner) = inner.tuner.as_mut() {
                    tuner.restart(now_ms());
                }
                if let Some(reason) = taa_fallback {
                    inner.taa_unavailable(reason);
                }
                // What runs now (MSAA after a TAA fallback), once it is the
                // answer to the latest pick. Not stored: the choice stays
                // the user's.
                if inner.started == Some(inner.aa) && *mode != inner.aa {
                    inner.aa = *mode;
                    inner.dom.aa_select.set_value(mode.id());
                    inner.show_mode();
                }
            }
        }
    }

    /// A raw worker message: handles it and returns `true` if it is one of
    /// the kit's settings messages.
    pub fn handle_js(&self, value: &JsValue) -> bool {
        match SettingsToPage::from_js(value) {
            Some(Ok(message)) => {
                self.handle(&message);
                true
            }
            Some(Err(err)) => {
                web_sys::console::error_1(&format!("settings message: {err}").into());
                true
            }
            None => false,
        }
    }

    fn gpu_info(&self, info: &GpuInfo) {
        let lowered = {
            let mut inner = self.inner.borrow_mut();
            let lowered = inner.resolution.gpu_info(info);
            if lowered {
                inner.show_scale();
            }
            lowered.then(|| (inner.log.clone(), inner.resolution.percent()))
        };
        if let Some((log, percent)) = lowered {
            log(&format!(
                "software GPU detected — starting at {percent}% resolution"
            ));
        }
        // Again with the real texture limit (and any lowered scale).
        self.emit_resize();
    }

    /// Calls `on_resize` with the current backing size, outside the borrow
    /// (the hook may call back into the panel).
    fn emit_resize(&self) {
        let (hook, (width, height)) = {
            let mut inner = self.inner.borrow_mut();
            (inner.on_resize.take(), inner.resolution.backing())
        };
        if let Some(mut hook) = hook {
            hook(width, height);
            self.inner.borrow_mut().on_resize = Some(hook);
        }
    }
}

impl Inner {
    fn show_scale(&self) {
        let percent = self.resolution.percent();
        let ceiling = ResolutionPolicy::percent(self.resolution.ceiling());
        // The range first: a value above the old maximum would be clamped.
        self.dom.res_slider.set_max(&ceiling.to_string());
        self.dom.res_slider.set_value(&percent.to_string());
        // Auto while no choice of the user's is in effect (none, or one the
        // canvas has outgrown).
        let auto = !self.resolution.is_user();
        self.dom
            .res_label
            .set_text_content(Some(&resolution_label(percent, auto)));
        attr(&self.dom.res_auto, "aria-pressed", &auto.to_string());
    }

    fn tune_view(&self) -> TuneView {
        let resolution = &self.resolution;
        TuneView {
            scale: resolution.scale(),
            min_scale: resolution.policy.min_scale,
            step: resolution.policy.step,
            tune_ceiling: resolution.tune_ceiling(),
            ceiling: resolution.ceiling(),
            user: resolution.is_user(),
            taa_scale: self.aa.info().taa_scale,
            native_pixels: resolution.native_pixels(),
        }
    }

    fn show_mode(&self) {
        self.dom.aa_select.set_title(self.aa.description());
    }

    fn taa_unavailable(&self, reason: &str) {
        let options = self.dom.aa_select.options();
        for index in 0..options.length() {
            let Some(option) = options
                .item(index)
                .and_then(|o| o.dyn_into::<web_sys::HtmlOptionElement>().ok())
            else {
                continue;
            };
            if option.value().starts_with("taa") {
                option.set_disabled(true);
                option.set_title(&format!("TAA is not available on this device: {reason}"));
            }
        }
    }
}

/// The resolution row's label: `Resolution — Auto · 140%` (Auto while no
/// user choice is stored). What above 100% means is the row's tooltip.
pub(crate) fn resolution_label(percent: u32, auto: bool) -> String {
    let auto = if auto { "Auto · " } else { "" };
    format!("Resolution — {auto}{percent}%")
}

/// After a mode pick, reports are ignored this long at the most if no
/// `aa-compile-done` arrives (an older worker).
const COMPILE_WAIT_MS: f64 = 30_000.0;

/// The banner's default look, once per document: a constructed stylesheet
/// (`adoptedStyleSheets`: a strict CSP's style-src does not block it), else a
/// `<style>` at the start of `<head>`.
fn add_banner_style(document: &web_sys::Document) {
    let sheets = document.adopted_style_sheets();
    let adopted = web_sys::CssStyleSheet::new().ok().and_then(|sheet| {
        let mine = sheets.iter().any(|s| {
            js_sys::Reflect::get(&s, &"awsmKitTuneBanner".into()).is_ok_and(|v| v.is_truthy())
        });
        if mine {
            return Some(());
        }
        sheet.replace_sync(TUNE_BANNER_CSS).ok()?;
        let _ = js_sys::Reflect::set(&sheet, &"awsmKitTuneBanner".into(), &true.into());
        let list = js_sys::Array::of1(&sheet);
        for s in sheets.iter() {
            list.push(&s);
        }
        document.set_adopted_style_sheets(&list);
        Some(())
    });
    if adopted.is_some() || document.get_element_by_id(TUNE_BANNER_STYLE_ID).is_some() {
        return;
    }
    if let (Ok(style), Some(head)) = (document.create_element("style"), document.head()) {
        style.set_id(TUNE_BANNER_STYLE_ID);
        style.set_text_content(Some(TUNE_BANNER_CSS));
        let _ = head.prepend_with_node_1(&style);
    }
}

/// A stored start (`"<canvas>,<taa or empty>,<budget ms>,<epoch ms>"`), if
/// recent: canvas, TAA scale, budget.
fn parse_start(value: &str, now_epoch: f64) -> Option<(f64, Option<f64>, f64)> {
    let parts: Vec<&str> = value.split(',').collect();
    let [canvas, taa, budget, at] = parts.as_slice() else {
        return None;
    };
    let canvas = canvas.parse::<f64>().ok().filter(|c| c.is_finite())?;
    let taa = if taa.is_empty() {
        None
    } else {
        Some(taa.parse::<f64>().ok().filter(|t| t.is_finite())?)
    };
    let budget = budget.parse::<f64>().ok().filter(|b| b.is_finite())?;
    let at = at.parse::<f64>().ok()?;
    (now_epoch - at <= PLAY_RATIO_TTL_MS).then_some((canvas, taa, budget))
}

/// A stored play ratio (`"1.300,<epoch ms>"`), if recent.
fn parse_play_ratio(value: &str, now_epoch: f64) -> Option<f64> {
    let (ratio, at) = value.split_once(',')?;
    let (ratio, at) = (ratio.parse::<f64>().ok()?, at.parse::<f64>().ok()?);
    (ratio.is_finite() && now_epoch - at <= PLAY_RATIO_TTL_MS).then_some(ratio)
}

/// A gamepad in use now: a button down or a stick off centre (a frame
/// without the gamepad permission refuses: none).
fn gamepad_active() -> bool {
    let Some(pads) = web_sys::window().and_then(|w| w.navigator().get_gamepads().ok()) else {
        return false;
    };
    pads.iter().any(|pad| {
        let Ok(pad) = pad.dyn_into::<Gamepad>() else {
            return false;
        };
        pad.buttons()
            .iter()
            .filter_map(|b| b.dyn_into::<GamepadButton>().ok())
            .any(|b| b.pressed())
            || pad
                .axes()
                .iter()
                .any(|a| a.as_f64().is_some_and(|a| a.abs() > 0.3))
    })
}

/// The row's tooltip (label and slider).
const RESOLUTION_TITLE: &str = "The canvas resolution. Above 100% the canvas renders more pixels \
     than the screen has and the browser scales them down (supersampling): smoother edges, at \
     about the square of the scale in GPU time. Auto follows the GPU.";

fn close_button(class: &str) -> HtmlElement {
    let button = el_text("button", class, "×");
    attr(&button, "type", "button");
    attr(&button, "aria-label", "Close");
    attr(&button, "data-close", "");
    button
}

fn build(
    container: &Element,
    options: &SettingsOptions,
    ui: &SettingsUi,
    policy: &ResolutionPolicy,
) -> Dom {
    // Settings: resolution, anti-aliasing, the app's rows, a hint.
    let settings = el("div", "settings-overlay");
    settings.set_id("settings");
    let card = el("div", "settings-modal");
    attr(&card, "role", "dialog");
    attr(&card, "aria-modal", "true");
    attr(&card, "aria-label", &ui.title);
    append(&card, &close_button(&ui.close_class));
    append(&card, &el_text("h2", "", &ui.title));

    let res_row = el("div", "settings-row");
    let res_label = el_text("label", "settings-label", &resolution_label(100, true));
    res_label.set_id("res-label");
    attr(&res_label, "for", "res-slider");
    let res_slider: HtmlInputElement = el("input", "res-slider").unchecked_into();
    res_slider.set_id("res-slider");
    res_slider.set_type("range");
    res_slider.set_min(&ResolutionPolicy::percent(policy.min_scale).to_string());
    res_slider.set_max(&ResolutionPolicy::percent(policy.max_scale).to_string());
    res_slider.set_step(&((policy.step * 100.0).round().max(1.0) as u32).to_string());
    attr(&res_slider, "aria-label", "render resolution");
    res_slider.set_title(RESOLUTION_TITLE);
    res_label.set_title(RESOLUTION_TITLE);
    // Pressed while the resolution is wholly automatic; with a user choice
    // (holding, or outgrown and still capping it), a press goes back to it.
    let res_auto: HtmlButtonElement = el_text("button", "settings-auto", "Auto").unchecked_into();
    res_auto.set_type("button");
    res_auto.set_title(
        "Pick the resolution automatically, and keep it fitted to this GPU (forgets your choice)",
    );
    append(&res_row, &res_label);
    append(&res_row, &res_auto);
    append(&res_row, &res_slider);
    append(&card, &res_row);

    let aa_row = el("div", "settings-row");
    let aa_label = el_text("label", "settings-label", "Anti-aliasing");
    attr(&aa_label, "for", "aa-select");
    let aa_select: HtmlSelectElement = el("select", "settings-select").unchecked_into();
    aa_select.set_id("aa-select");
    attr(&aa_select, "aria-label", "anti-aliasing");
    for mode in &options.modes {
        let option = el_text("option", "", &mode.label);
        attr(&option, "value", mode.id.id());
        option.set_title(&mode.description);
        append(&aa_select, &option);
    }
    append(&aa_row, &aa_label);
    append(&aa_row, &aa_select);
    set_shown(&aa_row, ui.show_aa);
    append(&card, &aa_row);

    let hint = ui.hint.as_ref().map(|hint| {
        let element = el_text("p", "settings-hint", hint);
        append(&card, &element);
        element
    });
    append(&settings, &card);

    // The reduced-quality notice (touch devices).
    let notice = el("div", "settings-overlay");
    notice.set_id("quality-notice");
    // Above the About modal, which may already be open when this shows.
    let _ = notice.style().set_property("z-index", "25");
    let notice_card = el("div", "settings-modal");
    append(&notice_card, &close_button(&ui.close_class));
    append(&notice_card, &el_text("h2", "", &ui.notice_title));
    append(&notice_card, &el_text("p", "notice-text", &ui.notice_text));
    let ok = el_text("button", "notice-ok", "OK");
    attr(&ok, "type", "button");
    attr(&ok, "data-close", "");
    append(&notice_card, &ok);
    append(&notice, &notice_card);

    // While the renderer recompiles: not dismissable.
    let compiling = el("div", "settings-overlay compile-overlay");
    compiling.set_id("aa-compile");
    let _ = compiling.style().set_property("z-index", "30");
    let compiling_card = el("div", "settings-modal");
    let compiling_line = el("p", "settings-hint");
    compiling_line.set_id("aa-compile-line");
    append(&compiling_card, &el_text("h2", "", &ui.compile_title));
    append(
        &compiling_card,
        &el_text("p", "notice-text", &ui.compile_text),
    );
    append(&compiling_card, &compiling_line);
    append(&compiling, &compiling_card);

    append(container, &settings);
    append(container, &notice);
    append(container, &compiling);
    let dismiss = ModalOptions {
        dismissable: true,
        escape_stops: ui.escape_stops,
    };
    Dom {
        settings: Modal::new(settings, dismiss),
        notice: Modal::new(notice, dismiss),
        compiling: Modal::new(compiling, ModalOptions::default()),
        compiling_line,
        res_label,
        res_auto,
        res_slider,
        aa_select,
        hint,
        card,
    }
}
