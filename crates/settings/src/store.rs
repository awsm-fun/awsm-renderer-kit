//! The page side: stored choices, URL flags, the canvas's size.

use std::cell::RefCell;
use std::rc::Rc;

use awsm_renderer_kit_web::{storage, url};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;
use web_sys::{HtmlCanvasElement, ResizeObserver, ResizeObserverEntry};

use crate::{migrate_legacy_aa, AaMode, ResolutionPolicy, SettingsConfig};

/// The kit's keys in `localStorage`, all under the app's prefix:
///
/// | Key | Value |
/// |---|---|
/// | `<prefix>res_scale` | the resolution scale, two decimals (`"0.80"`) |
/// | `<prefix>res_pixels` | the canvas's native pixels when it was chosen (it holds while the canvas is not much bigger) |
/// | `<prefix>aa` | the mode id (`"taa"`) |
/// | `<prefix>graphics` | Advanced graphics: the switches changed from the scene's, as JSON (0.1.23) |
/// | `<prefix>forward`, `<prefix>prepass` | how the renderer draws (`"1"` / `"0"`, 0.1.23) |
/// | `<prefix>stats` | the stats panel shown (`"1"` / `"0"`) |
/// | `<prefix>stats_open_<group>` | a stats group expanded |
/// | `<prefix>tune_play`, `<prefix>tune_play:<scene>` | the auto-tuner: play's GPU cost over a menu's, `"1.300,<epoch ms>"` (0.1.9) |
/// | `<prefix>tune_start2[:<scene>]:<css w>x<css h>@<dpr>` | the auto-tuner: the display's last settled start, `"<canvas>,<taa or empty>,<budget ms>,<epoch ms>"` (0.1.9; the first 0.1.9 builds' `tune_start:…` keys are dropped) |
///
/// localStorage is shared by everything on one origin, so each app needs a
/// prefix of its own. Values are only written when the user makes a choice;
/// a default is never stored.
#[derive(Clone, Debug)]
pub struct SettingsStore {
    prefix: String,
    reset_keys: Vec<String>,
    legacy_aa_keys: Option<(String, String)>,
}

impl SettingsStore {
    pub fn new(prefix: impl Into<String>) -> Self {
        Self {
            prefix: prefix.into(),
            reset_keys: Vec::new(),
            legacy_aa_keys: None,
        }
    }

    /// Full keys of the app's own settings that `?reset` also clears (a
    /// game's options). Its other keys (a best score, progress) survive.
    pub fn with_reset_keys(mut self, keys: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.reset_keys.extend(keys.into_iter().map(Into::into));
        self
    }

    /// The pre-0.42 Rust v1 keys (`"awsm_msaa"`, `"awsm_smaa"`), migrated
    /// by [`Self::migrate_legacy_aa`] and cleared by `?reset`.
    pub fn with_legacy_aa_keys(mut self, msaa: impl Into<String>, smaa: impl Into<String>) -> Self {
        self.legacy_aa_keys = Some((msaa.into(), smaa.into()));
        self
    }

    pub fn prefix(&self) -> &str {
        &self.prefix
    }

    /// `<prefix><name>`.
    pub fn key(&self, name: &str) -> String {
        format!("{}{name}", self.prefix)
    }

    /// The stored resolution scale, clamped to the policy's range.
    pub fn res_scale(&self, policy: &ResolutionPolicy) -> Option<f64> {
        policy.parse_stored(&storage::get(&self.key("res_scale"))?)
    }

    pub fn set_res_scale(&self, scale: f64) {
        storage::set(
            &self.key("res_scale"),
            &ResolutionPolicy::format_stored(scale),
        );
    }

    /// The canvas's native pixels when the stored scale was chosen (none for
    /// a scale stored before 0.1.5).
    pub fn res_pixels(&self) -> Option<f64> {
        storage::get(&self.key("res_pixels"))?
            .parse::<f64>()
            .ok()
            .filter(|pixels| pixels.is_finite() && *pixels > 0.0)
    }

    pub fn set_res_pixels(&self, pixels: f64) {
        storage::set(&self.key("res_pixels"), &pixels.round().to_string());
    }

    /// Forgets the stored resolution (the Auto button).
    pub fn clear_res_scale(&self) {
        storage::remove(&self.key("res_scale"));
        storage::remove(&self.key("res_pixels"));
    }

    /// 0.1.6's Supersampling row is the resolution scale now (0.1.8): a
    /// stored `ss` (supersampling on, at that amount, which replaced the
    /// resolution while on) becomes the user's scale, chosen at
    /// `native_pixels` (the canvas now: when it was chosen is unknown), and
    /// `ss` / `ss_amount` go. Call it once at start-up, after
    /// [`Self::reset_if_asked`] and before reading the scale
    /// ([`crate::SettingsPanel::new`] does). On a display with no room above
    /// native (`dpr` at `max_effective_dpr` or more) it is only dropped: it
    /// would pin a 100% user choice there. Returns the migrated scale.
    pub fn migrate_supersample(
        &self,
        policy: &ResolutionPolicy,
        native_pixels: f64,
        dpr: f64,
    ) -> Option<f64> {
        let amount = storage::get(&self.key("ss"))
            .and_then(|value| value.trim().parse::<f64>().ok())
            .filter(|amount| amount.is_finite() && *amount > 1.0)
            .filter(|_| dpr < policy.max_effective_dpr)
            .map(|amount| policy.clamp(amount));
        if let Some(scale) = amount {
            self.set_res_scale(scale);
            self.set_res_pixels(native_pixels);
        }
        storage::remove(&self.key("ss"));
        storage::remove(&self.key("ss_amount"));
        amount
    }

    /// The stored mode id, as stored (check it with
    /// [`SettingsConfig::parse`]).
    pub fn aa_id(&self) -> Option<String> {
        storage::get(&self.key("aa"))
    }

    /// The stored mode, if it is one `config` offers.
    pub fn aa(&self, config: &SettingsConfig) -> Option<AaMode> {
        config.parse(&self.aa_id()?)
    }

    pub fn set_aa(&self, mode: AaMode) {
        storage::set(&self.key("aa"), mode.id());
    }

    /// A stored `"1"` / `"0"` under `<prefix><name>`.
    pub fn get_bool(&self, name: &str) -> Option<bool> {
        storage::get_bool(&self.key(name))
    }

    pub fn set_bool(&self, name: &str, value: bool) {
        storage::set_bool(&self.key(name), value);
    }

    /// Carries a pre-0.42 choice over to `<prefix>aa` when that is unset
    /// ([`migrate_legacy_aa`]), then removes the legacy keys either way.
    /// Call it once at start-up, after [`Self::reset_if_asked`].
    pub fn migrate_legacy_aa(&self) {
        let Some((msaa_key, smaa_key)) = &self.legacy_aa_keys else {
            return;
        };
        let (msaa, smaa) = (storage::get(msaa_key), storage::get(smaa_key));
        if self.aa_id().is_none() {
            if let Some(mode) = migrate_legacy_aa(msaa.as_deref(), smaa.as_deref()) {
                self.set_aa(mode);
            }
        }
        storage::remove(msaa_key);
        storage::remove(smaa_key);
    }

    /// The keys `?reset` clears that are present now: the kit's own
    /// (`res_scale`, `res_pixels`, `aa`, `stats`, every `stats_open_*`,
    /// `graphics`, `forward`, `prepass`,
    /// 0.1.6's `ss` / `ss_amount`, and 0.1.9's `tune_play` / `tune_play:*` /
    /// `tune_start*`),
    /// the legacy pair and the app's registered keys. Nothing else under the
    /// prefix.
    pub fn reset_keys(&self) -> Vec<String> {
        let mut keys = vec![
            self.key("res_scale"),
            self.key("res_pixels"),
            self.key("ss"),
            self.key("ss_amount"),
            self.key("aa"),
            self.key("stats"),
            self.key("graphics"),
            self.key("forward"),
            self.key("prepass"),
        ];
        let open = self.key("stats_open_");
        let play = self.key("tune_play");
        let scenes = format!("{play}:");
        let start = self.key("tune_start");
        keys.extend(storage::keys().into_iter().filter(|key| {
            key.starts_with(&open)
                || *key == play
                || key.starts_with(&scenes)
                || key.starts_with(&start)
        }));
        if let Some((msaa, smaa)) = &self.legacy_aa_keys {
            keys.push(msaa.clone());
            keys.push(smaa.clone());
        }
        keys.extend(self.reset_keys.iter().cloned());
        keys
    }

    /// `?reset` in the URL: forgets the stored settings (see
    /// [`Self::reset_keys`]) so this load starts from the defaults. Returns
    /// whether it did. It must run before anything reads a stored setting.
    pub fn reset_if_asked(&self) -> bool {
        if !url::query_has("reset") {
            return false;
        }
        for key in self.reset_keys() {
            storage::remove(&key);
        }
        true
    }

    /// `?aa=<id>`: the mode for this session, not stored. `None` without the
    /// flag; an id that is not offered is ignored by
    /// [`SettingsConfig::initial_aa`].
    pub fn url_aa(&self) -> Option<String> {
        url::query_get("aa")
    }
}

/// A canvas's size: device pixels at full resolution, and the ratio.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CanvasSize {
    pub native_w: f64,
    pub native_h: f64,
    /// `devicePixelRatio`, at least 1.
    pub dpr: f64,
}

impl CanvasSize {
    /// The canvas's current layout size (before any resize observation).
    pub fn of(canvas: &HtmlCanvasElement) -> Self {
        let dpr = awsm_renderer_kit_web::device_pixel_ratio();
        let rect = canvas.get_bounding_client_rect();
        Self {
            native_w: rect.width().max(1.0) * dpr,
            native_h: rect.height().max(1.0) * dpr,
            dpr,
        }
    }
}

type SizeHook = Rc<RefCell<dyn FnMut(CanvasSize)>>;

/// A new pixel ratio with the same layout size (the window dragged to another
/// display, the browser zoomed) does not always resize the observed box: the
/// ratio's own media query says so. Re-armed with the new ratio each time.
fn watch_ratio(canvas: HtmlCanvasElement, on_size: SizeHook) {
    let Some(window) = web_sys::window() else {
        return;
    };
    let query = format!(
        "(resolution: {}dppx)",
        awsm_renderer_kit_web::device_pixel_ratio()
    );
    let Ok(Some(list)) = window.match_media(&query) else {
        return;
    };
    let callback = Closure::once_into_js(move || {
        (on_size.borrow_mut())(CanvasSize::of(&canvas));
        watch_ratio(canvas, on_size);
    });
    let options = web_sys::AddEventListenerOptions::new();
    options.set_once(true);
    let _ = list.add_event_listener_with_callback_and_add_event_listener_options(
        "change",
        callback.unchecked_ref(),
        &options,
    );
}

/// Calls `on_size` whenever the canvas's layout size or the pixel ratio
/// changes (the window resized, or moved to another display). Where the
/// browser reports the exact size in device pixels, that is used: CSS size ×
/// ratio can be a pixel off at a fractional ratio. But only if the two agree
/// to within rounding; if they do not, the box is not in device pixels
/// (Chrome's DevTools device emulation reports CSS pixels there), and the
/// product is the one to believe. The observer lives as long as the page.
pub fn observe_canvas(canvas: &HtmlCanvasElement, on_size: impl FnMut(CanvasSize) + 'static) {
    let on_size: SizeHook = Rc::new(RefCell::new(on_size));
    watch_ratio(canvas.clone(), on_size.clone());
    let callback = Closure::<dyn FnMut(js_sys::Array)>::new(move |entries: js_sys::Array| {
        let Some(entry) = entries.get(0).dyn_into::<ResizeObserverEntry>().ok() else {
            return;
        };
        let dpr = awsm_renderer_kit_web::device_pixel_ratio();
        let rect = entry.content_rect();
        let mut size = CanvasSize {
            native_w: rect.width().max(1.0) * dpr,
            native_h: rect.height().max(1.0) * dpr,
            dpr,
        };
        let boxes = entry.device_pixel_content_box_size();
        if let Ok(device) = boxes.get(0).dyn_into::<web_sys::ResizeObserverSize>() {
            let (w, h) = (device.inline_size(), device.block_size());
            if (w - size.native_w).abs() < 2.0 && (h - size.native_h).abs() < 2.0 {
                size.native_w = w.max(1.0);
                size.native_h = h.max(1.0);
            }
        }
        (on_size.borrow_mut())(size);
    });
    let Ok(observer) = ResizeObserver::new(callback.as_ref().unchecked_ref()) else {
        return;
    };
    callback.forget();
    let options = web_sys::ResizeObserverOptions::new();
    options.set_box(web_sys::ResizeObserverBoxOptions::DevicePixelContentBox);
    // Browsers without device-pixel boxes throw on that option, so the call
    // goes through `Function::call2`, which catches.
    let observe = js_sys::Reflect::get(&observer, &"observe".into())
        .ok()
        .and_then(|f| f.dyn_into::<js_sys::Function>().ok());
    let observed = observe.is_some_and(|f| f.call2(&observer, canvas, &options).is_ok());
    if !observed {
        observer.observe(canvas);
    }
}
