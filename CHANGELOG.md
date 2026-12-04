# Changelog

## 0.1.8

One Resolution row that goes above native, and the auto-tuner in the kit.
Breaking for an app that used 0.1.6's supersampling API, matches
`SettingsToWorker` exhaustively, or calls `initial_aa` / `default_for`.

- **One Resolution row, above native on a ~1x display.** The Supersampling
  row (0.1.6) is gone: the resolution scale's range is now `min_scale ..=
  ceiling`, enough for `max_effective_dpr` (2) device pixels per CSS pixel:
  200% at a ratio of 1, 160% at 1.25, 100% (unchanged) at 2; within
  `max_texture`; none above native on a touch device or a software GPU.
  The slider's maximum follows the display. The default stays at most
  native; an auto-tuner may go above it within the pixel budget
  (`ResolutionState::tune_ceiling`), a user's choice to the full `ceiling`.
  The label says what is in effect: "Resolution — Auto · 140%"; the row's
  tooltip says what above 100% means. `ResolutionPolicy::max_effective_dpr` (serde default 2;
  replaces `supersample_max` / `_step` / `_default`), `ceiling`,
  `scale_limit`, `floor_to_step`; `clamp` now allows up to `scale_limit`.
  Removed: `ResolutionState::{supersample, set_supersample,
  effective_scale}`, `SettingsStore::{supersample, supersample_amount,
  set_supersample}`, `SettingsPanel::{supersample, effective_scale}`,
  `SettingsUi::show_supersample` (JS: the same, and `showSupersample`).
  A stored `ss` becomes the user's scale once (`migrate_supersample` /
  `migrateSupersample`), and `ss` / `ss_amount` go; `?reset` still clears
  them.
- **The resolution auto-tuner** (Dreidel Derby's, generalized): `TunePolicy`
  in the core (pure; `fixtures/tune.json` for both twins), `js/tune.js`
  (`TunePolicy`, `Tuner`), and `SettingsPanel::auto_tune` /
  `tune` / `tune_ready` / `cost_changed` (`AutoTuneHooks`). At least 60 fps
  with headroom: the budget is `frame_interval` refreshes (the slowest rate
  at or above 60 fps that divides the refresh; a pacer should use the same
  helper), lowered after two reports over 88%, or over 75% with the frame
  rate under 95% of target, to 75%; raised when the predicted cost at the
  raised scale (fixed share learned around a canvas move, else 40%) fits
  75%, and at a good moment 75% of play's cost too, for a gain of ~10%, on a
  settled reading, not in a scene's first 8 s; a raise reading over 82%
  twice is taken back; a failed scale caps raises for 3 minutes. Without a
  GPU figure the frame rate decides, and a rate that lowering does not raise
  is taken as capped (levers back, no last resort). Under TAA: canvas above
  native first, then TAA's render scale, then the canvas below native.
  Reports between an anti-aliasing pick and its `aa-compile-done` are
  ignored. Hooks: `mayRaise`, `onAdvice`, `onStruggling`, a log line.
- **Stats: `summary.gpu_ms` is for governors.** `None` for a window without
  a fresh GPU sample (the panel shows the held figure as "(held)") and while
  the GPU group is open (its per-pass timestamps inflate the cost; the
  smoothed figure starts over when it opens or closes).
- **Auto re-tunes.** The Auto button (`useAuto()` / `use_auto()`, also for
  an app's own offer) forgets the stored choice, goes back to the default
  and has the auto-tuner start from scratch at once (TAA at the mode's own
  scale, an unbounded first move, allowed to raise straight away).
  `Settings` / `SettingsPanel` tell the tuner about resizes, slider moves
  and mode changes themselves; `isOpen()` / `is_open()`, `ceiling()`,
  `tuneView()` / `tune_view()`.
- **`taa-scale`** is a kit message: `SettingsToWorker::TaaScale { scale }`;
  `apply_taa_scale(renderer, scale)` (`renderer` feature) applies it.
  `AaModeInfo::taa_scale` (`taaScale` in `settings-options`) carries each
  mode's own render scale.
- **Resolution range capped at 16 million pixels** (`max_pixels`, serde
  default), the user's choice included; above 100% the slider applies on
  release (`change`), not on every step of a drag.
- **Another display**: a default anti-aliasing mode follows the density
  (and the tuner starts over; a new pixel ratio is also caught by its
  `resolution` media query, not only by the canvas observer); an outgrown user choice shows "Auto ·"; a
  stored `ss` on a display with no room above native is dropped.
- **The AA default by display density.** An upscaling TAA preset as the
  desktop default becomes plain TAA under `UPSCALE_MIN_DPR` (1.5)
  (`AaDefaults::pick_at`, `density_default`; JS `pickDefaultAt`), as Dreidel
  Derby did by hand. `SettingsConfig::default_for(device, dpr)` and
  `initial_aa(device, dpr, stored, url)` take the ratio (JS `initialAa`'s
  fifth argument, default 1.5: no change).

## 0.1.7

Needs awsm-renderer 0.46.9.

- **Per-pass call counts in the stats panel.** A "render passes" group
  (id `passes`, under GPU): per frame, how many times each render / compute
  pass runs, with its draws (and instances) and dispatches (and workgroups),
  busiest first; the headline totals passes, draws and dispatches. Counted
  only while the group is open (`TimingSource::set_pass_counting`; the
  renderer's `profiling::set_pass_counting`), so closed it costs nothing.
  `TimingSource::pass_counts` (default `None`), `PassTotals`, `PASSES`;
  `FrameReport::passes` (absent from an older worker's report: both panels
  skip it).

## 0.1.6

Additive: off by default, nothing differs until the user turns it on.

- **Supersampling.** A Settings row with a checkbox and an amount slider
  (125–200%): the canvas renders above native resolution and the browser
  scales it down, for displays where anti-aliasing at native still reads as
  stepped. The resolution slider is set aside while it is on, and no
  auto-tuner moves either. Stored as `ss` / `ss_amount` (cleared by
  `?reset`). Policy fields `supersample_max`, `supersample_step`,
  `supersample_default` (serde defaults, so an older worker's policy still
  parses). Both twins, against new fixture cases. See README,
  "Supersampling".

## 0.1.5

Needs awsm-renderer 0.46.1.

- **Resolution: Auto, and a choice that stays with its canvas.** The
  Settings row gets an Auto button beside the slider (`.settings-auto`, for
  the app to style): pressed (`aria-pressed`) while the scale is the
  default, and after a slider drag a press forgets the user's choice and
  returns to it. A slider choice is now stored with the canvas's native
  pixels (`res_pixels`) and holds while the canvas has at most 1.25× that
  (`USER_SCALE_GROWTH`). On a much bigger canvas (fullscreen, another
  screen) the default applies, or the choice if that is lower, until the
  canvas is back near its size; an auto-tuner is held under it the same
  way. A scale stored before 0.1.5 has no size and becomes the default:
  this un-sticks a 100% chosen once (in a small frame, on another screen)
  that then followed the user everywhere. `ResolutionState::with_stored_pixels`,
  `native_pixels`, `use_auto` (JS: the constructor's `storedPixels`,
  `nativePixels`, `useAuto`). `?reset` also clears `res_pixels`. The
  fixture gains the cases.
- **`probe_gpu` asks for the GPU the renderer will use**:
  `awsm_renderer::core::adapter::request_adapter` with the renderer's
  default preference (high-performance); `probe_gpu_with_power_preference`
  for an app that builds its renderer with another.

## 0.1.4

Additive only.

- **Fullscreen.** `awsm_renderer_kit_web::fullscreen` (re-exported as
  `awsm_renderer_settings::fullscreen` with `web`) and its twin
  `js/fullscreen.js`: the page's real fullscreen for the app's own button and
  the F key. The whole page goes fullscreen, so the HUD stays; the app keeps
  the button's place and look, the kit keeps `aria-pressed` in step, hides the
  button where fullscreen is unavailable, and reports every change (Escape
  included, which the page never sees as a key) to `on_change` / `onChange`,
  with whether the page's own toggle asked for it.
  See README, "Fullscreen". JS tested natively (`js/test/fullscreen.test.mjs`).

## 0.1.3

- **The renderer's CPU timing tier follows the panel without overriding the
  app.** `begin_renderer_frame` used to force the tier to `Off` whenever the
  renderer group was closed, which switched off an app's own CPU tracing
  (a `?trace=` flag, a debug toggle). It now remembers the app's tier,
  raises it to at least `SubFrame` while the group is open, and restores it
  when the group closes. A tier the app changes mid-session is adopted.
  Unit-tested natively (`tier.rs`).

## 0.1.2

Additive only.

- `StatsCollector::skip_lap(now)`: moves the phase clock without charging a
  phase (a single-threaded app's physics steps inside its frame). `lap` with
  an index outside the phases did the same, undocumented; it still does.
- README: checking a project's synced JS in CI from the tag's tarball;
  "How to adopt" rewritten from what the seven ports actually did.

## 0.1.1

Review fixes, and what the C-family port asked for. No breaking change
(except for exhaustive struct literals of `StatsHooks` / `StatGroup`).

Fixes:
- **Panels in the Rust templates' CSS**: the kit hid its overlays and rows
  with the `hidden` attribute only, which `.settings-overlay { display: flex }`
  and `.settings-row { display: flex }` override: the Settings modal, the
  notice and the compile overlay would all have shown at once. Every kit
  element is now shown and hidden with `hidden` plus an inline
  `display: none` (`dom::set_shown`, `setShown`).
- **TAA fallback**: when `set_anti_aliasing` cannot set TAA up, the renderer
  falls back to MSAA 4× itself and returns the error; `apply_anti_aliasing`
  skipped the commit then, leaving the fallback's material pipelines
  uncompiled. It now commits whenever the structure moved.
- `apply_anti_aliasing` no longer commits for a change that is not
  structural (between TAA presets): no hitch, as `compiles: false` says.
- A quick second pick (between TAA presets, which raise no overlay) could
  move the menu back for a moment when the first pick's `aa-compile-done`
  arrived: `done` now updates the menu only when it answers the latest
  `aa-compile-start` for the current pick.
- JS `Settings.start({ extraRows })` threw without a hint line.
- The stats panels do no DOM work while hidden (the report is kept and drawn
  when the panel shows; `lastReport()` stays current).

Added:
- `StatGroup::budget_label` (`budgetLabel`): a budget lane labelled apart
  from its group (PMC's "app worker (app + Box3D step)").
- `StatsHooks::section_rows` / `installStats({ sectionRows })`: page-side
  rows at the end of an expanded group the worker sent (PMC's game rows and
  "last cue").
- An auto-tuner's canvas lever: `ResolutionState::{set_auto_scale,
  clear_auto_scale, scale_for, is_auto_tuned, dpr, cap}`, and on the panels
  `is_user_scale` / `isUserScale`, `dpr`, `set_auto_scale` /
  `setAutoScale`, `clear_auto_scale` / `clearAutoScale` (Dreidel Derby's
  `tune()` state, without its policy). Fixture-tested in both twins.
- `KIT_VERSION` in `js/kit-web.js`; `Settings` warns when the worker's kit
  version differs; `scripts/check.sh` keeps it equal to Cargo.toml's.

## 0.1.0

First release, for awsm-renderer 0.46.0. Replaces the settings and stats code
that seven awsm-renderer apps carried as copies.

- `awsm-renderer-settings`: seven anti-aliasing modes (Off, SMAA, MSAA 4×,
  TAA native, TAA Quality 0.67, Balanced 0.58, Performance 0.5) with ids,
  labels and descriptions; defaults per device class (desktop TAA, touch Off,
  software GPU Off); the shared resolution policy (0.5–1.0 in 0.05 steps,
  2.8 MP budget, effective DPR floor 1, touch start 0.6, software start 0.5,
  8192 max texture), tested against the policy the templates shipped;
  `SettingsStore` (localStorage, `?reset` of the kit's own keys only, `?aa=`),
  the Rust v1 legacy-key migration; `apply_anti_aliasing` and `probe_gpu` for
  the worker; `scene_anti_aliasing`; the settings protocol; a web-sys
  `SettingsPanel`.
- `awsm-renderer-stats`: `StatsCollector` (presented-frame windows, 60-frame
  warm-up, 200–3000 ms trust rule, EMA 0.35, refresh-rate estimate from the
  page's frame gaps, missed frames with pacing, frame budget, renderer CPU
  scopes at `SubFrame` and GPU passes while their groups are open);
  `FrameReport` with app sections; the stats protocol; a web-sys
  `StatsPanel`.
- `js/`: `settings.js`, `stats.js`, `kit-web.js`, the twins for a JS page;
  `scripts/sync-js.sh` copies them into a project and checks copies.
- Pilot: `templates/simple-multithreaded-c`.
