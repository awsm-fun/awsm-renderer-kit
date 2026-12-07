//! The resolution auto-tuner's policy: from the stats reports (GPU time per
//! frame, frame rate, refresh period), which lever to move and how far. Pure
//! and clock-free (the caller passes `now`), so it is unit-tested natively,
//! and its JS twin (`js/tune.js`, `TunePolicy`) runs the same steps against
//! the same fixture (`fixtures/tune.json`). The page adapters wire it to the
//! Settings: [`crate::SettingsPanel::auto_tune`] here, `Tuner` in `js/tune.js`.
//!
//! **What it is for: at least 60 fps, with headroom, and then the sharpest
//! picture that fits.** A frame over budget is worse than a softer one
//! (queued frames are input lag), so it lowers as soon as frames are missed,
//! and raises only when a model of the cost says the raised picture still
//! fits (or a watched one-step trial shows it), at a moment the app says a
//! hitch is fine.
//!
//! **The frame rate says when a frame is in trouble; the GPU time is a
//! relative figure.** macOS (and other drivers) run the GPU in a slower
//! power state when frames finish early, or hold it busy at a share of its
//! own choosing: the same frame reads ~1.35–1.4× dearer, every pass alike
//! (an M1 Max, 2026-12-04: 8.0 ms in one page load, 11.3 in another). So a
//! high GPU reading with the frame rate held is not trouble, and a slow state
//! hides headroom that more load usually uncovers. See the README's "GPU
//! power states".
//!
//! - **The budget** is the frame interval of the slowest rate at or above
//!   60 fps that divides the refresh ([`frame_interval`]: 60 Hz 16.7 ms,
//!   120 Hz 16.7, 144 Hz 13.9, 110 Hz 9.1, 240 Hz 16.7), which is what a frame
//!   pacer should present at. A refresh slower than 60 Hz is never believed:
//!   a GPU that cannot keep up holds the page's own frames back too (Safari
//!   and Chrome on phones both do), so a phone drawing 25 fps measures its
//!   display as 25 Hz and would meet that "budget".
//! - **Frames missed** (the frame rate under [`FPS_MISS_SHARE`] of its
//!   target, not known to be capped by something else) with the GPU over
//!   [`GPU_AIM`], two reports in a row: lower, any lever, to where the cost
//!   model ([`RAISE_FIXED_SHARE`], as for raising) puts the GPU at
//!   [`GPU_AIM`]. Without a GPU figure: the frame rate under
//!   [`NO_TIMING_FPS_SHARE`], two reports: [`NO_TIMING_FACTOR`] lower.
//! - **The GPU time alone** (over [`GPU_OVER`], the frame rate held or
//!   unknown) moves only a canvas above native, toward native (that extra
//!   is where headroom is spent), after two reports ([`HEAVY_HOLD_REPORTS`]
//!   while the reading is a slow power state's). Never TAA's render scale,
//!   never the canvas below native. And that lowering is a probe: if its
//!   first settled reading has not fallen by at least [`PROBE_FALL_SHARE`]
//!   of what the pixels predict (a GPU that holds itself busy at a share of
//!   its choosing reads the same at any size), the canvas goes back and the
//!   GPU time alone lowers nothing more until the next calibration. A
//!   reading still falling by more than [`SETTLE_SHARE`] with the frame rate
//!   held does not count (the smoothed figure catching up with a lowering).
//! - **A slow power state** is seen when a reading is
//!   [`FLIP_MIN`]–[`FLIP_MAX`] times the fastest settled one at the same
//!   canvas pixels, TAA scale and context in the last [`MOMENT_WINDOW_MS`].
//! - **The opening is warm-up, not cost.** For [`OPENING_GRACE_MS`] after
//!   [`TunePolicy::ready`] and [`TunePolicy::restart`] (the page visible
//!   again, a mode's pipelines compiled) missed frames lower nothing, and
//!   neither does the GPU time alone; they count toward no last resort and
//!   no advice. The first seconds of a load are pipeline compiles, texture
//!   uploads and a GPU the OS has not stepped up yet: Dreidel Derby on an M1
//!   Max (2026-12-07) opened at 53–56 fps with a first GPU reading of
//!   ~16.9 ms whatever the scale (TAA 67%, 50%, the canvas at 85%), and each
//!   load's lowering was remembered and resumed, the next load lower again.
//!   The escape hatch: the frame rate under [`OPENING_CRISIS_FPS_SHARE`] of
//!   its target (36 fps) for [`OPENING_CRISIS_REPORTS`] reports in a row is
//!   not warm-up, and lowers as missed frames do.
//! - **Missed frames** are counted on the frame rate, smoothed as the GPU
//!   time is (EMA [`STATS_EMA`]): a report whose rate is rising and heading
//!   (the report before plus the change over the smoothing) for the line is
//!   recovering, not missing (the smoothing still carrying a lowering's or a
//!   warm-up's end: 56.4 fps three reports after a lowering that fixed the
//!   frame outright no longer takes a second lever).
//! - **A lowering on missed frames must show it helps.** At the next judged
//!   report in its context, where the frame rate is heading must be
//!   [`RATE_CAP_GAIN`] over the lower of the reading and its heading when
//!   the lowering was made (a rate still falling then is judged against
//!   where it was going). Gained and holding, it is proven
//!   ([`TunePolicy::start_proven`]: an adapter remembers a start only
//!   then); gained but still missing, the next lowering may follow. Not
//!   gained, it was not the pixels: the levers (and the failed scales) go
//!   back to where they were before it (a canvas move that counts toward
//!   [`MOVE_BUDGET`]), no other lever is tried, and missed frames move
//!   nothing more, nor count toward the last resort, until the frame rate
//!   holds [`CAP_CLEAR_REPORTS`] reports, or for [`FAILED_TTL_MS`] (twice
//!   as long each time), or the canvas size, the mode or the cost changes (a
//!   throttled page, a 50 Hz display, a 30 fps low-power cap, a GPU still
//!   warming up). No verdict in another context: the lowering stays
//!   unproven until its own context holds. While the frame rate does not
//!   hold, nothing is raised past [`GPU_AIM`] and no trial is made.
//! - **An early lowering is counter-checked.** One made within
//!   [`EARLY_LOWERING_MS`] of the opening's start (not under the escape
//!   hatch) may have been "proven" by a GPU stepping up just after it (a
//!   step-up 12.5–18 s in: the ratchet again, one way without GPU timing).
//!   Proven, it goes back once a grace, at a quiet moment at least
//!   [`RAISE_WARMUP_MS`] after the opening's start (TAA's lever at any
//!   moment: no resize); only missed frames lower it again, and
//!   [`RECHECK_HOLD_MS`] held in its context proves the levers put back.
//! - **The last resort's floor** ([`TunePolicy::floor_start`]): a device
//!   that never reaches the rate settles where every lever was tried; an
//!   adapter may remember that as the start without the rate holding.
//! - **The last resort when the levers do not help.** After a lowering
//!   that gained nothing went back, the frame rate under
//!   [`STRUGGLE_FPS_SHARE`] (48 fps) for [`STRUGGLE_REPORTS`] reports in a
//!   row fires the last resort too (once, as ever), the levers where they
//!   are: a CPU-bound device, a frame too slow for any scale. A fixed 30 fps
//!   cap (a low-power mode) fires it as well: the app's lighter graphics
//!   are a fair answer there; a 50 Hz display at 50 fps does not. Not a
//!   floor start ([`TunePolicy::floor_start`] stays `None`): nothing was
//!   lowered to remember.
//! - **Raise** when the cost at the raised scale, predicted with
//!   [`RAISE_FIXED_SHARE`] (how much slower than the pixel count the cost
//!   grows; a measured pair's share once there is one), keeps every context
//!   it knows within its aim (below); only for a gain worth a canvas resize
//!   (about [`RAISE_MIN_GAIN`]); only on a settled reading (within
//!   [`SETTLE_SHARE`] of the report before) at least [`RAISE_SETTLE_MS`]
//!   after a lever move or a context change, going by the reading or where
//!   it is heading, whichever is higher; never in the first
//!   [`RAISE_WARMUP_MS`] of a scene; only when the app says it is a good
//!   moment (`may_raise`; and for [`RAISE_NOW_MS`] after Auto). Two settled
//!   readings over the check line after a raise ([`RAISE_CHECK`]; over
//!   [`GPU_OVER`] for a menu allowed [`GPU_MENU_AIM`]) put it back where it
//!   came from, and it counts as failed.
//! - **Contexts** ([`TuneContext`]): the scale is chosen for play. Play's
//!   cost is the peak settled reading over [`MOMENT_WINDOW_MS`] at the
//!   current canvas size (else at the size play was measured at last: a
//!   round that turns heavy keeps counting), a menu's the latest; a context
//!   teaches once it has run [`CONTEXT_SETTLE_MS`] (before that the
//!   smoothed figure still carries the other context's cost). Play is held to [`GPU_AIM`], a menu to
//!   [`GPU_MENU_AIM`] once play's cost is known and the frame rate holds, to
//!   [`GPU_AIM`] otherwise. Play's cost is known from a reading in play, or
//!   from how much dearer than a menu it read ([`TunePolicy::play_ratio`],
//!   which an adapter keeps across sessions and seeds with
//!   [`TunePolicy::seed_play_ratio`]). A raise that a settled reading in play
//!   allows waits for the next good moment (up to [`PENDING_TTL_MS`]) and is
//!   made at its first report, with the frame rate held.
//! - **Trials.** When no raise fits by the figures but the frame rate holds,
//!   and the reading is under the trial line ([`GPU_AIM`] in play;
//!   [`TRIAL_KEEP`] in a menu, [`TRIAL_FIRST_KEEP`] while play's cost is
//!   unknown, until play reports or [`MENU_ALONE_MS`] passes), one step up (the least gain worth a resize) is tried if its
//!   predicted cost where it is watched stays under [`GPU_OVER`] (and the
//!   reading is not still rising past the line) (every other
//!   context's under its aim): a slow power state usually steps up under the
//!   added load. It is judged on the GPU time the smoothed reading is
//!   heading for (the report before plus the change over the stats'
//!   [`STATS_EMA`]), once two reports agree within [`TRIAL_AGREE`] (or with
//!   no verdict in [`TRIAL_WATCH_MS`]): kept within the trial line, else back
//!   at the next good moment with the frame rate held (no resize over the
//!   action), at once on missed frames; a failed trial's scale counts as
//!   failed, and trials pause for [`TRIAL_BACKOFF_MS`]. At
//!   most [`TRIAL_MAX`] trials between calibrations, a second only after a
//!   kept one or with a slow power state seen.
//! - **Bounded moves.** Canvas moves that answer no missed frame (raises,
//!   trials, their take-backs, the GPU time's lowerings) are at most
//!   [`MOVE_BUDGET`] in any [`MOVE_WINDOW_MS`]; Auto clears the count, a
//!   resize or a mode change does not. A scale that failed caps raises at
//!   `failed × sqrt(GPU_AIM / GPU_OVER)` for [`FAILED_TTL_MS`], twice as long
//!   each time that lever fails again (up to [`FAILED_TTL_MAX_MS`]).
//! - **The levers**, under a TAA mode: a canvas above native comes down to
//!   native first (that extra is the luxury); then TAA's internal render
//!   scale, from the mode's own down to [`TAA_MIN_SCALE`] (no compile, no
//!   history reset); then the canvas below native. Raising goes back up in
//!   the reverse order. Without TAA the canvas is the only lever.
//! - **A remembered start**: an adapter keeps the levers it settled at for
//!   each display (only while [`TunePolicy::start_proven`]) and resumes them
//!   in the next session when they are lower than the default
//!   ([`TunePolicy::resume_taa`] for TAA's render scale): never higher, so
//!   raises are still earned by measurement, and the raise path (by the
//!   figures, or a trial) takes them back up. A resumed start is not a
//!   failed scale: nothing caps its raises. A resumed opening that is slow
//!   is the opening grace's like any other: it lowers nothing.
//! - The first move after start (and after Auto, a mode or a cost change)
//!   goes straight to where the figures point; later ones move at most
//!   [`TUNE_MAX_STEP`]. Nothing is judged for [`TUNE_WARMUP_MS`] after the
//!   scene is on screen, nor for [`TUNE_GAP_MS`] after a change.
//! - **A user's resolution is never moved.** If frames are missed at it (or
//!   the GPU is over the whole budget), or at a good moment it has room for
//!   a much sharper picture, the outcome carries [`Advice`], once per choice.
//! - **The last resort**: every lever at its floor and the frame still
//!   missing the budget for [`STRUGGLE_REPORTS`] reports in a row: the
//!   outcome carries [`Struggle`], once (an app may switch to lighter
//!   graphics, then call the adapter's "cost changed").

use serde::{Deserialize, Serialize};

/// The longest refresh period believed, and the one assumed until one is
/// measured (60 Hz; see the module docs).
pub const SLOWEST_REFRESH_MS: f64 = 1000.0 / 60.0;
/// The GPU time alone over this share of the budget may bring a canvas
/// above native down (see the module docs).
pub const GPU_OVER: f64 = 0.88;
/// Where a move aims: this share of the budget (play's).
pub const GPU_AIM: f64 = 0.75;
/// A menu's aim once play's cost is known and the frame rate holds: the
/// scale is chosen for play, and a menu that costs more (Dreidel Derby's
/// title, with depth of field, ~1.9 ms dearer than play at 145% on an M1
/// Max) may run this close to the lowering line.
pub const GPU_MENU_AIM: f64 = 0.82;
/// Under this share, a user's resolution may get "sharper" advice.
pub const GPU_UNDER: f64 = 0.62;
/// Two settled readings over this share after a raise take it back.
pub const RAISE_CHECK: f64 = 0.82;
/// A trial in a menu is kept within this share of the budget (in play,
/// within [`GPU_AIM`]): headroom in whatever power state the GPU is in ...
pub const TRIAL_KEEP: f64 = 0.8;
/// ... and within this share while play's cost is unknown (a reading this
/// low with a full step unfit by the figures is a slow power state's).
pub const TRIAL_FIRST_KEEP: f64 = 0.7;
/// At or over this share of its target the frame rate holds; under it,
/// frames are being missed.
pub const FPS_MISS_SHARE: f64 = 0.95;
/// Without a GPU figure: a frame rate under this share of its target is
/// over budget (lowered by [`NO_TIMING_FACTOR`]).
pub const NO_TIMING_FPS_SHARE: f64 = 0.95;
pub const NO_TIMING_FACTOR: f64 = 0.9;
/// A lowering on missed frames gained frame rate if it rose by this factor.
pub const RATE_CAP_GAIN: f64 = 1.03;
/// After [`TunePolicy::ready`] and [`TunePolicy::restart`], missed frames
/// lower nothing for this long (ms): warm-up, not cost. On the M1 Max the
/// OS stepped a load's GPU up on its own ~10–11 s after the scene was on
/// screen (2026-12-05: an unchanged frame 10.9–11.2 → 8.3 ms by 15 s), and
/// the stats' frame rate (EMA 0.35 a window) shows the step about two
/// windows later: 55 → 56.8 → 57.9 fps. Twelve seconds lets a step-up by
/// ~12.5 s pass without a lowering (one taken at 11 s would have been
/// "proven" by the step-up itself); a lowering then still needs two reports
/// in a row after it, ~13 s at the earliest.
pub const OPENING_GRACE_MS: f64 = 12_000.0;
/// The opening's escape hatch: a frame rate under this share of its target
/// (36 fps at 60) ...
pub const OPENING_CRISIS_FPS_SHARE: f64 = 0.6;
/// ... this many reports in a row lowers as missed frames do. Not warm-up:
/// a slow power state makes the same frame at most [`FLIP_MAX`] times
/// dearer (1.35–1.4 measured), so a frame under 36 fps (over 27.8 ms) would
/// still miss the budget in the fast state (27.8 / 1.6 = 17.4 ms over
/// 16.7); and three reports in a row is three seconds or more of it (the
/// stats' smoothed rate falls that far only after two bad windows), not a
/// compile hitch. Such a lowering is not counter-checked.
pub const OPENING_CRISIS_REPORTS: u32 = 3;
/// A lowering on missed frames made within this long (ms) of the opening's
/// start (outside a crisis) is counter-checked before it is proven: the
/// GPU may step up on its own later than the grace (12.5–18 s simulated),
/// just after the lowering, and its step-up then reads as the lowering's
/// gain. Once proven, at a quiet moment at least [`RAISE_WARMUP_MS`] after
/// the opening's start, the levers go back (once a grace); only missed
/// frames again lower them.
pub const EARLY_LOWERING_MS: f64 = 30_000.0;
/// A counter-check's levers back, the frame rate held this long (ms) with
/// no frame missed: the start is proven there.
pub const RECHECK_HOLD_MS: f64 = 5000.0;
/// A capped frame rate (a lowering that gained nothing) clears after this
/// many reports in a row with the frame rate held, and otherwise counts for
/// [`FAILED_TTL_MS`], twice as long each time this session (up to
/// [`FAILED_TTL_MAX_MS`]): a temporary cap (a 30 fps low-power mode, a
/// throttled page) never turns tuning off for good.
pub const CAP_CLEAR_REPORTS: u32 = 3;
/// The GPU time alone, while it reads a slow power state: this many reports
/// in a row before a canvas above native comes down.
pub const HEAVY_HOLD_REPORTS: u32 = 5;
/// A lowering on the GPU time alone must take at least this share of the
/// fall the pixels predict, or it is undone.
pub const PROBE_FALL_SHARE: f64 = 0.5;
/// A reading this many times the fastest settled one at the same pixels,
/// TAA scale and context (within [`MOMENT_WINDOW_MS`]) is a slower power
/// state: ~1.35–1.4 measured (M1 Max, Metal trace, 2026-12-04: every pass
/// slower alike). More than [`FLIP_MAX`] is the scene, not the GPU.
pub const FLIP_MIN: f64 = 1.25;
pub const FLIP_MAX: f64 = 1.6;
/// The stats' smoothing of the GPU time (awsm-renderer-stats: EMA 0.35 a
/// window): a trial is judged on where it is heading.
pub const STATS_EMA: f64 = 0.35;
/// A trial's verdict waits for two reports whose heading agrees within this
/// share ...
pub const TRIAL_AGREE: f64 = 0.03;
/// ... for this long at most (ms): then it goes back.
pub const TRIAL_WATCH_MS: f64 = 20_000.0;
/// A failed trial: no other for this long (ms) ...
pub const TRIAL_BACKOFF_MS: f64 = 60_000.0;
/// ... and at most this many trials between calibrations (Auto, a mode or
/// a cost change).
pub const TRIAL_MAX: u32 = 2;
/// A context's readings teach its cost (a menu's latest, play's peak) once
/// it has run this long (ms): the stats' smoothing still carries the other
/// context's cost before.
pub const CONTEXT_SETTLE_MS: f64 = 5000.0;
/// After a lever move or a context change, a raise from the reading waits
/// this long (ms): seven windows of the stats' smoothing leave 5% of the
/// step, which the heading covers (a settled reading 4 s after a move was
/// still a few percent short in Dreidel Derby, 2026-12-05).
pub const RAISE_SETTLE_MS: f64 = 7000.0;
/// A raise worked out in play waits this long (ms) for a good moment.
pub const PENDING_TTL_MS: f64 = 60_000.0;
/// A menu with no play reported this long (ms) after the first report is
/// the app itself: trials are allowed without play's cost.
pub const MENU_ALONE_MS: f64 = 120_000.0;
/// Canvas moves that answer no missed frame: at most this many ...
pub const MOVE_BUDGET: usize = 4;
/// ... in any window of this long (ms).
pub const MOVE_WINDOW_MS: f64 = 600_000.0;
/// Play's cost relative to a menu's is believed within these bounds.
pub const PLAY_RATIO_MIN: f64 = 0.25;
pub const PLAY_RATIO_MAX: f64 = 4.0;
/// The most one move changes a scale, after the first.
pub const TUNE_MAX_STEP: f64 = 0.15;
/// After a change: let the figures settle (ms).
pub const TUNE_GAP_MS: f64 = 3000.0;
/// After the scene is on screen (ms).
pub const TUNE_WARMUP_MS: f64 = 2500.0;
/// After the scene is on screen, before anything is raised (ms). Its first
/// seconds read light: the GPU is still in the fast power state the load
/// put it in, and once frames finish early the OS steps it down and the same
/// frame reads ~1.35–1.4× dearer (Dreidel Derby's title on an M1 Max,
/// 2026-12-04: 7.9 ms at 100% five seconds in, 9.5–10.7 settled; raised on
/// the early reading, 145% ended at 14–15 ms). And a load that starts slow
/// often resolves on its own: on the M1 Max (2026-12-05) an unchanged frame
/// at ~66% of the budget stepped up by itself ~11 s in, reading 8.3 ms by
/// 15 s; deciding at 8 s spent a step (simulated: 3 moves and 140 s to 135%
/// at 8 s, 1–2 moves and 17–52 s at 14 s).
pub const RAISE_WARMUP_MS: f64 = 14_000.0;
/// After Auto, raising needs no good moment for this long (ms).
pub const RAISE_NOW_MS: f64 = 15_000.0;
/// A scale that went over budget caps raises for this long (ms) the first
/// time, twice as long each time the same lever fails again ...
pub const FAILED_TTL_MS: f64 = 180_000.0;
/// ... up to this (ms).
pub const FAILED_TTL_MAX_MS: f64 = 1_440_000.0;
/// TAA's lowest render scale.
pub const TAA_MIN_SCALE: f64 = 0.5;
/// The cost model of every move: this share of the frame's GPU time is
/// taken as not growing with the pixel count, until a measured pair says
/// better. It is not resolution-independent work (a Metal trace put that at
/// ~1 ms of ~8: shadow maps, culling, geometry); it stands for the GPU time
/// growing slower than the pixel count over the range a move covers. The
/// same paused frame (M1 Max, 1536x864, both loads in the fast power state,
/// 2026-12-04) read 8.4 ms at 100% and 11.9 at 145% (2.1× the pixels), a
/// share of ~0.6; the title, with depth of field, 8.05 → 13.8, ~0.35. 0.4
/// errs toward the dearer for a raise, toward a deeper cut for a lowering.
/// (0.1.8 said "about 6 ms fixed of 9–10": that compared readings from two
/// power states.)
pub const RAISE_FIXED_SHARE: f64 = 0.4;
/// A canvas raise must gain at least this share of the scale (or two steps,
/// if that is less): a resize hitches, a small gain is not worth it. A
/// trial moves exactly that much.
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
/// reading still settling teaches one).
pub const LEARN_MAX_SHARE: f64 = 0.6;
/// A context's readings (a menu's latest, play's peaks, the fastest of a
/// frame) are believed for this long (ms).
pub const MOMENT_WINDOW_MS: f64 = 300_000.0;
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

/// What a report's frames show (0.1.9): the scene as it is played, or a
/// menu (a title, a results screen, an interlude). The scale is chosen for
/// play; a menu may run up to [`GPU_MENU_AIM`] once play's cost is known.
/// A paused game whose frame costs what play costs is `Play`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TuneContext {
    Menu,
    #[default]
    Play,
}

impl TuneContext {
    /// 0.1.8's meaning of `may_raise` alone: a good moment is a menu, the
    /// rest is play.
    pub fn from_may_raise(may_raise: bool) -> Self {
        if may_raise {
            Self::Menu
        } else {
            Self::Play
        }
    }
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
    /// Too heavy to hold the frame rate: frames missed at it (or the GPU
    /// over the whole budget).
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

/// One measurement: canvas pixels (absolute), at a TAA scale, in a context,
/// cost.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sample {
    at: f64,
    pixels: f64,
    taa: Option<f64>,
    context: TuneContext,
    ms: f64,
}

impl Sample {
    /// The same frame: the same pixels, TAA scale and context.
    fn same_frame(&self, other: &Sample) -> bool {
        self.context == other.context
            && self.taa == other.taa
            && (self.pixels - other.pixels).abs() <= 1e-6 * self.pixels
    }
}

/// A scale that went over budget, when, and for how long it counts.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Failed {
    scale: f64,
    at: f64,
    ttl: f64,
}

/// Where the levers were, and what the tuner remembered of failures then
/// (a lowering marks the scale it left as failed; going back restores this).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Levers {
    canvas: f64,
    taa: Option<f64>,
    failed_canvas: Option<Failed>,
    failed_taa: Option<Failed>,
    canvas_fails: u32,
    taa_fails: u32,
}

/// A lowering on missed frames, until the frame rate holds after it.
/// `before`: the levers before it (where a lowering that gains nothing goes
/// back); `origin`: before the first of a chain of lowerings, each gaining
/// but still short (where a counter-check puts them). `fps`: the frame rate
/// it is judged against, the lower of the reading and its heading when it
/// was made. `pending`: the next judged report in `context` gives the
/// verdict (cleared by a restart or a context change: the rate before is no
/// measure then). `early`: the chain began within [`EARLY_LOWERING_MS`] of
/// the opening, outside a crisis: proven, it is counter-checked first.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Probe {
    before: Levers,
    origin: Levers,
    fps: Option<f64>,
    pending: bool,
    context: TuneContext,
    early: bool,
}

/// An early lowering that gained and held, being counter-checked: the levers
/// go back to `origin` at a quiet moment (`back_at`), and only missed frames
/// again lower them; [`RECHECK_HOLD_MS`] with the frame rate held there in
/// the lowering's `context` and the start is proven at the higher levers.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Recheck {
    origin: Levers,
    back_at: Option<f64>,
    context: TuneContext,
}

/// A lowering on the GPU time alone, until a settled reading in the same
/// context says whether the pixels were the cost.
#[derive(Clone, Copy, Debug, PartialEq)]
struct GpuProbe {
    from: f64,
    context: TuneContext,
    pixels: f64,
    before: f64,
    failed: Option<Failed>,
}

/// A move awaiting its check: where the levers were before it, settled
/// readings over the line so far, and for a trial, its watch.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Check {
    strikes: u32,
    canvas: Option<f64>,
    taa: Option<f64>,
    trial: Option<Trial>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Trial {
    to: f64,
    at: f64,
    /// Where the previous report's GPU time was heading.
    heading: Option<f64>,
    /// Judged and failed, the frame rate held: back at the next good moment.
    failed: bool,
}

/// A canvas raise worked out in play, for the next good moment.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pending {
    from: f64,
    to: f64,
    taa: Option<f64>,
    at: f64,
    /// The contexts whose cost it was held to (menu, play).
    menu: bool,
    play: bool,
}

/// What is known of play's cost.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PlayCost {
    Known,
    /// No play reported, long enough: the menu is the app.
    Alone,
    Unknown,
}

/// What a raise needs to know of the report besides the GPU time.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Moment {
    /// The frame rate holds.
    holding: bool,
    /// The reading is a slow power state's.
    slow: bool,
    /// Where the smoothed GPU time is heading.
    heading: Option<f64>,
}

/// How the levers came down.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Lowering {
    /// To the aim by the cost model, from this GPU time.
    Gpu(f64),
    /// By this factor (no GPU figure).
    Factor(f64),
}

/// The tuner's state (see the module docs). `Default` is a fresh one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TunePolicy {
    ready_at: Option<f64>,
    /// The opening grace runs from here ([`OPENING_GRACE_MS`]).
    grace_from: Option<f64>,
    /// Reports in a row under [`OPENING_CRISIS_FPS_SHARE`] in the opening.
    crisis_count: u32,
    /// The frame rate of the report before (for its heading).
    last_fps: Option<f64>,
    /// An early lowering being counter-checked, and whether one has been
    /// since the grace began (once per grace).
    recheck: Option<Recheck>,
    rechecked: bool,
    /// When the frame rate was last found capped, for how long it counts,
    /// how many times this session; reports in a row with it held.
    capped_at: f64,
    capped_ttl: f64,
    caps: u32,
    hold_count: u32,
    /// The levers at which the last resort fired (canvas, TAA): a start an
    /// adapter may remember without the frame rate holding.
    floor: Option<(f64, Option<f64>)>,
    /// A lowering on missed frames gained nothing (since the last resize or
    /// calibration): the last resort may fire with the levers where they are.
    no_gain: bool,
    /// The first judged report (for [`MENU_ALONE_MS`]).
    first_at: Option<f64>,
    /// A report in play has come.
    play_seen: bool,
    /// The context of the report before, and since when.
    context_since: Option<(TuneContext, f64)>,
    /// The last lever move or context change (for [`RAISE_SETTLE_MS`]).
    changed_at: Option<f64>,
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
    /// A move awaits its check.
    check: Option<Check>,
    /// The GPU time of the report before (for [`SETTLE_SHARE`]).
    last_gpu: Option<f64>,
    failed_canvas: Option<Failed>,
    failed_taa: Option<Failed>,
    /// Failures of each lever since the last calibration (the TTL backs off).
    canvas_fails: u32,
    taa_fails: u32,
    /// The measurement at the last canvas move, until the next settled one.
    moved_at: Option<Sample>,
    /// Before and after a canvas move: the line the fixed share comes from.
    pair: Option<(Sample, Sample)>,
    /// The latest settled reading in a menu.
    menu_ref: Option<Sample>,
    /// The peak settled reading in play of each frame.
    play_peaks: Vec<Sample>,
    /// Play's cost over a menu's at the same pixels: learned here, and
    /// seeded from an earlier session.
    learned_ratio: Option<f64>,
    seeded_ratio: Option<f64>,
    /// The fastest settled reading of each frame.
    fastest: Vec<Sample>,
    pending: Option<Pending>,
    /// Trials since the last calibration, those that failed, and none
    /// before this.
    trials: u32,
    trial_fails: u32,
    trial_after: Option<f64>,
    /// When canvas moves that answered no missed frame were made.
    moves: Vec<f64>,
    gpu_probe: Option<GpuProbe>,
    /// The GPU time alone lowers nothing more (a probe showed it is not the
    /// pixels).
    gpu_lowering_off: bool,
    /// A lowering on missed frames not yet proven (see [`Self::start_proven`]).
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
    failed.filter(|f| now - f.at <= f.ttl).map(|f| f.scale)
}

/// `scale` failed at `now` (the lower of it and a live earlier failure),
/// the `count`th failure of its lever.
fn fail(failed: Option<Failed>, scale: f64, now: f64, count: u32) -> Option<Failed> {
    let scale = live(failed, now).map_or(scale, |f| f.min(scale));
    let ttl =
        (FAILED_TTL_MS * f64::from(1u32 << count.saturating_sub(1).min(8))).min(FAILED_TTL_MAX_MS);
    Some(Failed {
        scale,
        at: now,
        ttl,
    })
}

/// Not back up to a failed scale: under it by the room between the aim and
/// the lowering line.
fn cap(failed: Option<Failed>, now: f64, step: f64) -> f64 {
    live(failed, now).map_or(f64::INFINITY, |f| {
        on_grid(f * (GPU_AIM / GPU_OVER).sqrt(), step)
    })
}

/// How many times the pixels a frame costing `ms` can have for `aim`, with
/// `share` of it not growing with them.
fn room(aim: f64, ms: f64, share: f64) -> f64 {
    ((aim / ms - share) / (1.0 - share)).max(0.0)
}

impl TunePolicy {
    pub fn new() -> Self {
        Self::default()
    }

    /// The scene is on screen, after start-up and after every reload: the
    /// warm-ups start again (and the opening grace, 12 s: see the module
    /// docs).
    pub fn ready(&mut self, now: f64) {
        self.ready_at = Some(now);
        self.restart(now);
    }

    /// The TAA render scale the tuner has asked for; `None`: the mode's own.
    pub fn taa_scale(&self) -> Option<f64> {
        self.taa_scale
    }

    /// Whether the levers as they are may be remembered as the display's
    /// start (0.1.9): no lowering on missed frames awaits its proof (the
    /// frame rate gained after it and holds). An adapter remembers a start
    /// only while this is true (and the frame rate holds, and nothing has
    /// moved for a while), so a lowering that warm-up's end made look
    /// needed, or one that did not help, is never resumed.
    pub fn start_proven(&self) -> bool {
        self.probe.is_none() && self.recheck.is_none()
    }

    /// The levers (canvas scale, TAA render scale; `None`: the mode's own)
    /// at which the last resort fired, if it did since the last calibration
    /// (0.1.9): every lever was tried higher this session, so an adapter may
    /// remember them as the start while they are the levers in effect, the
    /// frame rate held or not (a device that never reaches it would
    /// otherwise replay its whole descent on every load).
    pub fn floor_start(&self) -> Option<(f64, Option<f64>)> {
        self.floor
    }

    /// How much dearer play reads than a menu at the same pixels, as learned
    /// in this session (0.1.9): an adapter keeps it (with the app's storage
    /// prefix and a scene key) for the next session's
    /// [`Self::seed_play_ratio`].
    pub fn play_ratio(&self) -> Option<f64> {
        self.learned_ratio
    }

    /// Play's cost relative to a menu's from an earlier session: until play
    /// is measured, a menu's raise holds play to [`GPU_AIM`] by it.
    pub fn seed_play_ratio(&mut self, ratio: Option<f64>) {
        self.seeded_ratio = ratio
            .filter(|r| r.is_finite())
            .map(|r| r.clamp(PLAY_RATIO_MIN, PLAY_RATIO_MAX));
    }

    /// Starts from a TAA render scale an earlier session settled at (0.1.9):
    /// an adapter remembers it per display and resumes it when it is lower
    /// than the mode's own (never higher: a raise is earned by measurement).
    /// The normal raise path takes it back up when the figures allow.
    pub fn resume_taa(&mut self, scale: Option<f64>) {
        self.taa_scale = scale.filter(|s| s.is_finite());
    }

    /// Judge afresh from `now` on (the page became visible again, a mode's
    /// pipelines are compiled): a warm-up, so the opening grace (12 s, see
    /// the module docs) starts again too.
    pub fn restart(&mut self, now: f64) {
        self.rejudge(now);
        self.grace_from = Some(now);
        self.rechecked = false;
    }

    /// Judge afresh from `now` on, without a grace (a resize, a slider move,
    /// a mode or cost change: not a warm-up). A lowering awaiting its proof
    /// stays unproven, but is no longer judged on the frame rate before.
    fn rejudge(&mut self, now: f64) {
        self.context_since = None;
        self.struggle_count = 0;
        self.crisis_count = 0;
        self.over_count = 0;
        self.advice = None;
        self.last_gpu = None;
        self.last_fps = None;
        self.hold_count = 0;
        if let Some(probe) = self.probe.as_mut() {
            probe.pending = false;
            probe.fps = None;
        }
        self.pending = None;
        self.tuned_at = now;
    }

    /// The canvas's size changed (a window resize, another display): the new
    /// size is measured afresh, and scales that failed at the old one may be
    /// tried again. The trials and the moves made still count.
    pub fn resized(&mut self, now: f64) {
        self.advised = false;
        self.failed_canvas = None;
        self.failed_taa = None;
        self.rate_capped = false;
        self.caps = 0;
        self.no_gain = false;
        self.check = None;
        self.gpu_probe = None;
        self.gpu_lowering_off = false;
        self.rejudge(now);
    }

    /// The user moved the slider.
    pub fn user_chose(&mut self, now: f64) {
        self.advised = false;
        self.rejudge(now);
    }

    /// Another anti-aliasing mode: another cost per pixel. Tune afresh (the
    /// app clears the auto scale; the worker builds the new mode at its own
    /// render scale). Call [`Self::restart`] when its pipelines are compiled
    /// (the opening grace runs from there). The moves made still count.
    pub fn mode_changed(&mut self, now: f64) {
        self.taa_scale = None;
        self.calibrated = false;
        self.advised = false;
        self.check = None;
        self.probe = None;
        self.recheck = None;
        self.floor = None;
        self.failed_canvas = None;
        self.failed_taa = None;
        self.canvas_fails = 0;
        self.taa_fails = 0;
        self.moved_at = None;
        self.pair = None;
        self.menu_ref = None;
        self.play_peaks.clear();
        self.learned_ratio = None;
        self.fastest.clear();
        self.trials = 0;
        self.trial_fails = 0;
        self.trial_after = None;
        self.gpu_probe = None;
        self.gpu_lowering_off = false;
        self.rate_capped = false;
        self.caps = 0;
        self.no_gain = false;
        self.rejudge(now);
    }

    /// The app changed what a frame costs (lighter graphics, another kind of
    /// scene): tune afresh from the default, and forget a seeded play ratio
    /// (the adapter seeds the scene's own again). Returns whether the TAA
    /// render scale was the tuner's: then post the mode's own again.
    pub fn cost_changed(&mut self, now: f64) -> bool {
        let had_taa = self.taa_scale.is_some();
        self.mode_changed(now);
        self.seeded_ratio = None;
        had_taa
    }

    /// The Auto button: [`Self::cost_changed`], the moves made no longer
    /// count, and raising needs no good moment for [`RAISE_NOW_MS`] (the
    /// user asked).
    pub fn recalibrate(&mut self, now: f64) -> bool {
        let had_taa = self.cost_changed(now);
        self.moves.clear();
        self.raise_until = Some(now + RAISE_NOW_MS);
        had_taa
    }

    /// A stats report. `may_raise`: a good moment to raise (a canvas resize
    /// hitches); its context is [`TuneContext::from_may_raise`]. Skip
    /// reports while the page is hidden.
    pub fn report(
        &mut self,
        now: f64,
        summary: &TuneSummary,
        view: &TuneView,
        may_raise: bool,
    ) -> TuneOutcome {
        self.report_in(
            now,
            summary,
            view,
            may_raise,
            TuneContext::from_may_raise(may_raise),
        )
    }

    /// A stats report taken in `context` (0.1.9). `may_raise`: a good moment
    /// to resize the canvas (a menu, between rounds, a countdown, a pause).
    pub fn report_in(
        &mut self,
        now: f64,
        summary: &TuneSummary,
        view: &TuneView,
        may_raise: bool,
        context: TuneContext,
    ) -> TuneOutcome {
        let mut out = TuneOutcome::default();
        let Some(ready_at) = self.ready_at else {
            return out;
        };
        if now - ready_at < TUNE_WARMUP_MS {
            return out;
        }
        if self.first_at.is_none() {
            self.first_at = Some(now);
        }
        if context == TuneContext::Play {
            self.play_seen = true;
        }
        match self.context_since {
            Some((was, _)) if was == context => {}
            Some(_) => {
                self.context_since = Some((context, now));
                self.changed_at = Some(now);
            }
            None => self.context_since = Some((context, now)),
        }
        let (gpu, fps) = (summary.gpu_ms, summary.fps);
        let previous = self.last_gpu;
        // The opening (OPENING_GRACE_MS after ready or restart): warm-up.
        let opening = self
            .grace_from
            .is_some_and(|at| now - at < OPENING_GRACE_MS);
        // Settled: within SETTLE_SHARE of the report before. Not in the
        // opening: a warm-up reading teaches no cost (a play peak of 16.97 ms
        // learned there held a resumed start down for five minutes), raises
        // nothing and judges no move.
        let settled = !opening
            && match (gpu, previous) {
                (Some(gpu), Some(last)) => (gpu - last).abs() <= SETTLE_SHARE * gpu,
                _ => false,
            };
        self.last_gpu = gpu;
        // The frame rate is smoothed as the GPU time is: where it is heading.
        let prev_fps = self.last_fps;
        self.last_fps = fps;
        let fps_heading = match (fps, prev_fps) {
            (Some(fps), Some(prev)) => Some(prev + (fps - prev) / STATS_EMA),
            _ => None,
        };
        if now - self.tuned_at < TUNE_GAP_MS {
            return out;
        }
        let budget = frame_budget(summary.refresh_ms);
        let target = 1000.0 / budget;
        let taa = view.taa_scale.map(|own| self.taa_scale.unwrap_or(own));
        let fps_holds = fps.is_some_and(|fps| fps >= target * FPS_MISS_SHARE);
        // A capped frame rate clears once the rate holds a few reports, or
        // when its time is up.
        self.hold_count = if fps_holds { self.hold_count + 1 } else { 0 };
        if self.rate_capped
            && (self.hold_count >= CAP_CLEAR_REPORTS || now - self.capped_at > self.capped_ttl)
        {
            self.rate_capped = false;
        }
        // Rising toward the line, by where the smoothed rate is heading: the
        // smoothing still carrying a lowering's (or warm-up's) end, not a
        // frame being missed (the frame rate's `catching_up`).
        let recovering = match (fps, prev_fps, fps_heading) {
            (Some(fps), Some(prev), Some(heading)) => {
                fps > prev && heading >= target * FPS_MISS_SHARE
            }
            _ => false,
        };
        // In the opening, missed frames are warm-up's, unless the frame rate
        // is under OPENING_CRISIS_FPS_SHARE for OPENING_CRISIS_REPORTS
        // reports in a row.
        let crisis =
            !self.rate_capped && fps.is_some_and(|fps| fps < target * OPENING_CRISIS_FPS_SHARE);
        self.crisis_count = if opening && crisis {
            self.crisis_count + 1
        } else {
            0
        };
        // Missed frames say nothing now ...
        let excused = opening && !crisis;
        // ... nor lower anything yet.
        let held_back = opening && self.crisis_count < OPENING_CRISIS_REPORTS;
        out.struggling = self.judge_struggle(summary, budget, view, taa, excused);
        if view.user {
            if excused {
                self.advice = None;
            } else {
                out.advice = self.advise(summary, budget, view, may_raise);
            }
            return out;
        }
        self.moves.retain(|at| now - at < MOVE_WINDOW_MS);
        // A lowering on missed frames must gain frame rate, judged on where
        // the smoothed rate is heading against the lower of the reading and
        // its heading when it was made (a rate still falling then). If it
        // gained and the rate holds, it is proven (an early one is
        // counter-checked first); if it did not gain, it was not the pixels:
        // the levers go back to where they were before it, no other lever is
        // tried, and missed frames move nothing more for a while. No verdict
        // without a frame rate, nor in another context than the lowering's
        // (its rate is no baseline there: the lowering stays unproven).
        if let Some(probe) = self.probe.filter(|p| p.pending && fps.is_some()) {
            if probe.context != context {
                self.probe = Some(Probe {
                    pending: false,
                    fps: None,
                    ..probe
                });
            } else {
                let rate = fps_heading.or(fps);
                let gained = matches!((rate, probe.fps), (Some(rate), Some(was)) if rate > was * RATE_CAP_GAIN);
                if !gained {
                    self.probe = None;
                    self.over_count = 0;
                    self.cap_rate(now);
                    self.no_gain = true;
                    self.restore(probe.before, view, taa, now, &mut out);
                    return out;
                }
                if fps_holds {
                    self.settle(probe);
                } else {
                    self.probe = Some(Probe {
                        pending: false,
                        ..probe
                    });
                }
            }
        } else if let Some(probe) = self
            .probe
            .filter(|p| !p.pending && p.context == context && fps_holds && !opening)
        {
            // Gained but still short then, or judged afresh since: the frame
            // rate holds at these levers now.
            self.settle(probe);
        }
        let raise_ok = may_raise || self.raise_until.is_some_and(|until| now <= until);
        // A counter-check: an early lowering that held goes back at a quiet
        // moment (TAA's lever any time: no resize); back and held, proven.
        if let Some(recheck) = self.recheck {
            match recheck.back_at {
                None => {
                    let origin = recheck.origin;
                    let canvas_up = origin.canvas > view.scale + 0.01;
                    let taa_up = matches!((origin.taa, taa), (Some(o), Some(t)) if o > t + 0.01);
                    if !canvas_up && !taa_up {
                        // Back up already (raised by the figures).
                        self.recheck = None;
                    } else if !opening
                        && self
                            .grace_from
                            .is_some_and(|at| now - at >= RAISE_WARMUP_MS)
                        && fps_holds
                        && !self.rate_capped
                        && self.check.is_none()
                        && (raise_ok || !canvas_up)
                    {
                        self.rechecked = true;
                        self.recheck = Some(Recheck {
                            back_at: Some(now),
                            ..recheck
                        });
                        self.over_count = 0;
                        self.restore(origin, view, taa, now, &mut out);
                        return out;
                    }
                }
                Some(at) => {
                    if context == recheck.context
                        && fps_holds
                        && self.over_count == 0
                        && now - at >= RECHECK_HOLD_MS
                    {
                        self.recheck = None;
                    }
                }
            }
        }
        let reading = gpu.map(|ms| Sample {
            at: now,
            pixels: view.native_pixels * view.scale * view.scale,
            taa,
            context,
            ms,
        });
        let sample = reading.filter(|_| settled);
        // Where the smoothed GPU time is heading (the report before plus the
        // change over the stats' smoothing).
        let heading = match (gpu, previous) {
            (Some(gpu), Some(previous)) => Some(previous + (gpu - previous) / STATS_EMA),
            _ => None,
        };
        // What a raise goes by: a settled reading at least RAISE_SETTLE_MS
        // after a change, or where it is heading if that is higher (a few
        // seconds after a move the 2% test passes a reading still a few
        // percent short of where the smoothing goes).
        let figure = gpu
            .filter(|_| settled && self.changed_at.is_none_or(|at| now - at >= RAISE_SETTLE_MS))
            .map(|gpu| heading.map_or(gpu, |heading| gpu.max(heading)));
        let slow = self.observe(reading, sample, now);
        let missed = !self.rate_capped
            && !recovering
            && fps.is_some_and(|fps| fps < target * FPS_MISS_SHARE);
        let holding = !self.rate_capped && fps_holds;
        // A lowering on the GPU time alone: did the reading fall as the
        // pixels did? If not, back, and the GPU time alone lowers no more.
        if let (Some(probe), Some(sample)) = (
            self.gpu_probe,
            sample.filter(|s| self.gpu_probe.is_some_and(|p| p.context == s.context)),
        ) {
            self.gpu_probe = None;
            let share = RAISE_FIXED_SHARE;
            let expected = probe.before * (share + (1.0 - share) * sample.pixels / probe.pixels);
            if probe.before - sample.ms < PROBE_FALL_SHARE * (probe.before - expected) {
                self.gpu_lowering_off = true;
                self.over_count = 0;
                self.failed_canvas = probe.failed;
                if (view.scale - probe.from).abs() >= 0.01 {
                    self.counted_canvas(probe.from, now, &mut out);
                }
                self.moved_at = None;
                return out;
            }
        }
        // A trial is judged on the GPU time it is heading for: two reports
        // agreeing, kept within its line. A failed one goes back at the next
        // good moment (no resize over the action), at once on missed frames.
        if let Some(check) = self.check {
            if let Some(trial) = check.trial {
                let line = budget * self.trial_line(context, now, taa);
                let verdict = if trial.failed || missed || now - trial.at > TRIAL_WATCH_MS {
                    Some(false)
                } else {
                    match (heading, trial.heading) {
                        (Some(a), Some(b)) if (a - b).abs() <= TRIAL_AGREE * a.max(b) => {
                            Some((a + b) / 2.0 <= line)
                        }
                        _ => None,
                    }
                };
                match verdict {
                    Some(true) => self.check = None,
                    Some(false) => {
                        if !trial.failed {
                            self.trial_failed(trial.to, now);
                        }
                        if missed || raise_ok {
                            self.check = None;
                            self.over_count = 0;
                            if let Some(from) = check.canvas {
                                if (view.scale - from).abs() >= 0.01 {
                                    self.counted_canvas(from, now, &mut out);
                                }
                            }
                            self.moved_at = None;
                            return out;
                        }
                        self.check = Some(Check {
                            trial: Some(Trial {
                                failed: true,
                                ..trial
                            }),
                            ..check
                        });
                    }
                    None => {
                        self.check = Some(Check {
                            trial: Some(Trial { heading, ..trial }),
                            ..check
                        });
                    }
                }
            }
        }
        let mut lower = None;
        let mut gpu_only = false;
        match gpu {
            // No GPU figure (no timestamp queries, or none fresh): the frame
            // rate.
            None => {
                let over = !self.rate_capped
                    && !excused
                    && !recovering
                    && fps.is_some_and(|fps| fps < target * NO_TIMING_FPS_SHARE);
                self.over_count = if over { self.over_count + 1 } else { 0 };
                if self.over_count >= 2 && !held_back {
                    lower = Some(Lowering::Factor(NO_TIMING_FACTOR));
                }
            }
            Some(gpu) => {
                let heavy = gpu > budget * GPU_OVER;
                // Still coming down, the frame rate held: the smoothed
                // figure catching up with a lowering overstates the frame.
                let catching_up =
                    holding && previous.is_some_and(|p| gpu < p * (1.0 - SETTLE_SHARE));
                let missing = missed && !excused && gpu > budget * GPU_AIM;
                // The GPU time alone: only a canvas above native comes down
                // for it, while that shows it helps (not in the opening: its
                // readings are warm-up's).
                let alone = heavy
                    && !missing
                    && !catching_up
                    && !opening
                    && view.scale > 1.0 + 1e-3
                    && !self.gpu_lowering_off
                    && self.moves.len() < MOVE_BUDGET;
                self.over_count = if missing || alone {
                    self.over_count + 1
                } else {
                    0
                };
                if missing && self.over_count >= 2 && !held_back {
                    lower = Some(Lowering::Gpu(gpu));
                } else if alone && self.over_count >= if slow { HEAVY_HOLD_REPORTS } else { 2 } {
                    lower = Some(Lowering::Gpu(gpu));
                    gpu_only = true;
                }
            }
        }
        // A raise is checked: two settled readings over its line put it back.
        let mut take_back = None;
        if let (None, Some(check), Some(sample)) = (
            lower,
            self.check.filter(|check| check.trial.is_none()),
            sample,
        ) {
            if sample.ms > budget * self.check_line(context, now, taa, holding) {
                let strikes = check.strikes + 1;
                self.check = Some(Check { strikes, ..check });
                if strikes >= 2 {
                    take_back = Some(check);
                }
            } else {
                self.check = None;
            }
        }
        if let Some(check) = take_back {
            self.check = None;
            self.over_count = 0;
            self.pending = None;
            if let Some(from) = check.canvas {
                self.canvas_fails += 1;
                self.failed_canvas = fail(self.failed_canvas, view.scale, now, self.canvas_fails);
                if (view.scale - from).abs() >= 0.01 {
                    self.counted_canvas(from, now, &mut out);
                }
            }
            if let (Some(from), Some(current)) = (check.taa, taa) {
                self.taa_fails += 1;
                self.failed_taa = fail(self.failed_taa, current, now, self.taa_fails);
                if (current - from).abs() >= 0.01 {
                    self.move_taa(from, now, &mut out);
                }
            }
            return out;
        }
        let warm = now - ready_at >= RAISE_WARMUP_MS;
        if let Some(lowering) = lower {
            self.over_count = 0;
            let trial = self.check.and_then(|check| check.trial.map(|t| (check, t)));
            self.check = None;
            self.pending = None;
            let before = self.levers(view.scale, taa);
            if let Some((check, trial)) = trial {
                // A trial that reads heavy before its verdict (or failed and
                // waiting for a good moment): back where it came from.
                if !trial.failed {
                    self.trial_failed(trial.to, now);
                }
                if let Some(from) = check
                    .canvas
                    .filter(|from| (view.scale - from).abs() >= 0.01)
                {
                    self.counted_canvas(from, now, &mut out);
                }
            } else if gpu_only {
                self.lower_alone(lowering, budget, now, view, taa, context, holding, &mut out);
            } else {
                // Missed frames: the lowering must show it helps (busy GPU
                // or not: a reading the same at every scale is not pixels).
                self.lower(lowering, budget, now, view, taa, context, &mut out);
                if out.canvas.is_some() || out.taa.is_some() {
                    // Judged against the lower of the reading and its
                    // heading (a rate still falling as it was made). Early
                    // (not a crisis): counter-checked once proven. A chain
                    // of lowerings keeps its origin.
                    let early = !(opening && crisis)
                        && !self.rechecked
                        && self
                            .grace_from
                            .is_some_and(|at| now - at < EARLY_LOWERING_MS);
                    let chain = self.probe.filter(|p| !p.pending);
                    self.recheck = None;
                    self.probe = Some(Probe {
                        before,
                        origin: chain.map_or(before, |p| p.origin),
                        fps: fps.map(|fps| fps_heading.map_or(fps, |h| fps.min(h))),
                        pending: true,
                        context,
                        early: early || chain.is_some_and(|p| p.early),
                    });
                }
            }
        } else if self.check.is_none()
            && warm
            && self.over_count == 0
            && self.moves.len() < MOVE_BUDGET
        {
            if raise_ok {
                let pending = self.pending.take();
                let before = (view.scale, taa);
                if let Some(to) = pending
                    .filter(|_| holding)
                    .and_then(|p| self.pending_to(p, now, view, taa, context))
                {
                    self.raise_until = None;
                    self.counted_canvas(to, now, &mut out);
                } else if let Some(gpu) = figure {
                    self.raise_until = None;
                    let moment = Moment {
                        holding,
                        slow,
                        heading,
                    };
                    self.raise(gpu, budget, moment, now, view, taa, context, &mut out);
                }
                if (out.canvas.is_some() || out.taa.is_some()) && self.check.is_none() {
                    self.check = Some(Check {
                        strikes: 0,
                        canvas: out.canvas.map(|_| before.0),
                        taa: out.taa.and(before.1),
                        trial: None,
                    });
                }
            } else if let (Some(gpu), true) = (figure, holding) {
                self.pending = self.plan(gpu, budget, now, view, taa, context, holding);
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

    /// The levers as they are, with the failures remembered now.
    fn levers(&self, canvas: f64, taa: Option<f64>) -> Levers {
        Levers {
            canvas,
            taa,
            failed_canvas: self.failed_canvas,
            failed_taa: self.failed_taa,
            canvas_fails: self.canvas_fails,
            taa_fails: self.taa_fails,
        }
    }

    /// Back to `levers`: the failures remembered then, the canvas (a move
    /// that counts toward [`MOVE_BUDGET`]) and TAA's render scale.
    fn restore(
        &mut self,
        levers: Levers,
        view: &TuneView,
        taa: Option<f64>,
        now: f64,
        out: &mut TuneOutcome,
    ) {
        self.failed_canvas = levers.failed_canvas;
        self.failed_taa = levers.failed_taa;
        self.canvas_fails = levers.canvas_fails;
        self.taa_fails = levers.taa_fails;
        if (view.scale - levers.canvas).abs() >= 0.01 {
            self.counted_canvas(levers.canvas, now, out);
        }
        if let (Some(was), Some(current)) = (levers.taa, taa) {
            if (current - was).abs() >= 0.01 {
                self.move_taa(was, now, out);
            }
        }
        self.moved_at = None;
    }

    /// The frame rate is capped by something else (a lowering gained
    /// nothing): missed frames move nothing until it clears
    /// ([`CAP_CLEAR_REPORTS`], or its time, doubling each time).
    fn cap_rate(&mut self, now: f64) {
        self.rate_capped = true;
        self.caps += 1;
        self.capped_at = now;
        self.capped_ttl = (FAILED_TTL_MS * f64::from(1u32 << self.caps.saturating_sub(1).min(8)))
            .min(FAILED_TTL_MAX_MS);
        self.hold_count = 0;
    }

    /// A lowering that gained and holds: proven, or for an early one that
    /// has had no counter-check this grace, counter-checked.
    fn settle(&mut self, probe: Probe) {
        self.probe = None;
        self.no_gain = false;
        if probe.early && !self.rechecked {
            self.recheck = Some(Recheck {
                origin: probe.origin,
                back_at: None,
                context: probe.context,
            });
        }
    }

    fn move_canvas(&mut self, scale: f64, now: f64, out: &mut TuneOutcome) {
        out.canvas = Some(scale);
        self.changed_at = Some(now);
        self.calibrated = true;
        self.pending = None;
        self.gpu_probe = None;
        self.tuned_at = now;
    }

    /// A canvas move that answers no missed frame: it counts toward
    /// [`MOVE_BUDGET`].
    fn counted_canvas(&mut self, scale: f64, now: f64, out: &mut TuneOutcome) {
        self.moves.push(now);
        self.move_canvas(scale, now, out);
    }

    fn move_taa(&mut self, scale: f64, now: f64, out: &mut TuneOutcome) {
        self.changed_at = Some(now);
        self.taa_scale = Some(scale);
        out.taa = Some(scale);
        self.calibrated = true;
        self.pending = None;
        self.gpu_probe = None;
        self.tuned_at = now;
    }

    /// A trial to `to` failed: the scale counts as failed, and trials pause.
    fn trial_failed(&mut self, to: f64, now: f64) {
        self.trial_fails += 1;
        self.trial_after = Some(now + TRIAL_BACKOFF_MS);
        self.canvas_fails += 1;
        self.failed_canvas = fail(self.failed_canvas, to, now, self.canvas_fails);
    }

    /// A menu's latest settled reading, if it is believed: at this TAA
    /// scale, recent.
    fn menu_reference(&self, now: f64, taa: Option<f64>) -> Option<Sample> {
        self.menu_ref
            .filter(|r| r.taa == taa && now - r.at <= MOMENT_WINDOW_MS)
    }

    /// Play's peak reading that is believed (at this TAA scale, recent):
    /// the one at `pixels` if play was measured there, else the frame play
    /// was measured at last.
    fn peak(&self, now: f64, taa: Option<f64>, pixels: f64) -> Option<Sample> {
        let believed = || {
            self.play_peaks
                .iter()
                .filter(move |p| p.taa == taa && now - p.at <= MOMENT_WINDOW_MS)
        };
        believed()
            .find(|p| (p.pixels - pixels).abs() <= 1e-6 * pixels)
            .or_else(|| believed().max_by(|a, b| a.at.total_cmp(&b.at)))
            .copied()
    }

    /// Play's cost over a menu's: as learned here, else as seeded.
    fn ratio(&self) -> Option<f64> {
        self.learned_ratio.or(self.seeded_ratio)
    }

    fn play_cost(&self, now: f64, taa: Option<f64>) -> PlayCost {
        if self.peak(now, taa, 0.0).is_some() || self.ratio().is_some() {
            PlayCost::Known
        } else if !self.play_seen && self.first_at.is_some_and(|at| now - at >= MENU_ALONE_MS) {
            PlayCost::Alone
        } else {
            PlayCost::Unknown
        }
    }

    /// Where a raise holds `context`: play to [`GPU_AIM`]; a menu to
    /// [`GPU_MENU_AIM`] once play's cost is known and the frame rate holds.
    fn aim_of(&self, context: TuneContext, now: f64, taa: Option<f64>, holding: bool) -> f64 {
        match context {
            TuneContext::Menu if holding && self.play_cost(now, taa) == PlayCost::Known => {
                GPU_MENU_AIM
            }
            _ => GPU_AIM,
        }
    }

    /// Over this share, a settled reading after a raise is a strike.
    fn check_line(&self, context: TuneContext, now: f64, taa: Option<f64>, holding: bool) -> f64 {
        if self.aim_of(context, now, taa, holding) > GPU_AIM {
            GPU_OVER
        } else {
            RAISE_CHECK
        }
    }

    /// A trial is made under and kept within this share: play's aim in
    /// play; in a menu [`TRIAL_KEEP`], [`TRIAL_FIRST_KEEP`] while play's cost
    /// is unknown.
    fn trial_line(&self, context: TuneContext, now: f64, taa: Option<f64>) -> f64 {
        match context {
            TuneContext::Play => GPU_AIM,
            TuneContext::Menu if self.play_cost(now, taa) == PlayCost::Unknown => TRIAL_FIRST_KEEP,
            TuneContext::Menu => TRIAL_KEEP,
        }
    }

    /// Missed frames: down to where the cost model puts the GPU at the aim
    /// (by `NO_TIMING_FACTOR` without a GPU figure), the levers in order.
    #[allow(clippy::too_many_arguments)]
    fn lower(
        &mut self,
        lowering: Lowering,
        budget: f64,
        now: f64,
        view: &TuneView,
        taa: Option<f64>,
        context: TuneContext,
        out: &mut TuneOutcome,
    ) {
        let aim = budget * GPU_AIM;
        let factor = |share: f64| match lowering {
            Lowering::Gpu(gpu) => room(aim, gpu, share).sqrt(),
            Lowering::Factor(factor) => factor,
        };
        let canvas_factor = match lowering {
            Lowering::Gpu(gpu) => factor(self.fixed_share(gpu, now, taa, context)),
            Lowering::Factor(f) => f,
        };
        let scale = view.scale;
        if let (Some(own), Some(current)) = (view.taa_scale, taa) {
            // A canvas above native comes back down to native first: that
            // extra is the luxury, and per millisecond it gives more samples
            // than a larger canvas TAA upscales to.
            if scale > 1.0 + 1e-3 {
                let target = self
                    .stepped(scale, scale * canvas_factor, view.step)
                    .max(1.0);
                if scale - target >= 0.01 {
                    self.canvas_failed(scale, now);
                    self.move_canvas(target, now, out);
                    return;
                }
            }
            // Then TAA's own render scale, down to its floor.
            if current > TAA_MIN_SCALE + 1e-3 {
                let target = self
                    .stepped(current, current * factor(RAISE_FIXED_SHARE), view.step)
                    .max(TAA_MIN_SCALE)
                    .min(own);
                if current - target >= 0.01 {
                    self.taa_fails += 1;
                    self.failed_taa = fail(self.failed_taa, current, now, self.taa_fails);
                    self.move_taa(target, now, out);
                    return;
                }
            }
            // TAA already at its floor: the canvas, below native.
        }
        let target = self
            .stepped(scale, scale * canvas_factor, view.step)
            .max(view.min_scale)
            .min(view.tune_ceiling);
        if scale - target >= 0.01 {
            self.canvas_failed(scale, now);
            self.move_canvas(target, now, out);
        }
    }

    fn canvas_failed(&mut self, scale: f64, now: f64) {
        self.canvas_fails += 1;
        self.failed_canvas = fail(self.failed_canvas, scale, now, self.canvas_fails);
    }

    /// The GPU time alone: a canvas above native toward native, by the cost
    /// model, watched by a probe.
    #[allow(clippy::too_many_arguments)]
    fn lower_alone(
        &mut self,
        lowering: Lowering,
        budget: f64,
        now: f64,
        view: &TuneView,
        taa: Option<f64>,
        context: TuneContext,
        holding: bool,
        out: &mut TuneOutcome,
    ) {
        let Lowering::Gpu(gpu) = lowering else {
            return;
        };
        let scale = view.scale;
        let aim = budget * self.aim_of(context, now, taa, holding);
        let share = self.fixed_share(gpu, now, taa, context);
        let target = self
            .stepped(scale, scale * room(aim, gpu, share).sqrt(), view.step)
            .max(1.0);
        if scale - target < 0.01 {
            return;
        }
        let failed = self.failed_canvas;
        self.canvas_failed(scale, now);
        self.counted_canvas(target, now, out);
        self.gpu_probe = Some(GpuProbe {
            from: scale,
            context,
            pixels: view.native_pixels * scale * scale,
            before: gpu,
            failed,
        });
    }

    /// How many times the pixels a frame has now it may have: the reading
    /// now (`gpu`, in `context`) within `limit` of `budget`; a menu's
    /// believed reading within its aim; play's peaks (or, from a menu, play's
    /// ratio) within [`GPU_AIM`]. The canvas lever (`learned`) predicts with
    /// a measured pair's share where there is one; TAA's with
    /// [`RAISE_FIXED_SHARE`].
    #[allow(clippy::too_many_arguments)]
    fn room_for(
        &self,
        gpu: f64,
        budget: f64,
        now: f64,
        view: &TuneView,
        taa: Option<f64>,
        context: TuneContext,
        limit: f64,
        learned: bool,
        holding: bool,
    ) -> f64 {
        let share = |ms: f64, each: TuneContext| {
            if learned {
                self.fixed_share(ms, now, taa, each)
            } else {
                RAISE_FIXED_SHARE
            }
        };
        let pixels = view.native_pixels * view.scale * view.scale;
        let mut fit = room(budget * limit, gpu, share(gpu, context));
        if context == TuneContext::Play {
            if let Some(m) = self.menu_reference(now, taa) {
                let aim = budget * self.aim_of(TuneContext::Menu, now, taa, holding);
                fit = fit.min(room(aim, m.ms, share(m.ms, TuneContext::Menu)) * m.pixels / pixels);
            }
        }
        // Play's peaks: within the limit when play is the context watched,
        // else within play's aim.
        let aim = budget
            * if context == TuneContext::Play {
                limit
            } else {
                GPU_AIM
            };
        match (self.peak(now, taa, pixels), context, self.ratio()) {
            (Some(p), _, _) => {
                fit = fit.min(room(aim, p.ms, share(p.ms, TuneContext::Play)) * p.pixels / pixels);
            }
            (None, TuneContext::Menu, Some(ratio)) => {
                fit = fit.min(room(aim, gpu * ratio, share(gpu, context)));
            }
            _ => {}
        }
        fit
    }

    /// The canvas raise the figures allow now, if one is worth a resize.
    #[allow(clippy::too_many_arguments)]
    fn canvas_raise(
        &self,
        gpu: f64,
        budget: f64,
        now: f64,
        view: &TuneView,
        taa: Option<f64>,
        context: TuneContext,
        holding: bool,
    ) -> Option<f64> {
        let limit = self.aim_of(context, now, taa, holding);
        if !(gpu > 0.0 && gpu < budget * limit) {
            return None;
        }
        let scale = view.scale;
        let fit = scale
            * self
                .room_for(gpu, budget, now, view, taa, context, limit, true, holding)
                .sqrt();
        let target = self
            .stepped(scale, fit, view.step)
            .min(view.tune_ceiling)
            .min(cap(self.failed_canvas, now, view.step));
        let gain = (scale * RAISE_MIN_GAIN).min(2.0 * view.step);
        (target - scale >= gain - 1e-9).then_some(target)
    }

    #[allow(clippy::too_many_arguments)]
    fn raise(
        &mut self,
        gpu: f64,
        budget: f64,
        moment: Moment,
        now: f64,
        view: &TuneView,
        taa: Option<f64>,
        context: TuneContext,
        out: &mut TuneOutcome,
    ) {
        let Moment {
            holding,
            slow,
            heading,
        } = moment;
        if let (Some(own), Some(current)) = (view.taa_scale, taa) {
            // TAA's own lever first, back toward the mode's scale (no resize,
            // no hitch: any gain is worth it), held to every context's cost
            // as the canvas is. The canvas only with it back.
            if current < own - 1e-3 {
                let limit = self.aim_of(context, now, taa, holding);
                if !(gpu > 0.0 && gpu < budget * limit) {
                    return;
                }
                let room =
                    self.room_for(gpu, budget, now, view, taa, context, limit, false, holding);
                let target = self
                    .stepped(current, current * room.sqrt(), view.step)
                    .min(own)
                    .min(cap(self.failed_taa, now, view.step));
                if target - current >= 0.01 {
                    self.move_taa(target, now, out);
                }
                return;
            }
        }
        if let Some(target) = self.canvas_raise(gpu, budget, now, view, taa, context, holding) {
            self.counted_canvas(target, now, out);
            return;
        }
        // A trial: one step, watched (see the module docs).
        let may_try = self.trials < TRIAL_MAX && (self.trial_fails == 0 || slow);
        let line = budget * self.trial_line(context, now, taa);
        if !(holding
            && may_try
            && self.trial_after.is_none_or(|after| now >= after)
            && gpu > 0.0
            && gpu < line
            && heading.is_none_or(|heading| heading < line))
        {
            return;
        }
        let scale = view.scale;
        let gain = (scale * RAISE_MIN_GAIN).min(2.0 * view.step);
        let to = on_grid(scale + gain, view.step)
            .min(view.tune_ceiling)
            .min(cap(self.failed_canvas, now, view.step));
        if to - scale < gain - 1e-9 {
            return;
        }
        let fit = scale
            * self
                .room_for(
                    gpu, budget, now, view, taa, context, GPU_OVER, true, holding,
                )
                .sqrt();
        if to <= fit + 1e-9 {
            self.trials += 1;
            self.counted_canvas(to, now, out);
            self.check = Some(Check {
                strikes: 0,
                canvas: Some(scale),
                taa: None,
                trial: Some(Trial {
                    to,
                    at: now,
                    heading: None,
                    failed: false,
                }),
            });
        }
    }

    /// Not a good moment: the raise a settled reading allows, kept for the
    /// next good moment (canvas only; TAA's lever and trials wait for the
    /// moment itself).
    #[allow(clippy::too_many_arguments)]
    fn plan(
        &self,
        gpu: f64,
        budget: f64,
        now: f64,
        view: &TuneView,
        taa: Option<f64>,
        context: TuneContext,
        holding: bool,
    ) -> Option<Pending> {
        if let (Some(own), Some(current)) = (view.taa_scale, taa) {
            if current < own - 1e-3 {
                return None;
            }
        }
        let to = self.canvas_raise(gpu, budget, now, view, taa, context, holding)?;
        let menu = context == TuneContext::Menu || self.menu_reference(now, taa).is_some();
        let play = context == TuneContext::Play || self.play_cost(now, taa) == PlayCost::Known;
        Some(Pending {
            from: view.scale,
            to,
            taa,
            at: now,
            menu,
            play,
        })
    }

    /// A kept raise, if it still holds at this good moment: recent, from
    /// the scale and TAA scale in effect, worked out with this context's
    /// cost, and under any scale that failed since.
    fn pending_to(
        &self,
        pending: Pending,
        now: f64,
        view: &TuneView,
        taa: Option<f64>,
        context: TuneContext,
    ) -> Option<f64> {
        let covers = match context {
            TuneContext::Menu => pending.menu,
            TuneContext::Play => pending.play,
        };
        let to = pending
            .to
            .min(view.tune_ceiling)
            .min(cap(self.failed_canvas, now, view.step));
        (covers
            && now - pending.at <= PENDING_TTL_MS
            && (view.scale - pending.from).abs() < 1e-9
            && pending.taa == taa
            && to - view.scale >= 0.01)
            .then_some(to)
    }

    /// A reading: against the fastest settled one of the same frame, whether
    /// the GPU is in a slow power state (returned). A settled one
    /// (`sample`): the fastest of its frame; once its context has run
    /// [`CONTEXT_SETTLE_MS`], a menu's latest, play's peak of its frame and
    /// play's ratio to a menu; and with the one at the last canvas move, the pair [`Self::fixed_share`] reads (if nothing else changed:
    /// the TAA scale, the context; and not too long after).
    fn observe(&mut self, reading: Option<Sample>, sample: Option<Sample>, now: f64) -> bool {
        let mut slow = false;
        if let Some(reading) = reading {
            self.fastest.retain(|f| now - f.at <= MOMENT_WINDOW_MS);
            slow = self
                .fastest
                .iter()
                .find(|f| f.same_frame(&reading))
                .is_some_and(|f| (FLIP_MIN..=FLIP_MAX).contains(&(reading.ms / f.ms)));
        }
        let teaches = self
            .context_since
            .is_some_and(|(_, since)| now - since >= CONTEXT_SETTLE_MS);
        if let Some(sample) = sample.filter(|_| teaches) {
            match sample.context {
                TuneContext::Menu => self.menu_ref = Some(sample),
                TuneContext::Play => {
                    self.play_peaks.retain(|p| now - p.at <= MOMENT_WINDOW_MS);
                    match self.play_peaks.iter_mut().find(|p| p.same_frame(&sample)) {
                        Some(peak) if sample.ms >= peak.ms => *peak = sample,
                        Some(_) => {}
                        None => self.play_peaks.push(sample),
                    }
                }
            }
            self.learn_ratio(now, sample.taa);
        }
        if let Some(sample) = sample {
            match self.fastest.iter_mut().find(|f| f.same_frame(&sample)) {
                Some(fastest) if sample.ms < fastest.ms => *fastest = sample,
                Some(_) => {}
                None => self.fastest.push(sample),
            }
        }
        if let (Some(before), Some(after)) = (self.moved_at, sample) {
            self.moved_at = None;
            let spread = (after.pixels - before.pixels).abs();
            if after.at - before.at <= LEARN_WINDOW_MS
                && before.taa == after.taa
                && before.context == after.context
                && spread >= LEARN_MIN_SPREAD * after.pixels.max(before.pixels)
            {
                self.pair = Some((before, after));
            }
        }
        slow
    }

    /// Play's peak (at the menu's pixels, else the latest frame's) over the
    /// menu's latest, carried to the same pixels with [`RAISE_FIXED_SHARE`],
    /// at the same TAA scale.
    fn learn_ratio(&mut self, now: f64, taa: Option<f64>) {
        let Some(menu) = self.menu_reference(now, taa) else {
            return;
        };
        let share = RAISE_FIXED_SHARE;
        let ratio = self
            .peak(now, taa, menu.pixels)
            .map(|p| p.ms / (menu.ms * (share + (1.0 - share) * p.pixels / menu.pixels)));
        if let Some(ratio) = ratio.filter(|r| r.is_finite()) {
            self.learned_ratio = Some(ratio.clamp(PLAY_RATIO_MIN, PLAY_RATIO_MAX));
        }
    }

    /// The share of `gpu` that does not grow with the pixel count: from a
    /// recent measured pair at this TAA scale and in this context, else
    /// [`RAISE_FIXED_SHARE`].
    fn fixed_share(&self, gpu: f64, now: f64, taa: Option<f64>, context: TuneContext) -> f64 {
        if let Some((a, b)) = self.pair {
            let per_pixel = (b.ms - a.ms) / (b.pixels - a.pixels);
            if b.taa == taa
                && b.context == context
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

    /// The last resort (see the module docs). Not on the opening's warm-up
    /// (`excused`).
    fn judge_struggle(
        &mut self,
        summary: &TuneSummary,
        budget: f64,
        view: &TuneView,
        taa: Option<f64>,
        excused: bool,
    ) -> Option<Struggle> {
        if self.struggled {
            return None;
        }
        if excused {
            self.struggle_count = 0;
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
        // The levers do not help (a lowering gained nothing and went back):
        // the frame rate under STRUGGLE_FPS_SHARE is the last resort's too,
        // the levers where they are, the GPU figure and the cap aside (a
        // CPU-bound phone, a 30 fps cap; not a 50 Hz display at 50 fps).
        let unhelped = self.no_gain
            && summary
                .fps
                .is_some_and(|fps| fps < target * STRUGGLE_FPS_SHARE);
        self.struggle_count = if (at_floor && missing) || unhelped {
            self.struggle_count + 1
        } else {
            0
        };
        if self.struggle_count < STRUGGLE_REPORTS {
            return None;
        }
        self.struggled = true;
        if at_floor {
            self.floor = Some((view.scale, taa));
        }
        Some(Struggle {
            gpu_ms: summary.gpu_ms,
            fps: summary.fps,
            budget,
        })
    }

    /// A user's resolution: advice if it is well off, after
    /// [`ADVICE_REPORTS`] of the same reading in a row. "Slow" needs frames
    /// missed at it (or the GPU over the whole budget): a high GPU reading
    /// with the frame rate held may be a slow power state. Room for more is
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
        let target = 1000.0 / budget;
        let missed =
            !self.rate_capped && summary.fps.is_some_and(|fps| fps < target * FPS_MISS_SHARE);
        let mut kind = None;
        let mut factor = 1.0;
        if let Some(gpu) = summary.gpu_ms {
            factor = (budget * GPU_AIM / gpu).sqrt();
            if gpu > budget || (missed && gpu > budget * GPU_AIM) {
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
                .is_some_and(|fps| fps < target * NO_TIMING_FPS_SHARE)
        {
            kind = Some(AdviceKind::Slow);
            factor = NO_TIMING_FACTOR;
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
            /// The context (0.1.9); absent: `may_raise`'s.
            #[serde(default)]
            context: Option<TuneContext>,
            /// Overrides of the view for this and later reports.
            #[serde(default)]
            view: Option<serde_json::Value>,
            #[serde(default)]
            expect: Expect,
        },
        Resized {
            now: f64,
        },
        Restart {
            now: f64,
        },
        StartProven {
            expect: bool,
        },
        ResumeTaa {
            scale: Option<f64>,
        },
        #[serde(rename_all = "camelCase")]
        SeedPlayRatio {
            ratio: Option<f64>,
        },
        PlayRatio {
            expect: Option<f64>,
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
                    Step::Restart { now } => tuner.restart(*now),
                    Step::StartProven { expect } => {
                        assert_eq!(tuner.start_proven(), *expect, "{at}: start proven");
                    }
                    Step::SeedPlayRatio { ratio } => tuner.seed_play_ratio(*ratio),
                    Step::ResumeTaa { scale } => tuner.resume_taa(*scale),
                    Step::PlayRatio { expect } => {
                        let got = tuner.play_ratio().map(|r| (r * 1e6).round() / 1e6);
                        assert!(same(got, *expect), "{at}: play ratio {got:?}");
                    }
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
                        context,
                        view: patch,
                        expect,
                    } => {
                        merge(&mut view, patch);
                        let context =
                            context.unwrap_or_else(|| TuneContext::from_may_raise(*may_raise));
                        let out = tuner.report_in(*now, summary, &view, *may_raise, context);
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
        assert_eq!(steady(&mut tuner, 9000.0, 9.5, &view, true).canvas, None);
        assert!(steady(&mut tuner, 15_000.0, 9.6, &view, true)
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

    /// A model GPU (as fixtures/gen-tune.mjs): Dreidel Derby's title on an
    /// M1 Max at 1536x864 (8.05 ms at 100%, 13.8 at 145%, the fast power
    /// state), affine in the canvas pixels and TAA's scale squared; the slow
    /// state 1.4× every frame, left when a frame runs over `step_up` of the
    /// budget. The stats' EMA (0.35) and a ±0.3% wobble on each report.
    struct Model {
        a: f64,
        b: f64,
        slow: bool,
        step_up: Option<f64>,
        ema: Option<f64>,
        n: u32,
    }

    impl Model {
        fn title(slow: bool, step_up: Option<f64>) -> Self {
            Self {
                a: 2.84,
                b: 3.93,
                slow,
                step_up,
                ema: None,
                n: 0,
            }
        }

        fn frame(&self, view: &TuneView, taa: f64) -> f64 {
            let pixels = view.native_pixels * view.scale * view.scale;
            let fast = self.a + self.b * pixels * taa * taa / 1e6;
            if self.slow {
                fast * 1.4
            } else {
                fast
            }
        }
    }

    /// Reports once a second from `from` to `to`; the canvas moves applied.
    /// Returns the canvas moves.
    fn simulate(
        tuner: &mut TunePolicy,
        view: &mut TuneView,
        model: &mut Model,
        from: f64,
        to: f64,
        may_raise: bool,
    ) -> Vec<f64> {
        let budget = 1000.0 / 60.0;
        let mut moves = Vec::new();
        let mut now = from;
        while now <= to {
            let taa = view
                .taa_scale
                .map_or(1.0, |own| tuner.taa_scale().unwrap_or(own));
            let ms = model.frame(view, taa);
            let ema = model.ema.map_or(ms, |e| e + 0.35 * (ms - e));
            model.ema = Some(ema);
            model.n += 1;
            let wobble = if model.n % 2 == 1 { 1.003 } else { 0.997 };
            let fps = if ms <= budget * 0.97 {
                60.0
            } else {
                (1000.0 / (ms * 1.03)).min(60.0)
            };
            let summary = TuneSummary {
                gpu_ms: Some(ema * wobble),
                fps: Some(fps),
                refresh_ms: Some(16.68),
            };
            if let Some(scale) = tuner.report(now, &summary, view, may_raise).canvas {
                view.scale = scale;
                moves.push(scale);
            }
            if model.slow && model.step_up.is_some_and(|up| ms > budget * up) {
                model.slow = false;
            }
            now += 1000.0;
        }
        moves
    }

    fn dd_view() -> TuneView {
        TuneView {
            native_pixels: 1536.0 * 864.0,
            ..desktop_1x()
        }
    }

    // The 2026-12-04 problem: the same scene settled at 110% in a load whose
    // GPU sat in the slow state, 140% in another. Where macOS steps the GPU up
    // at up to 75% busy (the trial's first step makes it 77%), the slow load
    // ends where the fast one does, give or take a step. Where it waits for
    // 80% or more, a first session with play's cost unknown keeps its one
    // trial within 70% and stays put (the conservative side).
    #[test]
    fn a_slow_power_state_does_not_hold_the_scale_down() {
        let mut fast_view = dd_view();
        let mut tuner = TunePolicy::new();
        tuner.ready(0.0);
        simulate(
            &mut tuner,
            &mut fast_view,
            &mut Model::title(false, None),
            3000.0,
            120_000.0,
            true,
        );
        assert!(fast_view.scale >= 1.35 - 1e-9, "fast: {}", fast_view.scale);
        for (step_up, reaches) in [(0.7, true), (0.75, true), (0.8, false), (0.85, false)] {
            let mut view = dd_view();
            let mut tuner = TunePolicy::new();
            tuner.ready(0.0);
            let mut model = Model::title(true, Some(step_up));
            let moves = simulate(&mut tuner, &mut view, &mut model, 3000.0, 600_000.0, true);
            if reaches {
                assert!(
                    view.scale >= fast_view.scale - 0.05 - 1e-9,
                    "slow, stepping up over {step_up}: {} (fast {})",
                    view.scale,
                    fast_view.scale
                );
            } else {
                assert!(
                    moves.len() <= 2,
                    "slow, stepping up over {step_up}: {moves:?}"
                );
            }
        }
    }

    // A GPU that never leaves the slow state: one failed trial, then still.
    #[test]
    fn a_gpu_that_stays_slow_costs_one_failed_trial_then_nothing_moves() {
        let mut view = dd_view();
        let mut tuner = TunePolicy::new();
        tuner.ready(0.0);
        let mut model = Model::title(true, None);
        let moves = simulate(&mut tuner, &mut view, &mut model, 3000.0, 600_000.0, true);
        let downs = moves.windows(2).filter(|w| w[1] < w[0]).count();
        assert!(downs <= 1, "{moves:?}");
        assert!(moves.len() <= 3, "{moves:?}");
        // Whatever it kept reads within the trial line.
        let last = model.frame(&view, 1.0);
        assert!(last <= 1000.0 / 60.0 * TRIAL_KEEP, "{last}");
    }

    // Ten minutes of a steady scene in the fast state: a handful of moves,
    // then none (no flapping between a trial and its failure).
    #[test]
    fn a_steady_scene_settles() {
        let mut view = dd_view();
        let mut tuner = TunePolicy::new();
        tuner.ready(0.0);
        let mut model = Model::title(false, None);
        let moves = simulate(&mut tuner, &mut view, &mut model, 3000.0, 600_000.0, true);
        assert!(moves.len() <= 3, "{moves:?}");
        let late = simulate(
            &mut tuner, &mut view, &mut model, 601_000.0, 900_000.0, true,
        );
        assert!(late.is_empty(), "{late:?}");
    }

    fn retina() -> TuneView {
        TuneView {
            tune_ceiling: 1.0,
            ceiling: 1.0,
            taa_scale: Some(0.67),
            native_pixels: 3024.0 * 1964.0,
            ..desktop_1x()
        }
    }

    fn at(gpu: Option<f64>, fps: f64) -> TuneSummary {
        TuneSummary {
            gpu_ms: gpu,
            fps: Some(fps),
            refresh_ms: Some(16.68),
        }
    }

    // 2026-12-07: the opening (55 fps, 16.97 ms whatever the scale) lowers
    // nothing for OPENING_GRACE_MS; past it, two reports lower as ever.
    #[test]
    fn the_opening_lowers_nothing_until_the_grace_ends() {
        let mut tuner = TunePolicy::new();
        tuner.ready(0.0);
        let view = retina();
        let mut now = 3000.0;
        while now < OPENING_GRACE_MS {
            let out = tuner.report(now, &at(Some(16.97), 55.0), &view, false);
            assert_eq!(out, TuneOutcome::default(), "{now}");
            now += 1000.0;
        }
        assert_eq!(
            tuner.report(now, &at(Some(16.97), 55.0), &view, false).taa,
            None
        );
        let out = tuner.report(now + 1000.0, &at(Some(16.95), 55.0), &view, false);
        assert_eq!(out.taa, Some(0.5));
        assert!(!tuner.start_proven(), "awaits its verdict");
    }

    // ... unless the frame rate is under 36 fps, three reports in a row.
    #[test]
    fn the_opening_lowers_under_the_crisis_line_after_three_reports() {
        let mut tuner = TunePolicy::new();
        tuner.ready(0.0);
        let view = retina();
        for now in [3000.0, 4000.0] {
            assert_eq!(
                tuner.report(now, &at(Some(38.0), 25.0), &view, false).taa,
                None
            );
        }
        // A report over the line breaks the run.
        assert_eq!(
            tuner
                .report(5000.0, &at(Some(25.0), 40.0), &view, false)
                .taa,
            None
        );
        for now in [6000.0, 7000.0] {
            assert_eq!(
                tuner.report(now, &at(Some(38.0), 25.0), &view, false).taa,
                None
            );
        }
        assert_eq!(
            tuner
                .report(8000.0, &at(Some(38.1), 25.0), &view, false)
                .taa,
            Some(0.5)
        );
    }

    // The page visible again: its opening is a warm-up too. A resize is not.
    #[test]
    fn a_restart_is_an_opening_and_a_resize_is_not() {
        let mut tuner = TunePolicy::new();
        tuner.ready(-60_000.0);
        let view = retina();
        tuner.restart(0.0);
        for second in 3..12 {
            let now = f64::from(second) * 1000.0;
            assert_eq!(
                tuner.report(now, &at(Some(16.97), 55.0), &view, false).taa,
                None
            );
        }
        let mut tuner = TunePolicy::new();
        tuner.ready(-60_000.0);
        tuner.resized(0.0);
        assert_eq!(
            tuner
                .report(3000.0, &at(Some(16.97), 55.0), &view, false)
                .taa,
            None
        );
        assert_eq!(
            tuner
                .report(4000.0, &at(Some(16.95), 55.0), &view, false)
                .taa,
            Some(0.5)
        );
    }

    // A lowering that gains nothing was not the pixels: back, no other lever.
    #[test]
    fn a_lowering_that_gains_nothing_goes_back_and_no_other_lever_follows() {
        let mut tuner = TunePolicy::new();
        tuner.ready(-60_000.0);
        let view = retina();
        tuner.report(3000.0, &at(Some(16.97), 55.0), &view, false);
        assert_eq!(
            tuner
                .report(4000.0, &at(Some(16.95), 55.0), &view, false)
                .taa,
            Some(0.5)
        );
        let back = tuner.report(7000.0, &at(Some(16.97), 55.2), &view, false);
        assert_eq!(back.taa, Some(0.67));
        assert!(tuner.start_proven(), "nothing lowered is left");
        for second in 8..60 {
            let now = f64::from(second) * 1000.0;
            let out = tuner.report(now, &at(Some(16.97), 55.0), &view, false);
            assert_eq!(out, TuneOutcome::default(), "{now}");
        }
    }

    // Gained but still short: unproven, and the next lever may follow; the
    // start is proven once the frame rate holds.
    #[test]
    fn a_lowering_is_proven_only_once_the_rate_holds() {
        let mut tuner = TunePolicy::new();
        tuner.ready(-60_000.0);
        let view = retina();
        tuner.report(3000.0, &at(Some(25.0), 40.0), &view, false);
        assert_eq!(
            tuner
                .report(4000.0, &at(Some(25.1), 40.0), &view, false)
                .taa,
            Some(0.5)
        );
        // 40 → 50 fps: gained, still short.
        assert_eq!(
            tuner.report(7000.0, &at(Some(19.0), 50.0), &view, false),
            TuneOutcome::default()
        );
        assert!(!tuner.start_proven());
        // A restart keeps it unproven (its rate before is stale now).
        tuner.restart(8000.0);
        assert!(!tuner.start_proven());
        // Past the grace, the rate holds: proven.
        tuner.report(20_000.0, &at(Some(12.0), 59.0), &view, false);
        assert!(tuner.start_proven());
    }

    /// Loads of Dreidel Derby on the M1 Max at 1512x982 dpr 2 (2026-12-07),
    /// with an adapter's remembered start: each load resumes the levers the
    /// last one remembered when lower, opens at 55 fps reading 16.97 ms
    /// whatever the scale until the GPU steps up at `warm_until`, then costs
    /// what the frame costs in the fast state (`a + b × MP × taa²`, the
    /// stats' EMA on both figures). Remembered as the adapters do: no move
    /// for 30 s, the frame rate held, [`TunePolicy::start_proven`]. Without
    /// `timing`, no GPU figure (the frame rate alone; no raise path).
    fn loads(
        count: u32,
        warm_until: f64,
        a: f64,
        b: f64,
        menu: bool,
        timing: bool,
    ) -> Vec<(f64, f64)> {
        let mut start: (f64, f64) = (1.0, 0.67);
        let mut starts = Vec::new();
        for _ in 0..count {
            let mut view = retina();
            let mut tuner = TunePolicy::new();
            if start.1 < 0.67 - 1e-3 {
                tuner.resume_taa(Some(start.1));
            }
            view.scale = start.0.min(1.0);
            tuner.ready(0.0);
            let (mut gpu, mut fps): (Option<f64>, Option<f64>) = (None, None);
            let mut last_move = 0.0;
            let mut now = 3000.0;
            while now <= 120_000.0 {
                let taa = tuner.taa_scale().unwrap_or(0.67);
                let ms = if now < warm_until {
                    16.97
                } else {
                    a + b * view.native_pixels * view.scale * view.scale * taa * taa / 1e6
                };
                let raw = if now < warm_until {
                    55.0
                } else if ms <= 1000.0 / 60.0 * 0.97 {
                    60.0
                } else {
                    (1000.0 / (ms * 1.03)).min(60.0)
                };
                let g = gpu.map_or(ms, |e| e + 0.35 * (ms - e));
                let f = fps.map_or(raw, |e| e + 0.35 * (raw - e));
                (gpu, fps) = (Some(g), Some(f));
                let wobble = if (now / 1000.0) as u32 % 2 == 1 {
                    1.003
                } else {
                    0.997
                };
                let gpu_ms = timing.then_some(g * wobble);
                let out = tuner.report(now, &at(gpu_ms, f), &view, menu);
                if let Some(scale) = out.canvas {
                    view.scale = scale;
                }
                if out.canvas.is_some() || out.taa.is_some() {
                    last_move = now;
                }
                if now - last_move >= 30_000.0 && f >= 60.0 * 0.95 && tuner.start_proven() {
                    start = (view.scale, tuner.taa_scale().unwrap_or(0.67));
                }
                now += 1000.0;
            }
            starts.push(start);
        }
        starts
    }

    // The 2026-12-07 ratchet: the start went 1.00,0.50 → 0.85,0.50 →
    // 0.75,0.50 over three loads. Now no lower start is remembered, whether
    // the GPU steps up at 6–12 s (inside the grace) or 12.5–18 s (after it:
    // a lowering at 13 s is "proven" by the step-up itself, so an early one
    // is counter-checked), with GPU timing or without (no raise path), a
    // good moment or not. (Without the grace, a step-up at 6 s proves a
    // lowering at 4 s; without the counter-check, one at 12.5–16 s proves a
    // lowering at 13 s: 0.60 → 0.55 → 0.50 → 95% → 90% over five loads.)
    #[test]
    fn the_opening_never_ratchets_the_remembered_start_down() {
        for warm_until in [
            6000.0, 8000.0, 10_000.0, 12_000.0, 12_500.0, 13_000.0, 14_000.0, 15_000.0, 16_000.0,
            17_000.0, 18_000.0,
        ] {
            for menu in [true, false] {
                for timing in [true, false] {
                    let starts = loads(5, warm_until, 3.0, 1.875, menu, timing);
                    assert!(
                        starts
                            .iter()
                            .all(|&(c, t)| c >= 1.0 - 1e-9 && t >= 0.67 - 1e-9),
                        "warm until {warm_until}, menu {menu}, timing {timing}: {starts:?}"
                    );
                }
            }
        }
    }

    // A frame genuinely over budget once warm (20 ms at TAA 67%): one
    // lowering in the first load, remembered; later loads resume it and
    // lower nothing more.
    #[test]
    fn a_needed_lowering_is_remembered_once_and_does_not_ratchet() {
        for timing in [true, false] {
            let starts = loads(4, 12_000.0, 4.0, 6.0, false, timing);
            assert!(
                starts[0].1 < 0.67 - 1e-9 && starts[0].0 >= 1.0 - 1e-9,
                "timing {timing}: {starts:?}"
            );
            assert!(
                starts.iter().all(|s| s == &starts[0]),
                "timing {timing}: {starts:?}"
            );
        }
    }

    // A lowering that gains nothing goes back with the failures remembered
    // before it (the scale it left is not left marked failed).
    #[test]
    fn a_reverted_lowering_restores_the_failed_scales() {
        let mut tuner = TunePolicy::new();
        tuner.ready(-60_000.0);
        let view = retina();
        tuner.report(3000.0, &at(Some(16.97), 55.0), &view, false);
        assert_eq!(
            tuner
                .report(4000.0, &at(Some(16.95), 55.0), &view, false)
                .taa,
            Some(0.5)
        );
        assert!(tuner.failed_taa.is_some() && tuner.taa_fails == 1);
        tuner.report(5000.0, &at(Some(16.97), 55.0), &view, false);
        tuner.report(6000.0, &at(Some(16.95), 55.0), &view, false);
        assert_eq!(
            tuner
                .report(7000.0, &at(Some(16.97), 55.0), &view, false)
                .taa,
            Some(0.67)
        );
        assert_eq!((tuner.failed_taa, tuner.taa_fails), (None, 0));
    }

    // A device that never reaches the rate: the levers at which the last
    // resort fired are a start to remember.
    #[test]
    fn the_floor_where_the_last_resort_fired_is_a_start() {
        let mut tuner = TunePolicy::new();
        tuner.ready(-60_000.0);
        let mut view = TuneView {
            scale: 0.5,
            taa_scale: None,
            ..retina()
        };
        let mut fired = false;
        for second in 3..30 {
            let now = f64::from(second) * 1000.0;
            let out = tuner.report(now, &at(None, 25.0), &view, false);
            fired |= out.struggling.is_some();
            if let Some(scale) = out.canvas {
                view.scale = scale;
            }
        }
        assert!(fired);
        assert_eq!(tuner.floor_start(), Some((0.5, None)));
        tuner.cost_changed(40_000.0);
        assert_eq!(tuner.floor_start(), None);
    }

    // A GPU that cannot hold native: down at once, and never back up (no
    // trial, no raise) while play keeps costing what it does.
    #[test]
    fn a_weak_gpu_steps_down_and_stays_down() {
        let mut view = TuneView {
            native_pixels: 1920.0 * 1080.0,
            tune_ceiling: 1.15,
            ..desktop_1x()
        };
        let mut tuner = TunePolicy::new();
        tuner.ready(0.0);
        let mut model = Model {
            a: 4.0,
            b: 20.0,
            ..Model::title(false, None)
        };
        let moves = simulate(&mut tuner, &mut view, &mut model, 3000.0, 300_000.0, false);
        assert!(tuner.taa_scale().is_some_and(|t| t <= TAA_MIN_SCALE + 1e-9));
        assert!(moves.iter().all(|&s| s < 1.0), "{moves:?}");
        let up = simulate(
            &mut tuner, &mut view, &mut model, 301_000.0, 600_000.0, true,
        );
        assert!(up.is_empty(), "{up:?}");
    }
}
