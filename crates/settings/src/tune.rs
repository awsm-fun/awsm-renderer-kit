//! The resolution auto-tuner's policy: from the stats reports (GPU time per
//! frame, frame rate, refresh period), which lever to move and how far. Pure
//! and clock-free (the caller passes `now`), so it is unit-tested natively,
//! and its JS twin (`js/tune.js`, `TunePolicy`) runs the same steps against
//! the same fixture (`fixtures/tune.json`). The page adapters wire it to the
//! Settings: [`crate::SettingsPanel::auto_tune`] here, `Tuner` in `js/tune.js`.
//!
//! **What it is for: at least 60 fps, with headroom, and then the sharpest
//! picture that fits.** A frame over budget is worse than a softer one
//! (queued frames are input lag), so it lowers as soon as the figures say
//! so, and raises only when a model of the cost says the raised picture
//! still fits, at a moment the app says a hitch is fine.
//!
//! - **The budget** is the frame interval of the slowest rate at or above
//!   60 fps that divides the refresh ([`frame_interval`]: 60 Hz 16.7 ms,
//!   120 Hz 16.7, 144 Hz 13.9, 110 Hz 9.1, 240 Hz 16.7), which is what a frame
//!   pacer should present at. A refresh slower than 60 Hz is never believed:
//!   a GPU that cannot keep up holds the page's own frames back too (Safari
//!   and Chrome on phones both do), so a phone drawing 25 fps measures its
//!   display as 25 Hz and would meet that "budget".
//! - **Lower** after two reports over [`GPU_OVER`] of the budget, or over
//!   [`GPU_AIM`] with the frame rate under [`FPS_MISS_SHARE`] of its target
//!   (a one-second mean near the budget hides the frames over it), to
//!   [`GPU_AIM`], as if the cost went with the pixel count (it does not
//!   quite, so this errs low). The GPU time is `None` for a report without a
//!   fresh GPU sample (awsm-renderer-stats 0.1.8): then only the frame rate
//!   counts, under [`NO_TIMING_FPS_SHARE`] of its target.
//! - **A capped frame rate is not the GPU's.** If lowering on the frame rate
//!   twice gains no frame rate (a throttled or background-limited page, a
//!   50 Hz display, a 30 fps cap), the levers go back and the frame rate
//!   alone moves nothing more, nor counts toward the last resort, until the
//!   canvas size, the mode or the cost changes.
//! - **Raise** when the cost at the raised scale, predicted with a fixed
//!   share of the frame that does not depend on the pixel count (shadows,
//!   culling, the fixed passes), stays within [`GPU_AIM`]; at a good moment
//!   also within [`GPU_AIM`] of the dearer moments' cost (play read dearer
//!   than the menu: [`TunePolicy`] keeps the latest settled reading of
//!   each); only for a gain worth a canvas resize (about [`RAISE_MIN_GAIN`]);
//!   only on a settled reading (within [`SETTLE_SHARE`] of the report
//!   before: the stats smooth the GPU time, so after a resize it lags); never
//!   in the first [`RAISE_WARMUP_MS`] of a scene; only when the app says it
//!   is a good moment (`may_raise`: between rounds, a title screen, the
//!   Settings open; and for [`RAISE_NOW_MS`] after Auto), because a canvas
//!   resize hitches and resets TAA's history. The fixed share is learned from
//!   the report that moved the canvas and the first settled one after it, at
//!   the same TAA scale and the same kind of moment, recent; else
//!   [`RAISE_FIXED_SHARE`].
//! - **No oscillation.** A scale that went over budget caps raises for
//!   [`FAILED_TTL_MS`] (a spike passes; a scale that fails again is caught
//!   again) at `failed × sqrt(GPU_AIM / GPU_OVER)`, on the grid. A raise is
//!   checked: two settled readings over [`RAISE_CHECK`] take it back, and it
//!   counts as failed.
//! - **The levers**, under a TAA mode: a canvas above native comes down to
//!   native first (that extra is the luxury); then TAA's internal render
//!   scale, from the mode's own down to [`TAA_MIN_SCALE`] (no compile, no
//!   history reset); then the canvas below native. Raising goes back up in
//!   the reverse order. So the canvas is never stretched below native while
//!   TAA still has a lever of its own. Without TAA the canvas is the only
//!   lever.
//! - The first move after start (and after Auto, a mode or a cost change)
//!   goes straight to where the figures point; later ones move at most
//!   [`TUNE_MAX_STEP`]. Nothing is judged for [`TUNE_WARMUP_MS`] after the
//!   scene is on screen, nor for [`TUNE_GAP_MS`] after a change.
//! - **A user's resolution is never moved.** If the figures say it is well
//!   off (too heavy, or with room for a much sharper picture), the outcome
//!   carries [`Advice`], once per choice.
//! - **The last resort**: every lever at its floor and the frame still
//!   missing the budget for [`STRUGGLE_REPORTS`] reports in a row: the
//!   outcome carries [`Struggle`], once (an app may switch to lighter
//!   graphics, then call the adapter's "cost changed").

use serde::{Deserialize, Serialize};

/// The longest refresh period believed, and the one assumed until one is
/// measured (60 Hz; see the module docs).
pub const SLOWEST_REFRESH_MS: f64 = 1000.0 / 60.0;
/// Over this share of the budget, two reports in a row: lower.
pub const GPU_OVER: f64 = 0.88;
/// Where a move aims: this share of the budget.
pub const GPU_AIM: f64 = 0.75;
/// Under this share, a user's resolution may get "sharper" advice.
pub const GPU_UNDER: f64 = 0.62;
/// Two settled readings over this share after a raise take it back.
pub const RAISE_CHECK: f64 = 0.82;
/// Over [`GPU_AIM`] with the frame rate under this share of its target, two
/// reports in a row: lower (frames are being missed).
pub const FPS_MISS_SHARE: f64 = 0.95;
/// Without a GPU figure: a frame rate under this share of its target is over
/// budget (lowered by [`NO_TIMING_FACTOR`]).
pub const NO_TIMING_FPS_SHARE: f64 = 0.85;
pub const NO_TIMING_FACTOR: f64 = 0.9;
/// A lowering on the frame rate gained frame rate if it rose by this factor.
pub const RATE_CAP_GAIN: f64 = 1.03;
/// The most one move changes a scale, after the first.
pub const TUNE_MAX_STEP: f64 = 0.15;
/// After a change: let the figures settle (ms).
pub const TUNE_GAP_MS: f64 = 3000.0;
/// After the scene is on screen (ms).
pub const TUNE_WARMUP_MS: f64 = 2500.0;
/// After the scene is on screen, before anything is raised (ms): its first
/// seconds read light (Dreidel Derby's title, 2026-12-04: 7.9 ms at 100%
/// five seconds in, 9.5–10.7 settled; raised on the early reading, 145%
/// ended at 14–15 ms).
pub const RAISE_WARMUP_MS: f64 = 8000.0;
/// After Auto, raising needs no good moment for this long (ms).
pub const RAISE_NOW_MS: f64 = 15_000.0;
/// A scale that went over budget caps raises for this long (ms).
pub const FAILED_TTL_MS: f64 = 180_000.0;
/// TAA's lowest render scale.
pub const TAA_MIN_SCALE: f64 = 0.5;
/// The share of the frame's GPU time taken as not depending on the pixel
/// count, until two measurements say better. Measured on an M1 Max at
/// 1536x864 (Dreidel Derby, 2026-12-04): about 6 ms fixed of 9–10.
pub const RAISE_FIXED_SHARE: f64 = 0.4;
/// A canvas raise must gain at least this share of the scale (or two steps,
/// if that is less): a resize hitches, a small gain is not worth it.
pub const RAISE_MIN_GAIN: f64 = 0.1;
/// A reading is settled when it is within this share of the report before.
/// awsm-renderer-stats smooths the GPU time (EMA 0.35 a window), so right
/// after a resize it lags: a step of x still leaves about 1.9x to go, and 2%
/// leaves under 4% (4% let a reading 7% short through, and 145% overshot to
/// 14.6 ms on an M1 Max, 2026-12-04). Only a settled reading raises or
/// teaches; lowering does not wait.
pub const SETTLE_SHARE: f64 = 0.02;
/// A measured pair this recent (ms) teaches the fixed share ...
pub const LEARN_WINDOW_MS: f64 = 30_000.0;
/// ... when its pixel counts differ by at least this share ...
pub const LEARN_MIN_SPREAD: f64 = 0.1;
/// ... and it is taken as at most this (a share too high raises too far; a
/// reading still settling teaches one: on an M1 Max the real share was about
/// 0.4–0.6).
pub const LEARN_MAX_SHARE: f64 = 0.6;
/// How much dearer play reads than a good moment is believed for this long
/// (ms), and at most this ratio.
pub const MOMENT_WINDOW_MS: f64 = 300_000.0;
pub const MOMENT_MAX_RATIO: f64 = 3.0;
/// Advice on a user's resolution: the same reading this many reports in a
/// row, and for "sharper", at least [`ADVICE_GAP`] more scale to gain.
pub const ADVICE_REPORTS: u32 = 3;
pub const ADVICE_GAP: f64 = 0.15;
/// The last resort: this many reports in a row at the floor, missing the
/// budget. Missing it: without a GPU figure, the frame rate under
/// [`STRUGGLE_FPS_SHARE`] of its target (not once it is known to be capped
/// by something else); with it, the GPU over the budget AND the frame rate
/// under [`STRUGGLE_FPS_SHARE_TIMED`] (GPU timing alone can be noisy).
pub const STRUGGLE_REPORTS: u32 = 8;
pub const STRUGGLE_FPS_SHARE: f64 = 0.8;
pub const STRUGGLE_FPS_SHARE_TIMED: f64 = 0.92;

/// A measured refresh period, as believed: at most [`SLOWEST_REFRESH_MS`].
fn believed(refresh_ms: Option<f64>) -> f64 {
    refresh_ms
        .filter(|ms| ms.is_finite() && *ms > 0.0)
        .unwrap_or(SLOWEST_REFRESH_MS)
        .min(SLOWEST_REFRESH_MS)
}

/// Refreshes per frame for a measured refresh period (`None`: not measured
/// yet): the slowest rate at or above 60 fps that divides the refresh (1 at
/// 60–119 Hz, 2 at 120–179 Hz, 4 at 240 Hz, 6 at 360 Hz). A frame pacer
/// should present at this interval, and the budget is that many refreshes.
pub fn frame_interval(refresh_ms: Option<f64>) -> u32 {
    let refresh = believed(refresh_ms);
    ((SLOWEST_REFRESH_MS / refresh + 0.02).floor() as u32).max(1)
}

/// The frame budget (ms) for a measured refresh period:
/// [`frame_interval`] refreshes.
pub fn frame_budget(refresh_ms: Option<f64>) -> f64 {
    believed(refresh_ms) * f64::from(frame_interval(refresh_ms))
}

/// The figures of one stats report (`FrameReport::summary` of
/// awsm-renderer-stats: skip reports that still have a `status`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TuneSummary {
    /// GPU time per frame; `None` without timestamp queries, or for a report
    /// without a fresh GPU sample.
    #[serde(default)]
    pub gpu_ms: Option<f64>,
    #[serde(default)]
    pub fps: Option<f64>,
    /// The display's refresh period, as measured.
    #[serde(default)]
    pub refresh_ms: Option<f64>,
}

/// What the tuner reads from the Settings at each report
/// (`SettingsPanel` / `settings.tuneView()` build it).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TuneView {
    /// The canvas scale in effect.
    pub scale: f64,
    /// The policy's floor and step.
    pub min_scale: f64,
    pub step: f64,
    /// The most the tuner may set ([`crate::ResolutionState::tune_ceiling`]).
    pub tune_ceiling: f64,
    /// The top of the user's range ([`crate::ResolutionState::ceiling`]).
    pub ceiling: f64,
    /// The scale is the user's: never moved, advice only.
    pub user: bool,
    /// The mode's own TAA render scale; `None` without TAA.
    pub taa_scale: Option<f64>,
    /// The canvas's native pixels (before the scale).
    pub native_pixels: f64,
}

/// What to do after a report. Every field may be empty.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TuneOutcome {
    /// Set the canvas scale (`set_auto_scale`).
    pub canvas: Option<f64>,
    /// Post `taa-scale` with this render scale.
    pub taa: Option<f64>,
    /// A user's resolution looks well off.
    pub advice: Option<Advice>,
    /// Still too slow with every lever at its floor (once).
    pub struggling: Option<Struggle>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AdviceKind {
    /// Too heavy to hold the frame rate.
    Slow,
    /// Room for a much sharper picture.
    Sharper,
}

/// A user's resolution that the figures say is well off.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Advice {
    pub kind: AdviceKind,
    /// The user's scale.
    pub scale: f64,
    /// About what would fit.
    pub suggested: f64,
}

/// The figures when the last resort fired.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Struggle {
    pub gpu_ms: Option<f64>,
    pub fps: Option<f64>,
    pub budget: f64,
}

/// One measurement: canvas pixels (absolute), at a TAA scale, in a kind of
/// moment (`may_raise`), cost.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sample {
    at: f64,
    pixels: f64,
    taa: Option<f64>,
    quiet: bool,
    ms: f64,
}

/// A scale that went over budget, and when.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Failed {
    scale: f64,
    at: f64,
}

/// Lowering on the frame rate, until it shows it helps: where the levers
/// were, and the frame rate at the last such lowering.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Probe {
    canvas: f64,
    taa: Option<f64>,
    fps: Option<f64>,
    misses: u32,
    pending: bool,
}

/// The tuner's state (see the module docs). `Default` is a fresh one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TunePolicy {
    ready_at: Option<f64>,
    /// Nothing is judged until [`TUNE_GAP_MS`] after this.
    tuned_at: f64,
    /// Reports over budget in a row.
    over_count: u32,
    /// The TAA render scale asked of the worker; `None`: the mode's own.
    taa_scale: Option<f64>,
    /// The first move is made (unbounded; later ones are stepped).
    calibrated: bool,
    /// After Auto: raising needs no good moment until then.
    raise_until: Option<f64>,
    /// A raise awaits its check: settled readings over [`RAISE_CHECK`] so far.
    checking: Option<u32>,
    /// The GPU time of the report before (for [`SETTLE_SHARE`]).
    last_gpu: Option<f64>,
    failed_canvas: Option<Failed>,
    failed_taa: Option<Failed>,
    /// The measurement at the last canvas move, until the next settled one.
    moved_at: Option<Sample>,
    /// Before and after a canvas move: the line the fixed share comes from.
    pair: Option<(Sample, Sample)>,
    /// The latest settled reading at a good moment, and at another (play).
    quiet_ref: Option<Sample>,
    busy_ref: Option<Sample>,
    probe: Option<Probe>,
    /// The frame rate is capped by something else (see the module docs).
    rate_capped: bool,
    struggle_count: u32,
    struggled: bool,
    /// The same reading, reports in a row.
    advice: Option<(AdviceKind, u32)>,
    /// Advice given for this choice.
    advised: bool,
}

/// `scale` rounded down to the step (float error forgiven).
fn on_grid(scale: f64, step: f64) -> f64 {
    let steps = (1.0 / step).round().max(1.0);
    (scale * steps + 1e-9).floor() / steps
}

/// A failed scale, while it is remembered.
fn live(failed: Option<Failed>, now: f64) -> Option<f64> {
    failed
        .filter(|f| now - f.at <= FAILED_TTL_MS)
        .map(|f| f.scale)
}

/// `scale` failed at `now` (the lower of it and a live earlier failure).
fn fail(failed: Option<Failed>, scale: f64, now: f64) -> Option<Failed> {
    let scale = live(failed, now).map_or(scale, |f| f.min(scale));
    Some(Failed { scale, at: now })
}

/// Not back up to a failed scale: under it by the room between the aim and
/// the lowering line.
fn cap(failed: Option<Failed>, now: f64, step: f64) -> f64 {
    live(failed, now).map_or(f64::INFINITY, |f| {
        on_grid(f * (GPU_AIM / GPU_OVER).sqrt(), step)
    })
}

impl TunePolicy {
    pub fn new() -> Self {
        Self::default()
    }

    /// The scene is on screen, after start-up and after every reload: the
    /// warm-ups start again.
    pub fn ready(&mut self, now: f64) {
        self.ready_at = Some(now);
        self.restart(now);
    }

    /// The TAA render scale the tuner has asked for; `None`: the mode's own.
    pub fn taa_scale(&self) -> Option<f64> {
        self.taa_scale
    }

    /// Judge afresh from `now` on (the page became visible again, a mode's
    /// pipelines are compiled).
    pub fn restart(&mut self, now: f64) {
        self.struggle_count = 0;
        self.over_count = 0;
        self.advice = None;
        self.last_gpu = None;
        self.probe = None;
        self.tuned_at = now;
    }

    /// The canvas's size changed (a window resize, another display): the new
    /// size is measured afresh, and scales that failed at the old one may be
    /// tried again.
    pub fn resized(&mut self, now: f64) {
        self.advised = false;
        self.failed_canvas = None;
        self.failed_taa = None;
        self.rate_capped = false;
        self.restart(now);
    }

    /// The user moved the slider.
    pub fn user_chose(&mut self, now: f64) {
        self.advised = false;
        self.restart(now);
    }

    /// Another anti-aliasing mode: another cost per pixel. Tune afresh (the
    /// app clears the auto scale; the worker builds the new mode at its own
    /// render scale). Call [`Self::restart`] again when its pipelines are
    /// compiled.
    pub fn mode_changed(&mut self, now: f64) {
        self.taa_scale = None;
        self.calibrated = false;
        self.advised = false;
        self.checking = None;
        self.failed_canvas = None;
        self.failed_taa = None;
        self.moved_at = None;
        self.pair = None;
        self.quiet_ref = None;
        self.busy_ref = None;
        self.rate_capped = false;
        self.restart(now);
    }

    /// The app changed what a frame costs (lighter graphics, another kind of
    /// scene): tune afresh from the default. Returns whether the TAA render
    /// scale was the tuner's: then post the mode's own again.
    pub fn cost_changed(&mut self, now: f64) -> bool {
        let had_taa = self.taa_scale.is_some();
        self.mode_changed(now);
        had_taa
    }

    /// The Auto button: [`Self::cost_changed`], and raising needs no good
    /// moment for [`RAISE_NOW_MS`] (the user asked).
    pub fn recalibrate(&mut self, now: f64) -> bool {
        let had_taa = self.cost_changed(now);
        self.raise_until = Some(now + RAISE_NOW_MS);
        had_taa
    }

    /// A stats report. `may_raise`: a good moment to raise (a canvas resize
    /// hitches). Skip reports while the page is hidden.
    pub fn report(
        &mut self,
        now: f64,
        summary: &TuneSummary,
        view: &TuneView,
        may_raise: bool,
    ) -> TuneOutcome {
        let mut out = TuneOutcome::default();
        let Some(ready_at) = self.ready_at else {
            return out;
        };
        if now - ready_at < TUNE_WARMUP_MS {
            return out;
        }
        let (gpu, fps) = (summary.gpu_ms, summary.fps);
        let settled = match (gpu, self.last_gpu) {
            (Some(gpu), Some(last)) => (gpu - last).abs() <= SETTLE_SHARE * gpu,
            _ => false,
        };
        self.last_gpu = gpu;
        if now - self.tuned_at < TUNE_GAP_MS {
            return out;
        }
        let budget = frame_budget(summary.refresh_ms);
        let target = 1000.0 / budget;
        let taa = view.taa_scale.map(|own| self.taa_scale.unwrap_or(own));
        out.struggling = self.judge_struggle(summary, budget, view, taa);
        if view.user {
            out.advice = self.advise(summary, budget, view, may_raise);
            return out;
        }
        // A lowering on the frame rate that gained none, twice: something
        // else caps the rate. The levers go back.
        if let Some(mut probe) = self.probe.filter(|p| p.pending) {
            probe.pending = false;
            let gained = matches!((fps, probe.fps), (Some(now_fps), Some(was)) if now_fps > was * RATE_CAP_GAIN);
            if gained {
                self.probe = None;
            } else {
                probe.misses += 1;
                self.probe = Some(probe);
                if probe.misses >= 2 {
                    self.probe = None;
                    self.rate_capped = true;
                    if (view.scale - probe.canvas).abs() >= 0.01 {
                        self.move_canvas(probe.canvas, now, &mut out);
                    }
                    if let (Some(was), Some(current)) = (probe.taa, taa) {
                        if (current - was).abs() >= 0.01 {
                            self.move_taa(was, now, &mut out);
                        }
                    }
                    return out;
                }
            }
        }
        let raise_ok = may_raise || self.raise_until.is_some_and(|until| now <= until);
        let sample = gpu.filter(|_| settled).map(|ms| Sample {
            at: now,
            pixels: view.native_pixels * view.scale * view.scale,
            taa,
            quiet: may_raise,
            ms,
        });
        self.learn(sample);
        let mut lower = None;
        let mut by_fps = false;
        match gpu {
            // No GPU figure (no timestamp queries, or none fresh): the frame
            // rate.
            None => {
                let over =
                    !self.rate_capped && fps.is_some_and(|fps| fps < target * NO_TIMING_FPS_SHARE);
                self.over_count = if over { self.over_count + 1 } else { 0 };
                if self.over_count >= 2 {
                    lower = Some(NO_TIMING_FACTOR);
                    by_fps = true;
                }
            }
            Some(gpu) => {
                let heavy = gpu > budget * GPU_OVER;
                let missing = !self.rate_capped
                    && gpu > budget * GPU_AIM
                    && fps.is_some_and(|fps| fps < target * FPS_MISS_SHARE);
                self.over_count = if heavy || missing {
                    self.over_count + 1
                } else {
                    0
                };
                if self.over_count >= 2 {
                    lower = Some((budget * GPU_AIM / gpu).sqrt());
                    by_fps = !heavy;
                }
            }
        }
        // A raise is checked: two settled readings over RAISE_CHECK take it
        // back.
        if let (None, Some(count), true, Some(gpu)) = (lower, self.checking, settled, gpu) {
            if gpu > budget * RAISE_CHECK {
                self.checking = Some(count + 1);
                if count + 1 >= 2 {
                    lower = Some((budget * GPU_AIM / gpu).sqrt());
                }
            } else {
                self.checking = None;
            }
        }
        let warm = now - ready_at >= RAISE_WARMUP_MS;
        if let Some(factor) = lower {
            self.over_count = 0;
            self.checking = None;
            let before = (view.scale, taa);
            self.lower(factor, now, view, taa, &mut out);
            if by_fps && (out.canvas.is_some() || out.taa.is_some()) {
                let mut probe = self.probe.unwrap_or(Probe {
                    canvas: before.0,
                    taa: before.1,
                    fps: None,
                    misses: 0,
                    pending: false,
                });
                probe.fps = fps;
                probe.pending = true;
                self.probe = Some(probe);
            }
        } else if let (Some(gpu), true, true, true, None) =
            (gpu, raise_ok, settled, warm, self.checking)
        {
            self.raise_until = None;
            self.raise(gpu, budget, now, view, taa, may_raise, &mut out);
            if out.canvas.is_some() || out.taa.is_some() {
                self.checking = Some(0);
            }
        }
        if out.canvas.is_some() {
            self.moved_at = sample;
        }
        out
    }

    // ── private ──

    /// `next` from `current`: unbounded before the first move, then at most
    /// [`TUNE_MAX_STEP`]; on the grid, rounded down (a raise then stays
    /// within the aim, a lowering goes at least a step).
    fn stepped(&self, current: f64, next: f64, step: f64) -> f64 {
        let next = if self.calibrated {
            next.max(current - TUNE_MAX_STEP)
                .min(current + TUNE_MAX_STEP)
        } else {
            next
        };
        on_grid(next, step)
    }

    fn move_canvas(&mut self, scale: f64, now: f64, out: &mut TuneOutcome) {
        out.canvas = Some(scale);
        self.calibrated = true;
        self.tuned_at = now;
    }

    fn move_taa(&mut self, scale: f64, now: f64, out: &mut TuneOutcome) {
        self.taa_scale = Some(scale);
        out.taa = Some(scale);
        self.calibrated = true;
        self.tuned_at = now;
    }

    fn lower(
        &mut self,
        factor: f64,
        now: f64,
        view: &TuneView,
        taa: Option<f64>,
        out: &mut TuneOutcome,
    ) {
        let scale = view.scale;
        if let (Some(own), Some(current)) = (view.taa_scale, taa) {
            // A canvas above native comes back down to native first: that
            // extra is the luxury, and per millisecond it gives more samples
            // than a larger canvas TAA upscales to.
            if scale > 1.0 + 1e-3 {
                let target = self.stepped(scale, scale * factor, view.step).max(1.0);
                if scale - target >= 0.01 {
                    self.failed_canvas = fail(self.failed_canvas, scale, now);
                    self.move_canvas(target, now, out);
                    return;
                }
            }
            // Then TAA's own render scale, down to its floor.
            if current > TAA_MIN_SCALE + 1e-3 {
                let target = self
                    .stepped(current, current * factor, view.step)
                    .max(TAA_MIN_SCALE)
                    .min(own);
                if current - target >= 0.01 {
                    self.failed_taa = fail(self.failed_taa, current, now);
                    self.move_taa(target, now, out);
                    return;
                }
            }
            // TAA already at its floor: the canvas, below native.
        }
        let target = self
            .stepped(scale, scale * factor, view.step)
            .max(view.min_scale)
            .min(view.tune_ceiling);
        if scale - target >= 0.01 {
            self.failed_canvas = fail(self.failed_canvas, scale, now);
            self.move_canvas(target, now, out);
        }
    }

    /// Where a raise from `current` (costing `gpu`) aims: the scale whose
    /// predicted cost is `aim`, with `share` of `gpu` fixed.
    fn raise_to(&self, current: f64, gpu: f64, aim: f64, share: f64, step: f64) -> f64 {
        let room = ((aim / gpu - share) / (1.0 - share)).max(0.0);
        self.stepped(current, current * room.sqrt(), step)
    }

    #[allow(clippy::too_many_arguments)]
    fn raise(
        &mut self,
        gpu: f64,
        budget: f64,
        now: f64,
        view: &TuneView,
        taa: Option<f64>,
        quiet: bool,
        out: &mut TuneOutcome,
    ) {
        let aim = budget * GPU_AIM;
        if !(gpu > 0.0 && gpu < aim) {
            return;
        }
        if let (Some(own), Some(current)) = (view.taa_scale, taa) {
            // TAA's own lever first, back toward the mode's scale (no resize,
            // no hitch: any gain is worth it). The canvas only with it back.
            if current < own - 1e-3 {
                let target = self
                    .raise_to(current, gpu, aim, RAISE_FIXED_SHARE, view.step)
                    .min(own)
                    .min(cap(self.failed_taa, now, view.step));
                if target - current >= 0.01 {
                    self.move_taa(target, now, out);
                }
                return;
            }
        }
        let scale = view.scale;
        let share = self.fixed_share(gpu, now, taa, quiet);
        // At a good moment, room for the dearer moments too.
        let room_aim = if quiet {
            aim / self.busy_ratio(now, taa)
        } else {
            aim
        };
        let target = self
            .raise_to(scale, gpu, room_aim, share, view.step)
            .min(view.tune_ceiling)
            .min(cap(self.failed_canvas, now, view.step));
        let gain = (scale * RAISE_MIN_GAIN).min(2.0 * view.step);
        if target - scale >= gain - 1e-9 {
            self.move_canvas(target, now, out);
        }
    }

    /// Keeps the latest settled reading of each kind of moment; the first
    /// settled measurement after a canvas move, with the (settled) one at
    /// the move, makes the pair [`Self::fixed_share`] reads: if nothing else
    /// changed (the TAA scale, the kind of moment), the pixels did, and not
    /// too long after.
    fn learn(&mut self, sample: Option<Sample>) {
        if let Some(sample) = sample {
            if sample.quiet {
                self.quiet_ref = Some(sample);
            } else {
                self.busy_ref = Some(sample);
            }
        }
        let (Some(before), Some(after)) = (self.moved_at, sample) else {
            return;
        };
        self.moved_at = None;
        let spread = (after.pixels - before.pixels).abs();
        if after.at - before.at <= LEARN_WINDOW_MS
            && before.taa == after.taa
            && before.quiet == after.quiet
            && spread >= LEARN_MIN_SPREAD * after.pixels.max(before.pixels)
        {
            self.pair = Some((before, after));
        }
    }

    /// The share of `gpu` that does not depend on the pixel count: from a
    /// recent measured pair at this TAA scale and this kind of moment, else
    /// [`RAISE_FIXED_SHARE`].
    fn fixed_share(&self, gpu: f64, now: f64, taa: Option<f64>, quiet: bool) -> f64 {
        if let Some((a, b)) = self.pair {
            let per_pixel = (b.ms - a.ms) / (b.pixels - a.pixels);
            if b.taa == taa
                && b.quiet == quiet
                && now - b.at <= LEARN_WINDOW_MS
                && per_pixel.is_finite()
                && per_pixel > 0.0
            {
                let fixed = b.ms - per_pixel * b.pixels;
                return (fixed / gpu).clamp(0.0, LEARN_MAX_SHARE);
            }
        }
        RAISE_FIXED_SHARE
    }

    /// How much dearer the other moments (play) are than the good ones (a
    /// menu) at the same pixels: the latest settled reading of each, at this
    /// TAA scale, recent; the quiet one carried to the busy one's pixels with
    /// [`RAISE_FIXED_SHARE`]. 1 when unknown or cheaper.
    fn busy_ratio(&self, now: f64, taa: Option<f64>) -> f64 {
        let (Some(q), Some(b)) = (self.quiet_ref, self.busy_ref) else {
            return 1.0;
        };
        if q.taa != taa
            || b.taa != taa
            || now - q.at > MOMENT_WINDOW_MS
            || now - b.at > MOMENT_WINDOW_MS
        {
            return 1.0;
        }
        let quiet_there =
            q.ms * (RAISE_FIXED_SHARE + (1.0 - RAISE_FIXED_SHARE) * b.pixels / q.pixels);
        (b.ms / quiet_there).clamp(1.0, MOMENT_MAX_RATIO)
    }

    /// The last resort (see the module docs).
    fn judge_struggle(
        &mut self,
        summary: &TuneSummary,
        budget: f64,
        view: &TuneView,
        taa: Option<f64>,
    ) -> Option<Struggle> {
        if self.struggled {
            return None;
        }
        let at_floor = view.scale <= view.min_scale + 1e-3
            && taa.is_none_or(|scale| scale <= TAA_MIN_SCALE + 1e-3);
        let target = 1000.0 / budget;
        let missing = match (summary.fps, summary.gpu_ms) {
            (Some(fps), None) => !self.rate_capped && fps < target * STRUGGLE_FPS_SHARE,
            (Some(fps), Some(gpu)) => gpu > budget && fps < target * STRUGGLE_FPS_SHARE_TIMED,
            (None, _) => false,
        };
        self.struggle_count = if at_floor && missing {
            self.struggle_count + 1
        } else {
            0
        };
        if self.struggle_count < STRUGGLE_REPORTS {
            return None;
        }
        self.struggled = true;
        Some(Struggle {
            gpu_ms: summary.gpu_ms,
            fps: summary.fps,
            budget,
        })
    }

    /// A user's resolution: advice if it is well off, after
    /// [`ADVICE_REPORTS`] of the same reading in a row. Room for more is
    /// only judged at a good moment, as raising is.
    fn advise(
        &mut self,
        summary: &TuneSummary,
        budget: f64,
        view: &TuneView,
        may_raise: bool,
    ) -> Option<Advice> {
        if self.advised {
            return None;
        }
        let scale = view.scale;
        let mut kind = None;
        let mut factor = 1.0;
        if let Some(gpu) = summary.gpu_ms {
            factor = (budget * GPU_AIM / gpu).sqrt();
            if gpu > budget * GPU_OVER {
                kind = Some(AdviceKind::Slow);
            } else if may_raise
                && gpu < budget * GPU_UNDER
                && (scale * factor).min(view.ceiling) >= scale + ADVICE_GAP
            {
                kind = Some(AdviceKind::Sharper);
            }
        } else if !self.rate_capped
            && summary
                .fps
                .is_some_and(|fps| fps < 1000.0 / budget * NO_TIMING_FPS_SHARE)
        {
            kind = Some(AdviceKind::Slow);
            factor = NO_TIMING_FPS_SHARE;
        }
        let Some(kind) = kind else {
            self.advice = None;
            return None;
        };
        let count = match self.advice {
            Some((last, count)) if last == kind => count + 1,
            _ => 1,
        };
        self.advice = Some((kind, count));
        if count < ADVICE_REPORTS {
            return None;
        }
        self.advised = true;
        let suggested = on_grid(scale * factor, view.step)
            .max(view.min_scale)
            .min(view.ceiling);
        Some(Advice {
            kind,
            scale,
            suggested,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    const FIXTURE: &str = include_str!("../../../fixtures/tune.json");

    #[derive(Deserialize)]
    struct Fixture {
        cases: Vec<Case>,
    }

    #[derive(Deserialize)]
    struct Case {
        name: String,
        view: TuneView,
        steps: Vec<Step>,
    }

    #[derive(Deserialize)]
    #[serde(tag = "do", rename_all = "camelCase")]
    enum Step {
        Ready {
            now: f64,
        },
        #[serde(rename_all = "camelCase")]
        Report {
            now: f64,
            summary: TuneSummary,
            #[serde(default)]
            may_raise: bool,
            /// Overrides of the view for this and later reports.
            #[serde(default)]
            view: Option<serde_json::Value>,
            #[serde(default)]
            expect: Expect,
        },
        Resized {
            now: f64,
        },
        UserChose {
            now: f64,
        },
        ModeChanged {
            now: f64,
            view: Option<serde_json::Value>,
        },
        #[serde(rename_all = "camelCase")]
        Recalibrate {
            now: f64,
            view: Option<serde_json::Value>,
            reset_taa: bool,
        },
        #[serde(rename_all = "camelCase")]
        CostChanged {
            now: f64,
            view: Option<serde_json::Value>,
            reset_taa: bool,
        },
    }

    #[derive(Deserialize, Default)]
    #[serde(rename_all = "camelCase")]
    struct Expect {
        #[serde(default)]
        canvas: Option<f64>,
        #[serde(default)]
        taa: Option<f64>,
        #[serde(default)]
        advice: Option<ExpectAdvice>,
        #[serde(default)]
        struggling: bool,
    }

    #[derive(Deserialize)]
    struct ExpectAdvice {
        kind: AdviceKind,
        suggested: f64,
    }

    fn merge(view: &mut TuneView, patch: &Option<serde_json::Value>) {
        if let Some(patch) = patch {
            let mut value = serde_json::to_value(*view).unwrap();
            for (key, field) in patch.as_object().unwrap() {
                value[key] = field.clone();
            }
            *view = serde_json::from_value(value).unwrap();
        }
    }

    fn same(a: Option<f64>, b: Option<f64>) -> bool {
        match (a, b) {
            (None, None) => true,
            (Some(a), Some(b)) => (a - b).abs() < 1e-9,
            _ => false,
        }
    }

    #[test]
    fn sequences_match_the_fixture() {
        let fixture: Fixture = serde_json::from_str(FIXTURE).unwrap();
        for case in fixture.cases {
            let mut tuner = TunePolicy::new();
            let mut view = case.view;
            for (index, step) in case.steps.iter().enumerate() {
                let at = format!("{} step {index}", case.name);
                match step {
                    Step::Ready { now } => tuner.ready(*now),
                    Step::Resized { now } => tuner.resized(*now),
                    Step::UserChose { now } => tuner.user_chose(*now),
                    Step::ModeChanged { now, view: patch } => {
                        tuner.mode_changed(*now);
                        merge(&mut view, patch);
                    }
                    Step::Recalibrate {
                        now,
                        view: patch,
                        reset_taa,
                    } => {
                        assert_eq!(tuner.recalibrate(*now), *reset_taa, "{at}: resetTaa");
                        merge(&mut view, patch);
                    }
                    Step::CostChanged {
                        now,
                        view: patch,
                        reset_taa,
                    } => {
                        assert_eq!(tuner.cost_changed(*now), *reset_taa, "{at}: resetTaa");
                        merge(&mut view, patch);
                    }
                    Step::Report {
                        now,
                        summary,
                        may_raise,
                        view: patch,
                        expect,
                    } => {
                        merge(&mut view, patch);
                        let out = tuner.report(*now, summary, &view, *may_raise);
                        assert!(
                            same(out.canvas, expect.canvas),
                            "{at}: canvas {:?}",
                            out.canvas
                        );
                        assert!(same(out.taa, expect.taa), "{at}: taa {:?}", out.taa);
                        match (&out.advice, &expect.advice) {
                            (None, None) => {}
                            (Some(got), Some(want)) => {
                                assert_eq!(got.kind, want.kind, "{at}: advice kind");
                                assert!(
                                    (got.suggested - want.suggested).abs() < 1e-9,
                                    "{at}: suggested {}",
                                    got.suggested
                                );
                            }
                            (got, _) => panic!("{at}: advice {got:?}"),
                        }
                        assert_eq!(
                            out.struggling.is_some(),
                            expect.struggling,
                            "{at}: struggling"
                        );
                        // The app applies the moves.
                        if let Some(scale) = out.canvas {
                            view.scale = scale;
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn budget_is_the_slowest_rate_at_or_above_60_that_divides_the_refresh() {
        let at = |hz: f64| frame_budget(Some(1000.0 / hz));
        let interval = |hz: f64| frame_interval(Some(1000.0 / hz));
        for (hz, frames, budget) in [
            (60.0, 1, 1000.0 / 60.0),
            (75.0, 1, 1000.0 / 75.0),
            (90.0, 1, 1000.0 / 90.0),
            (100.0, 1, 10.0),
            // 110–119 Hz: halving would be under 60 fps.
            (110.0, 1, 1000.0 / 110.0),
            (120.0, 2, 1000.0 / 60.0),
            (144.0, 2, 1000.0 / 72.0),
            (165.0, 2, 1000.0 / 82.5),
            (240.0, 4, 1000.0 / 60.0),
            (360.0, 6, 1000.0 / 60.0),
        ] {
            assert_eq!(interval(hz), frames, "{hz} Hz");
            assert!((at(hz) - budget).abs() < 1e-6, "{hz} Hz: {}", at(hz));
            assert!(at(hz) <= 1000.0 / 60.0 + 1e-6, "{hz} Hz: at least 60 fps");
        }
        // Measured periods are a hair off.
        assert_eq!(frame_interval(Some(8.34)), 2);
        assert_eq!(frame_interval(Some(16.68)), 1);
        assert!((frame_budget(None) - 1000.0 / 60.0).abs() < 1e-9);
        // A display that measures 25 Hz (a GPU holding frames back) is not
        // believed.
        assert!((frame_budget(Some(40.0)) - 1000.0 / 60.0).abs() < 1e-9);
        assert!((frame_budget(Some(0.0)) - 1000.0 / 60.0).abs() < 1e-9);
    }

    fn desktop_1x() -> TuneView {
        TuneView {
            scale: 1.0,
            min_scale: 0.5,
            step: 0.05,
            tune_ceiling: 2.0,
            ceiling: 2.0,
            user: false,
            taa_scale: Some(1.0),
            native_pixels: 1500.0 * 820.0,
        }
    }

    fn timed(gpu: f64) -> TuneSummary {
        TuneSummary {
            gpu_ms: Some(gpu),
            fps: Some(60.0),
            refresh_ms: Some(16.68),
        }
    }

    /// Two reports half a second apart with nearly the same figures (a
    /// steady scene: a settled reading); the outcome of the second.
    fn steady(
        tuner: &mut TunePolicy,
        now: f64,
        gpu: f64,
        view: &TuneView,
        may_raise: bool,
    ) -> TuneOutcome {
        let first = tuner.report(now - 500.0, &timed(gpu * 1.005), view, may_raise);
        if first != TuneOutcome::default() {
            return first;
        }
        tuner.report(now, &timed(gpu), view, may_raise)
    }

    // The case that motivated predicting the raised cost (2026-12-04): in a
    // ~1500 px wide 1x window the title cost 10.66 ms at 100%, just over 62%
    // of the 16.68 ms budget, and the old rule never raised, though 140%
    // fits.
    #[test]
    fn raises_when_the_raised_cost_fits_not_only_under_62_percent() {
        let mut tuner = TunePolicy::new();
        tuner.ready(-RAISE_WARMUP_MS);
        let out = steady(&mut tuner, 3000.0, 10.66, &desktop_1x(), true);
        let raised = out.canvas.expect("raises");
        assert!(raised >= 1.1, "{raised}");
        // Predicted within the aim with the fixed share.
        let predicted = 10.66 * (0.4 + 0.6 * raised * raised);
        assert!(predicted <= 16.68 * GPU_AIM + 1e-9, "{predicted}");
    }

    #[test]
    fn a_reading_still_moving_does_not_raise() {
        let mut tuner = TunePolicy::new();
        tuner.ready(-RAISE_WARMUP_MS);
        let view = desktop_1x();
        assert_eq!(tuner.report(2600.0, &timed(8.0), &view, true).canvas, None);
        assert_eq!(tuner.report(3600.0, &timed(9.0), &view, true).canvas, None);
        assert!(tuner
            .report(4600.0, &timed(9.1), &view, true)
            .canvas
            .is_some());
    }

    #[test]
    fn a_raise_that_reads_heavy_twice_is_taken_back() {
        let mut tuner = TunePolicy::new();
        tuner.ready(-RAISE_WARMUP_MS);
        let mut view = desktop_1x();
        let raised = steady(&mut tuner, 3000.0, 9.0, &view, true).canvas.unwrap();
        view.scale = raised;
        // 84% of the budget: under the lowering line, over the check, twice.
        assert_eq!(steady(&mut tuner, 6000.0, 14.0, &view, true).canvas, None);
        let back = tuner
            .report(7000.0, &timed(14.05), &view, true)
            .canvas
            .unwrap();
        assert!(back < raised && back >= 1.0, "{back}");
        view.scale = back;
        assert_eq!(steady(&mut tuner, 9000.0, 12.0, &view, true).canvas, None);
    }

    #[test]
    fn nothing_is_raised_in_the_first_seconds() {
        let mut tuner = TunePolicy::new();
        tuner.ready(0.0);
        let view = desktop_1x();
        assert_eq!(steady(&mut tuner, 3000.0, 7.9, &view, true).canvas, None);
        assert_eq!(steady(&mut tuner, 6000.0, 9.5, &view, true).canvas, None);
        assert!(steady(&mut tuner, 9000.0, 9.6, &view, true)
            .canvas
            .is_some());
    }

    #[test]
    fn a_scale_that_failed_is_not_raised_to_again() {
        let mut tuner = TunePolicy::new();
        let mut view = desktop_1x();
        tuner.ready(-RAISE_WARMUP_MS);
        let raised = steady(&mut tuner, 3000.0, 9.0, &view, true).canvas.unwrap();
        view.scale = raised;
        // It costs more than predicted: two reports over budget, lowered.
        assert_eq!(tuner.report(6000.0, &timed(16.0), &view, true).canvas, None);
        let lowered = tuner
            .report(7000.0, &timed(16.1), &view, true)
            .canvas
            .unwrap();
        assert!(lowered < raised);
        view.scale = lowered;
        // Lots of room by the figures: raises, but not back to the failure.
        for second in 0..30 {
            let now = 10_000.0 + f64::from(second) * 3000.0;
            if let Some(scale) = steady(&mut tuner, now, 6.0, &view, true).canvas {
                assert!(scale < raised - 1e-9, "{scale} after {raised} failed");
                view.scale = scale;
            }
        }
        // A resize starts over.
        tuner.resized(200_000.0);
        let again = steady(&mut tuner, 203_000.0, 6.0, &view, true).canvas;
        assert!(
            again.is_some_and(|scale| scale >= raised - 1e-9),
            "{again:?}"
        );
    }
}
