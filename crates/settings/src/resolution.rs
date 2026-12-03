//! The resolution policy: how big the canvas's backing store is.
//!
//! The resolution setting is a fraction of native resolution, applied to the
//! **canvas size** (the output size). Under TAA the presets lower the
//! renderer's internal scale on top of it (`TaaConfig::render_scale`), so
//! TAA Quality at 80% shades 0.8 × 0.67 of the width.
//!
//! The default is native resolution held to a **pixel budget**, and lower
//! again on a touch device or a software GPU. Native on every desktop is not
//! a safe default: a large high-DPI screen has several times the pixels of an
//! ordinary one, and the GPU's time per frame grows with them. So the budget
//! is in pixels, not in device pixel ratio, and a small window keeps native
//! resolution. The default never goes below one device pixel per CSS pixel
//! (softer than that reads as blurry), so a display with a ratio of 1 keeps
//! native resolution however large it is; its user has the slider.
//!
//! **Interaction with TAA.** A change of the canvas size changes TAA's output
//! size, which resets its history (one frame without anti-aliasing over the
//! whole picture). A user dragging the slider does not mind; an auto-tuner
//! stepping every few seconds would show it, so under TAA a governor should
//! move `set_taa_render_scale` instead ([`crate::retune_target`]).

use serde::{Deserialize, Serialize};

use crate::{DeviceClass, GpuInfo};

/// The numbers behind the default resolution and the slider. The defaults
/// are what every awsm-renderer app shipped with before the kit.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolutionPolicy {
    /// The slider's floor (0.5). Below it the picture turns to mush for
    /// little more speed.
    pub min_scale: f64,
    /// The resolution slider's ceiling (1.0): native resolution. Rendering
    /// above native is supersampling, a separate opt-in (below).
    pub max_scale: f64,
    /// The slider's step (0.05). The default is rounded DOWN to it, so the
    /// thumb, its label and the real scale agree.
    pub step: f64,
    /// Canvas pixels the default allows (2.8 million; Dreidel Derby uses 2.0).
    /// A 1200 × 897 CSS-pixel window at a ratio of 2 (4.3 million native)
    /// defaults to 80%.
    pub pixel_budget: f64,
    /// The default never goes below this many device pixels per CSS pixel
    /// (1).
    pub min_effective_dpr: f64,
    /// Where a touch device starts (0.6): a high pixel ratio on a mobile GPU
    /// is the case native resolution suits worst.
    pub coarse_start: f64,
    /// Where a software GPU starts (0.5), once the worker has reported the
    /// adapter. `None`: no software-GPU seed.
    pub software_start: Option<f64>,
    /// The largest canvas side assumed until the worker reports the GPU's
    /// real limit (8192: every WebGPU device supports at least this).
    pub max_texture: u32,
    /// Supersampling (0.1.6): the user can render the canvas at more than
    /// native resolution (the browser scales it down), off by default. Its
    /// largest amount (2.0: four samples per screen pixel).
    #[serde(default = "default_supersample_max")]
    pub supersample_max: f64,
    /// The supersampling slider's step (0.25).
    #[serde(default = "default_supersample_step")]
    pub supersample_step: f64,
    /// The amount supersampling starts at when turned on (1.5).
    #[serde(default = "default_supersample_default")]
    pub supersample_default: f64,
}

fn default_supersample_max() -> f64 {
    2.0
}

fn default_supersample_step() -> f64 {
    0.25
}

fn default_supersample_default() -> f64 {
    1.5
}

impl Default for ResolutionPolicy {
    fn default() -> Self {
        Self {
            min_scale: 0.5,
            max_scale: 1.0,
            step: 0.05,
            pixel_budget: 2_800_000.0,
            min_effective_dpr: 1.0,
            coarse_start: 0.6,
            software_start: Some(0.5),
            max_texture: 8192,
            supersample_max: default_supersample_max(),
            supersample_step: default_supersample_step(),
            supersample_default: default_supersample_default(),
        }
    }
}

impl ResolutionPolicy {
    /// `scale` within the slider's range (NaN becomes the ceiling).
    pub fn clamp(&self, scale: f64) -> f64 {
        if scale.is_nan() {
            return self.max_scale;
        }
        scale.clamp(self.min_scale, self.max_scale)
    }

    /// Steps per unit of scale (20 for 0.05).
    fn steps(&self) -> f64 {
        (1.0 / self.step).round().max(1.0)
    }

    /// The device-class ceiling for the default scale: the coarse start on a
    /// touch device, lowered to the software start on a software GPU.
    pub fn cap(&self, device: DeviceClass) -> f64 {
        let mut cap = if device.coarse {
            self.coarse_start
        } else {
            self.max_scale
        };
        if device.software {
            if let Some(start) = self.software_start {
                cap = cap.min(start);
            }
        }
        cap
    }

    /// The default scale for a canvas of `native_w × native_h` device pixels
    /// at `dpr` (at least 1), under the ceiling `cap`: native, held to the
    /// pixel budget, not below the minimum effective ratio, rounded down to
    /// the step and within the range.
    pub fn auto_scale(&self, native_w: f64, native_h: f64, dpr: f64, cap: f64) -> f64 {
        let native_pixels = native_w * native_h;
        let budget = if native_pixels > self.pixel_budget {
            (self.pixel_budget / native_pixels)
                .sqrt()
                .max(self.min_effective_dpr / dpr.max(1.0))
        } else {
            self.max_scale
        };
        let steps = self.steps();
        let stepped = (budget.min(cap) * steps).floor() / steps;
        self.clamp(stepped)
    }

    /// [`Self::auto_scale`] for a CSS size and pixel ratio on `device`.
    pub fn default_scale(&self, css_w: f64, css_h: f64, dpr: f64, device: DeviceClass) -> f64 {
        let dpr = dpr.max(1.0);
        self.auto_scale(
            css_w.max(1.0) * dpr,
            css_h.max(1.0) * dpr,
            dpr,
            self.cap(device),
        )
    }

    /// The backing-store size in device pixels: native × scale, each side
    /// rounded and between 1 and `max_texture`.
    pub fn backing_size(
        &self,
        native_w: f64,
        native_h: f64,
        scale: f64,
        max_texture: u32,
    ) -> (u32, u32) {
        let max = f64::from(max_texture.max(1));
        let side = |native: f64| (native * scale).round().max(1.0).min(max) as u32;
        (side(native_w), side(native_h))
    }

    /// A stored scale (`"0.80"`), clamped to the range; `None` if it is not
    /// a number.
    pub fn parse_stored(&self, value: &str) -> Option<f64> {
        let value: f64 = value.trim().parse().ok()?;
        value.is_finite().then(|| self.clamp(value))
    }

    /// A scale as it is stored: two decimals (`0.8` → `"0.80"`).
    pub fn format_stored(scale: f64) -> String {
        format!("{scale:.2}")
    }

    /// A scale as the slider shows it: 0.6 → 60.
    pub fn percent(scale: f64) -> u32 {
        (scale * 100.0).round().max(0.0) as u32
    }

    /// The slider's percentage as a scale, clamped (NaN → the ceiling).
    pub fn from_percent(&self, percent: f64) -> f64 {
        self.clamp(percent / 100.0)
    }

    /// The smallest supersampling amount (one step above native).
    pub fn supersample_min(&self) -> f64 {
        1.0 + self.supersample_step.max(0.01)
    }

    /// A supersampling amount on the step, within its range; `None` (off)
    /// for an amount at or below native, or not a number.
    pub fn clamp_supersample(&self, amount: f64) -> Option<f64> {
        if !amount.is_finite() || amount <= 1.0 {
            return None;
        }
        let step = self.supersample_step.max(0.01);
        let snapped = 1.0 + ((amount - 1.0) / step).round() * step;
        let max = self.supersample_max.max(self.supersample_min());
        Some(snapped.clamp(self.supersample_min(), max))
    }
}

/// The page's resolution state: the canvas's native size, the device class
/// ceiling, and whether the scale is the user's. The JS twin
/// (`js/settings.js`) runs the same steps; `fixtures/resolution.json` holds
/// cases both are tested against.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolutionState {
    pub policy: ResolutionPolicy,
    native_w: f64,
    native_h: f64,
    dpr: f64,
    cap: f64,
    user: bool,
    scale: f64,
    max_texture: u32,
    /// The canvas pixels an app's auto-tuner settled on
    /// ([`Self::set_auto_scale`]); while set, they replace the pixel budget
    /// on a resize.
    tuned_pixels: Option<f64>,
    /// The user's scale (the slider, or stored) and the canvas's native
    /// pixels when it was chosen (`NaN`: unknown, as for a scale stored
    /// before 0.1.5). It holds up to [`USER_SCALE_GROWTH`] times that.
    user_choice: Option<(f64, f64)>,
    /// Supersampling: the canvas at this multiple of native resolution (the
    /// user's choice; the resolution scale is set aside while it is on, and
    /// no auto-tuner moves either). `None`: off.
    supersample: Option<f64>,
}

/// A scale the user chose holds while the canvas has at most this many times
/// the native pixels it had then: smaller is always cheaper, and a little
/// larger (a resized window) is close enough. Bigger than that (fullscreen,
/// another screen) and the choice no longer says what it costs: the default
/// applies, or the choice if that is lower (never heavier than either), until
/// the canvas is back near its size.
pub const USER_SCALE_GROWTH: f64 = 1.25;

impl ResolutionState {
    /// The state for a canvas of `native_w × native_h` device pixels at
    /// `dpr`, on `device`, with the stored scale if there is one (the
    /// user's: no auto-tuner moves it), taken as chosen at this size. For a
    /// stored scale, also call [`Self::with_stored_pixels`].
    pub fn new(
        policy: ResolutionPolicy,
        native_w: f64,
        native_h: f64,
        dpr: f64,
        device: DeviceClass,
        stored: Option<f64>,
    ) -> Self {
        let mut state = Self {
            policy,
            native_w: native_w.max(1.0),
            native_h: native_h.max(1.0),
            dpr: dpr.max(1.0),
            cap: policy.cap(device),
            user: stored.is_some(),
            scale: 1.0,
            max_texture: policy.max_texture,
            tuned_pixels: None,
            user_choice: stored
                .map(|scale| (policy.clamp(scale), native_w.max(1.0) * native_h.max(1.0))),
            supersample: None,
        };
        if !state.apply_user_choice() {
            state.scale = state.lighter(state.auto_scale());
        }
        state
    }

    /// The native pixels the stored scale was chosen at (`None`: unknown, as
    /// for a scale stored before 0.1.5, which then holds nowhere and the
    /// load starts from the default).
    pub fn with_stored_pixels(mut self, pixels: Option<f64>) -> Self {
        if let Some((_, chosen_at)) = &mut self.user_choice {
            *chosen_at = pixels.unwrap_or(f64::NAN);
        }
        if !self.apply_user_choice() {
            self.scale = self.lighter(self.auto_scale());
        }
        self
    }

    /// A default scale, no higher than an outgrown user choice.
    fn lighter(&self, scale: f64) -> f64 {
        match self.user_choice {
            Some((user, _)) => scale.min(user),
            None => scale,
        }
    }

    /// The canvas's size in device pixels, before the scale.
    pub fn native_pixels(&self) -> f64 {
        self.native_w * self.native_h
    }

    /// Whether the user's choice holds at the current size: sets `user`
    /// and, if it holds, the scale. Returns whether it holds.
    fn apply_user_choice(&mut self) -> bool {
        let native = self.native_pixels();
        self.user = false;
        if let Some((scale, chosen_at)) = self.user_choice {
            if native <= chosen_at * USER_SCALE_GROWTH {
                self.scale = scale;
                self.user = true;
            }
        }
        self.user
    }

    /// The current scale.
    pub fn scale(&self) -> f64 {
        self.scale
    }

    /// The current scale as the slider shows it.
    pub fn percent(&self) -> u32 {
        ResolutionPolicy::percent(self.scale)
    }

    /// Whether the scale is the user's choice.
    pub fn is_user(&self) -> bool {
        self.user
    }

    /// Whether the user has a choice at all, holding or outgrown (an
    /// outgrown one still caps the scale).
    pub fn has_user_choice(&self) -> bool {
        self.user_choice.is_some()
    }

    /// `devicePixelRatio` (at least 1) as of the last resize.
    pub fn dpr(&self) -> f64 {
        self.dpr
    }

    /// The device-class ceiling for a default or tuned scale (the coarse or
    /// software start, else the policy's maximum).
    pub fn cap(&self) -> f64 {
        self.cap
    }

    /// The largest canvas side in effect.
    pub fn max_texture(&self) -> u32 {
        self.max_texture
    }

    /// The default for the current size and device.
    pub fn auto_scale(&self) -> f64 {
        self.policy
            .auto_scale(self.native_w, self.native_h, self.dpr, self.cap)
    }

    /// The backing-store size for the current state.
    pub fn backing(&self) -> (u32, u32) {
        self.policy.backing_size(
            self.native_w,
            self.native_h,
            self.effective_scale(),
            self.max_texture,
        )
    }

    /// The supersampling amount, `None` while off.
    pub fn supersample(&self) -> Option<f64> {
        self.supersample
    }

    /// What the canvas renders at, as a multiple of native: the
    /// supersampling amount while it is on, else the resolution scale.
    pub fn effective_scale(&self) -> f64 {
        self.supersample.unwrap_or(self.scale)
    }

    /// Turns supersampling on at `amount` (snapped to the step, within the
    /// range) or off (`None`, or an amount at or below native). Returns
    /// whether the canvas size changes.
    pub fn set_supersample(&mut self, amount: Option<f64>) -> bool {
        let next = amount.and_then(|a| self.policy.clamp_supersample(a));
        let before = self.effective_scale();
        self.supersample = next;
        (self.effective_scale() - before).abs() >= 1e-9
    }

    /// The canvas's layout size or the pixel ratio changed. The default
    /// depends on the size (the pixel budget), so it is worked out again; a
    /// scale the user chose holds unless the canvas grew well past the size
    /// it was chosen at ([`USER_SCALE_GROWTH`]).
    ///
    /// A scale an auto-tuner set ([`Self::set_auto_scale`]) is kept as its
    /// canvas pixels: the new size gets the scale with about as many
    /// ([`Self::scale_for`]). A new pixel ratio (another display: another
    /// budget, maybe another GPU) forgets them.
    pub fn resized(&mut self, native_w: f64, native_h: f64, dpr: f64) {
        let dpr = dpr.max(1.0);
        if dpr != self.dpr {
            self.tuned_pixels = None;
        }
        self.native_w = native_w.max(1.0);
        self.native_h = native_h.max(1.0);
        self.dpr = dpr;
        if !self.apply_user_choice() {
            let scale = match self.tuned_pixels {
                Some(pixels) => self.scale_for(pixels),
                None => self.auto_scale(),
            };
            self.scale = self.lighter(scale);
        }
    }

    /// The scale that gives about `pixels` canvas pixels at the current
    /// size, within the default's limits: under the device ceiling, on the
    /// step (rounded down), not below the minimum effective pixel ratio
    /// (unless the ceiling is), within the range. (Dreidel Derby's
    /// `#scaleFor`.)
    pub fn scale_for(&self, pixels: f64) -> f64 {
        let policy = &self.policy;
        let fit = (pixels.max(0.0) / (self.native_w * self.native_h)).sqrt();
        let steps = policy.steps();
        let stepped = (fit.min(self.cap) * steps).floor() / steps;
        let floor = policy
            .min_scale
            .max((policy.min_effective_dpr / self.dpr).min(self.cap));
        stepped.max(floor).min(policy.max_scale)
    }

    /// An app's auto-tuner (one that moves the canvas scale: see
    /// [`crate::retune_target`]) sets the scale. Ignored while the scale is
    /// the user's. Clamped to the range and the device ceiling, taken as
    /// given otherwise (the tuner picks its own step), and remembered as
    /// canvas pixels for later resizes. Not stored. Returns the scale
    /// applied, or `None` if nothing changed (a user scale, or the same
    /// scale).
    pub fn set_auto_scale(&mut self, scale: f64) -> Option<f64> {
        // Supersampling is the user's choice too: an auto-tuner leaves it.
        if self.user || self.supersample.is_some() || !scale.is_finite() {
            return None;
        }
        let ceiling = self.lighter(self.cap.min(self.policy.max_scale));
        let scale = scale.min(ceiling).max(self.policy.min_scale);
        self.tuned_pixels = Some(self.native_w * self.native_h * scale * scale);
        if (scale - self.scale).abs() < 1e-9 {
            return None;
        }
        self.scale = scale;
        Some(scale)
    }

    /// Forgets the auto-tuner's scale ([`Self::set_auto_scale`]): back to the
    /// policy's default, unless the scale is the user's (an app calls it
    /// when the cost per pixel changes, such as on an anti-aliasing change).
    /// Returns whether the scale changed.
    pub fn clear_auto_scale(&mut self) -> bool {
        self.tuned_pixels = None;
        if self.user {
            return false;
        }
        let auto = self.lighter(self.auto_scale());
        let changed = (auto - self.scale).abs() >= 1e-9;
        self.scale = auto;
        changed
    }

    /// Whether an auto-tuner's scale is in effect.
    pub fn is_auto_tuned(&self) -> bool {
        !self.user && self.tuned_pixels.is_some()
    }

    /// The worker's report on the GPU: its largest texture caps the canvas,
    /// and a software adapter lowers the default. Returns whether the scale
    /// was lowered (the page may say so in its loading log).
    pub fn gpu_info(&mut self, info: &GpuInfo) -> bool {
        self.max_texture = info.max_texture_dim.max(1);
        if info.is_fallback {
            if let Some(start) = self.policy.software_start {
                self.cap = self.cap.min(start);
                let auto = self.auto_scale();
                if !self.user && self.scale > auto {
                    self.scale = auto;
                    return true;
                }
            }
        }
        false
    }

    /// The user moved the slider to `percent`. Returns the new scale (what
    /// to store, with [`Self::native_pixels`]).
    pub fn set_percent(&mut self, percent: f64) -> f64 {
        let percent = if percent.is_finite() && percent != 0.0 {
            percent
        } else {
            100.0
        };
        self.scale = self.policy.from_percent(percent);
        self.user = true;
        self.tuned_pixels = None;
        self.user_choice = Some((self.scale, self.native_pixels()));
        self.scale
    }

    /// Back to the default (the Auto button): forgets the user's scale and
    /// any auto-tuner's. Returns whether the scale changed.
    pub fn use_auto(&mut self) -> bool {
        self.user_choice = None;
        self.user = false;
        self.tuned_pixels = None;
        let auto = self.auto_scale();
        let changed = (auto - self.scale).abs() >= 1e-9;
        self.scale = auto;
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    const FIXTURE: &str = include_str!("../../../fixtures/resolution.json");

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Fixture {
        default_scale: Vec<DefaultCase>,
        backing: Vec<BackingCase>,
        state: Vec<StateCase>,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct DefaultCase {
        css_w: f64,
        css_h: f64,
        dpr: f64,
        #[serde(default)]
        coarse: bool,
        #[serde(default)]
        software: bool,
        #[serde(default)]
        pixel_budget: Option<f64>,
        scale: f64,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct BackingCase {
        native_w: f64,
        native_h: f64,
        scale: f64,
        max_texture: u32,
        size: (u32, u32),
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct StateCase {
        name: String,
        native_w: f64,
        native_h: f64,
        dpr: f64,
        #[serde(default)]
        coarse: bool,
        stored: Option<f64>,
        #[serde(default)]
        stored_pixels: Option<f64>,
        #[serde(default)]
        legacy_stored: bool,
        steps: Vec<Step>,
    }

    #[derive(Deserialize)]
    #[serde(tag = "do", rename_all = "camelCase")]
    enum Step {
        #[serde(rename_all = "camelCase")]
        Expect {
            scale: f64,
            size: (u32, u32),
            #[serde(default)]
            user: Option<bool>,
            #[serde(default)]
            effective: Option<f64>,
        },
        #[serde(rename_all = "camelCase")]
        Supersample { amount: Option<f64>, changed: bool },
        #[serde(rename_all = "camelCase")]
        Resize {
            native_w: f64,
            native_h: f64,
            dpr: f64,
        },
        #[serde(rename_all = "camelCase")]
        GpuInfo {
            is_fallback: bool,
            max_texture_dim: u32,
            lowered: bool,
        },
        #[serde(rename_all = "camelCase")]
        Slider { percent: f64 },
        #[serde(rename_all = "camelCase")]
        AutoScale { scale: f64, applied: Option<f64> },
        #[serde(rename_all = "camelCase")]
        ClearAutoScale { changed: bool },
        #[serde(rename_all = "camelCase")]
        UseAuto { changed: bool },
    }

    fn fixture() -> Fixture {
        serde_json::from_str(FIXTURE).unwrap()
    }

    #[test]
    fn default_scale_matches_the_fixture() {
        for case in fixture().default_scale {
            let policy = ResolutionPolicy {
                pixel_budget: case.pixel_budget.unwrap_or(2_800_000.0),
                ..Default::default()
            };
            let device = DeviceClass {
                coarse: case.coarse,
                software: case.software,
            };
            let got = policy.default_scale(case.css_w, case.css_h, case.dpr, device);
            assert!(
                (got - case.scale).abs() < 1e-9,
                "{}×{} @{} coarse {} software {}: {got} != {}",
                case.css_w,
                case.css_h,
                case.dpr,
                case.coarse,
                case.software,
                case.scale
            );
        }
    }

    #[test]
    fn backing_matches_the_fixture() {
        let policy = ResolutionPolicy::default();
        for case in fixture().backing {
            assert_eq!(
                policy.backing_size(case.native_w, case.native_h, case.scale, case.max_texture),
                case.size,
                "{}×{} × {} (max {})",
                case.native_w,
                case.native_h,
                case.scale,
                case.max_texture
            );
        }
    }

    #[test]
    fn state_sequences_match_the_fixture() {
        for case in fixture().state {
            let device = DeviceClass {
                coarse: case.coarse,
                software: false,
            };
            let mut state = ResolutionState::new(
                ResolutionPolicy::default(),
                case.native_w,
                case.native_h,
                case.dpr,
                device,
                case.stored,
            )
            .with_stored_pixels(if case.legacy_stored {
                None
            } else {
                Some(case.stored_pixels.unwrap_or(case.native_w * case.native_h))
            });
            for (index, step) in case.steps.iter().enumerate() {
                let at = format!("{} step {index}", case.name);
                match *step {
                    Step::Expect {
                        scale,
                        size,
                        user,
                        effective,
                    } => {
                        assert!((state.scale() - scale).abs() < 1e-9, "{at}: scale");
                        assert_eq!(state.backing(), size, "{at}: size");
                        if let Some(user) = user {
                            assert_eq!(state.is_user(), user, "{at}: user");
                        }
                        let effective = effective.unwrap_or(scale);
                        assert!(
                            (state.effective_scale() - effective).abs() < 1e-9,
                            "{at}: effective"
                        );
                    }
                    Step::Supersample { amount, changed } => {
                        assert_eq!(state.set_supersample(amount), changed, "{at}: changed");
                    }
                    Step::Resize {
                        native_w,
                        native_h,
                        dpr,
                    } => state.resized(native_w, native_h, dpr),
                    Step::GpuInfo {
                        is_fallback,
                        max_texture_dim,
                        lowered,
                    } => {
                        let got = state.gpu_info(&GpuInfo {
                            is_fallback,
                            max_texture_dim,
                        });
                        assert_eq!(got, lowered, "{at}: lowered");
                    }
                    Step::Slider { percent } => {
                        state.set_percent(percent);
                    }
                    Step::AutoScale { scale, applied } => {
                        let got = state.set_auto_scale(scale);
                        assert_eq!(
                            got.map(|s| (s * 1e9).round()),
                            applied.map(|s| (s * 1e9).round()),
                            "{at}: applied"
                        );
                    }
                    Step::ClearAutoScale { changed } => {
                        assert_eq!(state.clear_auto_scale(), changed, "{at}: changed");
                    }
                    Step::UseAuto { changed } => {
                        assert_eq!(state.use_auto(), changed, "{at}: changed");
                    }
                }
            }
        }
    }

    #[test]
    fn stored_values() {
        let policy = ResolutionPolicy::default();
        assert_eq!(policy.parse_stored("0.80"), Some(0.8));
        assert_eq!(policy.parse_stored("0.3"), Some(0.5));
        assert_eq!(policy.parse_stored("7"), Some(1.0));
        assert_eq!(policy.parse_stored("x"), None);
        assert_eq!(policy.parse_stored(""), None);
        assert_eq!(policy.parse_stored("NaN"), None);
        assert_eq!(ResolutionPolicy::format_stored(0.8), "0.80");
        assert_eq!(ResolutionPolicy::format_stored(0.65), "0.65");
        assert_eq!(ResolutionPolicy::percent(0.6), 60);
        assert_eq!(ResolutionPolicy::percent(0.55), 55);
    }

    #[test]
    fn the_documented_example() {
        // 1200 × 897 CSS pixels at a ratio of 2 → 4.3 million native → 80%.
        let policy = ResolutionPolicy::default();
        let scale = policy.default_scale(1200.0, 897.0, 2.0, DeviceClass::default());
        assert!((scale - 0.8).abs() < 1e-12);
        // Dreidel Derby's 2.0 MP budget.
        let dreidel = ResolutionPolicy {
            pixel_budget: 2_000_000.0,
            ..policy
        };
        let scale = dreidel.default_scale(1200.0, 897.0, 2.0, DeviceClass::default());
        assert!((scale - 0.65).abs() < 1e-12);
    }
}
