# Changelog

## 0.1.25

Built for awsm-renderer 0.57.0. No changes to the kit itself. New in the
renderer: the forward path smooths small and distant highlights and draws detail
maps, as the visibility path does. An app that draws forward, or has Advanced
graphics, will see slightly softer highlights there, and a smaller difference
between the two ways of drawing.

## 0.1.24

Built for awsm-renderer 0.56.0. Advanced graphics, from using it in a dozen
projects:

- **New: `graphics.lost()`** (`GraphicsPanel::lost`). Call it when the GPU is
  gone for good. A switch that was too much was sent again on every visit, and
  was too much again, until `?reset`.
- **`Drawing::settings` keeps the app's own anti-aliasing defaults and menu** on
  the forward path, and replaces only TAA. Before, a default of MSAA for touch
  devices became Off. An app that set its defaults again after the call can set
  them before it now.
- **A steadier report.** The total was timed once, at the start, while the GPU
  was still changing its speed. It is now the median of every time the picture
  was measured as set, with the range beside it, and the other ways of drawing
  it are measured in turns with it. Measuring takes a few seconds longer.
- `GraphicsReport`'s `base` is a `Base`, and its `probes` are `Probe`s.

## 0.1.23

Built for awsm-renderer 0.56.0. New: **Advanced graphics**, a panel beside the
picture that says how the renderer draws (forward or by the visibility buffer),
has a switch per effect, and measures what each costs on the GPU at hand. It
began in two games. Nothing changes for an app that does
not add it. See "Advanced graphics" in the README.

- Worker (`renderer`): `Drawing`, `SceneGraphics`, `Measuring`,
  `GraphicsToWorker` / `GraphicsToPage`.
- Page: `GraphicsPanel` (`ui`) and `js/graphics.js`.
- `?reset` also clears the panel's keys: `graphics`, `forward`, `prepass`.
- `js/settings.js`: `settings.modes()`.

## 0.1.22

Built for awsm-renderer 0.56.0. No changes to the kit itself. New in the
renderer: the forward path is faster with many draws and needs less memory for
shadows, the colour grade takes a LUT and a shader of your own, and blended
surfaces can be combined without sorting (`Transparency::WeightedBlended`, off
by default). An app that names every field of `RendererFeatures` has to add
`forward_depth_prepass`.

## 0.1.21

Built for awsm-renderer 0.55.0. No changes to the kit itself. New in the
renderer: a colour grade for the finished picture, `post_process.grade`, off by
default. An app that names every field of `PostProcessing` has to add `grade`.

## 0.1.20

Built for awsm-renderer 0.54.0. No changes to the kit itself. What an app will
notice comes from the renderer: built-in PBR materials reflect the environment
as much as they should, so polished metal, varnish, glazed tiles and clearcoat
look shinier. Look at your scenes after updating.

## 0.1.19

Built for awsm-renderer 0.53.0. No changes to the kit itself. New in the
renderer: a custom material can take part in screen-space reflections, with
`material_reflect`.

## 0.1.18

Built for awsm-renderer 0.52.0. No changes to the kit itself. What an app will
notice comes from the renderer: custom materials that blend can be lit and
shadowed like opaque ones, and removing the last light of a scene no longer
leaves custom materials and fog lit by it.

## 0.1.17

Built for awsm-renderer 0.51.0. No changes to the kit itself. What an app will
notice comes from the renderer: less GPU memory for geometry and, on the default
path, for the prep pass. An app that adds meshes over many frames replaces its
geometry buffers more often; `Preallocation` avoids that.

## 0.1.16

Built for awsm-renderer 0.50.2. No changes to the kit itself. Custom materials
that use `sample_ibl` now load on the forward path, so an app with such a
material can use `SettingsConfig::forward()`.

## 0.1.15

`SettingsConfig::forward()`, for apps built with awsm-renderer's forward path:
Off, SMAA and MSAA 4×. That path has no TAA and refuses to start with it, and
the `Default` settings pick TAA on a desktop.

Built for awsm-renderer 0.50.1, which compiles fewer pipelines on a first
visit, and TAA's together with the rest.

## 0.1.14

Built for awsm-renderer 0.50.0. No changes to the kit itself. What an app will
notice comes from the renderer: less GPU memory after start-up, transparent
meshes blended in the right order again, and a new field,
`RendererFeatures::opaque_path`, for code that lists every field.

## 0.1.13

Built for awsm-renderer 0.49.3. No changes to the kit itself.

## 0.1.12

Built for awsm-renderer 0.49.1. No changes to the kit itself.

## 0.1.11

Built for awsm-renderer 0.49.0. No changes to the kit itself.

## 0.1.10

Built for awsm-renderer 0.48.0. No changes to the kit itself.

## 0.1.9

The auto-tuner is no longer fooled by the GPU's power states, chooses the
scale for play, bounds its own resizes, and speaks for an app that wires
nothing. Additive for the Rust API. Behaviour changes: GPU time alone no
longer lowers TAA's render scale or the canvas below native (missed frames
do); `Tuner.report` without `mayRaise` means "idle" in JS; an app without
struggling / advice hooks gets a banner.

**Why** (README, "GPU power states"): on an M1 Max the same frozen frame
reads ~8 ms of GPU time in one page load and ~11 in another, because macOS
runs the GPU in a slower power state when frames finish early (a Metal
trace: every pass ~1.35–1.4× slower). 0.1.8 read GPU time as headroom and
settled the same scene at 110% in one load and 140% in another.

Both twins (`TunePolicy` in the crate, `js/tune.js`), fixture-tested and
fuzzed against each other:

- **Missed frames are the trouble signal.** Frames missed (under 95% of
  target) with the GPU over 75%, two reports: any lever, down to where the
  cost model puts the GPU at 75% (the same fixed-share model as raising: it
  lands at the aim instead of parking at 80–88%). Without a GPU figure the
  line is now 95% of target too (was 85%: a weak GPU parked at 53 fps).
- **The GPU time alone** (over 88%, the frame rate held) moves only a
  canvas above native, toward native, and as a probe: if the reading does
  not fall by half of what the pixels predict, the canvas goes back and the
  GPU time alone lowers nothing more until the next calibration. **Changed:**
  0.1.8 lowered TAA's render scale and the canvas below native on GPU time
  alone (two reports over 88%); now that needs missed frames.
- **Trials.** No raise fits by the figures, the frame rate holds, the GPU
  reads and is heading under the trial line (75% in play; 80% in a menu,
  70% while play's cost is unknown): one step up at a good moment if its
  predicted cost stays under 88% where it is watched (others under their
  aim). Judged on where the smoothed GPU time is heading (the report before
  plus the change over the stats' EMA 0.35), once two reports agree within
  3%; kept within the line, else back at once (missed frames, or no verdict
  in 20 s, also send it back), the scale failed, no trial for a minute. Two
  trials at most per calibration, the second only after a kept one or with
  a slow power state seen.
- **A slow power state is seen** when a reading is 1.25–1.6× the fastest
  settled one of the same frame (pixels, TAA scale, context, 5 minutes);
  the GPU time's lowering above native then waits five reports.
- **Contexts: the scale is for play.** `TuneContext::{Menu, Play}`. Play's
  cost is its peak settled reading over 5 minutes at the current size (a
  heavy round keeps counting), a menu's its latest, each taught only after
  the context has run 5 s. Every raise (canvas and TAA's render scale) holds
  play to 75%, a menu to 82% once play's cost is known and the frame rate
  holds (75% otherwise). Replaces 0.1.8's busy/quiet ratio
  (`MOMENT_MAX_RATIO` unused; the JS export stays). Play's cost relative to
  a menu's is learned (`play_ratio`), kept by the adapters across sessions
  and seeded (`seed_play_ratio`). A raise that play's reading allows waits
  up to a minute for the next good moment and is made at its first report,
  with the frame rate held. While the frame rate does not hold, nothing is
  raised past 75% and no trial is made.
- **Bounded moves.** Canvas moves that answer no missed frame (raises,
  trials, take-backs, the GPU time's lowerings) are at most 4 in any 10
  minutes (Auto clears the count; a resize or mode change does not). A
  failed scale is remembered 3 minutes, then twice as long each time the
  same lever fails again (up to 24). A raise that reads over its line twice
  goes back to exactly where it came from (0.1.8 lowered by a formula).
- **Advice "slow" needs missed frames** at the user's scale (or the GPU over
  the whole budget): a slow power state's 92% at 60 fps no longer says "too
  heavy for 60 fps".
- Comments: `RAISE_FIXED_SHARE` (0.4) is not resolution-independent work
  (that is ~1 ms of ~8); it stands for GPU time growing slower than the
  pixel count (play 8.4 → 11.9 ms for 2.1× the pixels, the title 8.05 →
  13.8). `RAISE_WARMUP_MS`: the first seconds read light because the GPU is
  still in the fast state, not because of a fixed cost.

Browser validation follow-ups (Dreidel Derby on the M1 Max, 2026-12-05):

- **Raises go by where the reading is heading.** A raise from the reading
  waits `RAISE_SETTLE_MS` (7 s) after a lever move or a context change and
  goes by the settled reading or its heading (the report before plus the
  change over the stats' EMA), whichever is higher. Three of six loads had
  raised 130% → 145% 4 s after a move on a reading still a few percent
  short (title 84–85% against its 82% aim, play peaks 75–78%). Simulated
  with ±0.6% reading noise: raises kept over 84.5% 6 → 0 of 200 loads.
- **A failed trial goes back at the next good moment** when the frame rate
  holds (at once on missed frames), so a verdict that lands after play has
  started makes no resize over the action (observed: 150% → 140% at the
  countdown/play boundary at 60 fps). Chosen over requiring a longer menu
  before a trial: it is the one that rules out a mid-play resize.
- **The settings-open context.** With the app's `mayRaise` named, the
  Settings open make a good moment but no longer turn the context into a
  menu (the frames behind are the app's).
- **The banner takes its keys.** Escape while it shows is caught in the
  capture phase on the window: it dismisses the banner and neither the
  Escape nor its keyup reaches the page's handlers (a game would pause).
  Keys pressed on its buttons stay in it, keyup too (Enter/Space keyups
  leaked). Hidden, it takes nothing.
- **A remembered start.** The adapters keep the levers the tuner settled
  at (no move for 30 s, `START_SAVE_MS`; the frame rate held; the scale the
  tuner's) per display: `<prefix>tune_start2[:<scene>]:<css w>x<css
  h>@<dpr>` = `"<canvas>,<taa or empty>,<budget ms>,<epoch ms>"`, 30 days.
  The next session, at its first report on the same display and refresh
  budget, resumes each lever that is lower than the default
  (`TunePolicy::resume_taa` / `resumeTaa`, `set_auto_scale`), never a
  higher one; the normal raise path takes them back up. Auto forgets them,
  `?reset` clears them. Observed: every load at 1512x982 dpr 2 spent ~5 s
  at 53–56 fps at TAA 67% before dropping to 50% (that opening turned out
  to be warm-up, and the start ratcheted: see the 2026-12-07 follow-ups
  below).
- **The first raise waits 14 s** (`RAISE_WARMUP_MS`, was 8 s). Measured: a
  slow-state load stepped up on its own at ~11 s (an unchanged frame at
  ~66% busy, 10.9–11.2 → 8.3 ms by 15 s), before any trial. Simulated with
  that behaviour: 3 moves and 140 s to reach 135% → 1–2 moves and 17–52 s;
  a fast-state load's first raise comes 6 s later.

Browser validation follow-ups (Dreidel Derby on the M1 Max, 1512x982 dpr 2,
2026-12-07): **the remembered start ratcheted down a step a load.** Load 1
opened at 53–56 fps, lowered TAA's render scale to 50% at ~5.5 s and
remembered `1.00,0.50`; load 2 resumed that, opened just as slow (55.1 /
54.7 fps, a first GPU reading of 16.97 ms), lowered the canvas to 85% and
remembered `0.85,0.50`; load 3 resumed that, opened at 53 fps (16.95 ms) and
went to 75%. The first reading is ~16.9 ms whatever the scale: the opening
is warm-up (pipeline compiles, texture uploads, and macOS taking ~10 s to
step the GPU up; the same frame ~11 ms vs ~8), not pixel cost.

- **The opening grace.** For `OPENING_GRACE_MS` (12 s) after `ready` and
  after `restart` (the page visible again, a mode's pipelines compiled;
  not a resize, a slider move, a mode pick, Auto or a cost change) missed
  frames lower nothing, the GPU time alone lowers nothing, nothing counts
  toward the last resort or "slow" advice, and no reading counts as settled
  (none teaches a context's cost, raises or judges a move: a play peak of
  16.97 ms learned in the opening held a resumed start down for five
  minutes in the model). Twelve seconds: the M1 Max stepped up on its own
  ~10–11 s after the scene was on screen and the smoothed frame rate shows
  it two windows later. The escape hatch: the frame rate under
  `OPENING_CRISIS_FPS_SHARE` (0.6: 36 fps) for `OPENING_CRISIS_REPORTS`
  (3) reports in a row lowers as missed frames do (a slow power state is at
  most ~1.6× dearer, so a frame over 27.8 ms misses the budget in the fast
  state too), and is not counter-checked.
- **The frame rate's heading.** Read as the GPU time's is (the report
  before plus the change over the stats' EMA 0.35). A rate rising and
  heading for the line is recovering, not a missed frame: no second
  lowering three reports after one that fixed the frame outright (40 fps →
  60, still reading 56.4; it took the canvas below native).
- **A lowering must show it helps.** Every lowering on missed frames (busy
  GPU or not; before, only one with the GPU under 88%) is judged at the next
  report in its own context (in another, no verdict, and it stays
  unproven): where the rate is heading must be 3% over the lower of the
  reading and its heading when it was made (play 60 → 50 fps, a lowering
  truly worth +8% read 54.1 against a still-falling 54.2, was undone and
  frozen for the session). Up and holding: proven. Up, still short: the
  next lever may follow. Not up: it was not the pixels; the levers **and
  the failed scales and counts** go back to where they were before it and
  no other lever is tried (**changed**: it took two lowerings that gained
  nothing, the second another lever, load 2's canvas 85%). The take-back of
  a canvas counts toward the move budget. Missed frames then move nothing
  until the rate holds `CAP_CLEAR_REPORTS` (3) reports, or for 3 minutes
  (doubling each time this session, up to 24), or a resize, a mode or a
  cost change (**changed**: until those only; a 30 fps low-power cap no
  longer turns tuning off for good).
- **An early lowering is counter-checked.** A GPU stepping up 12.5–18 s in
  lands just after a lowering at 13 s and its step-up "proves" it:
  simulated, five loads went 0.60 → 0.55 → 0.50 → 95% → 90% (one way
  without GPU timing: no raise path). A lowering within `EARLY_LOWERING_MS`
  (30 s) of the opening's start, outside the escape hatch, once proven goes
  back once a grace at a quiet moment `RAISE_WARMUP_MS` or more after the
  opening's start (TAA's lever at any moment; the canvas at a good moment);
  only missed frames lower it again, and `RECHECK_HOLD_MS` (5 s) held in
  the lowering's context proves the levers put back.
- **Only a proven start is remembered.** `TunePolicy::start_proven()` /
  `startProven()`: false while a lowering awaits its proof or its
  counter-check. The adapters remember a start only then (and, as before,
  after 30 s without a move with the frame rate held), or at the levers
  where the last resort fired (`TunePolicy::floor_start()` /
  `floorStart()`): a device that never reaches 57 fps no longer replays its
  descent every load.
- **The last resort when the levers do not help.** A lowering that gained
  nothing goes back (above), so a device whose frame rate does not respond
  never reached the floor and never fired `on_struggling` / `onStruggling`
  (Dreidel Derby's own test: no Lite switch after 120 s). Now, after such a
  take-back, the frame rate under `STRUGGLE_FPS_SHARE` (48 fps) for
  `STRUGGLE_REPORTS` (8) reports in a row fires it, once, with the levers
  left where they are (the game's model: 13 s after the grace; the old
  descent took about as long). A fixed 30 fps cap fires it too (accepted:
  lighter graphics answer it); 50 fps at 50 Hz and a 5-report dip do not.
  `floor_start` is set only by a firing at the floor. Cleared by a proven
  lowering, a resize, a mode or a cost change.
- **A resumed start does not ratchet, and expires.** Its opening is the
  grace's like any other; it is not a failed scale, so the figures (TAA's
  lever first, then the canvas) and trials take it back up. Resumed and
  unchanged, it is no longer stored again each session (which kept its 30
  days running forever): the 30 days run from the session that proved it.
- **A new key.** The start is kept under `tune_start2[:<scene>]:<display>`
  (`START_KEY`): the first 0.1.9 builds' `tune_start:…` values were written
  by the ratcheting policy, so the adapters drop them at start and never
  resume them (Auto and `?reset` clear both). After a window resize or a
  display change the start is written under the new key.
- **Adapters alike.** The crate's panel no longer resumes the start while
  a mode compiles (as `tune.js`). `START_SAVE_MS` and `START_KEY` are
  exported from the crate (the former was listed but not re-exported).
- Tests: simulated loads with the GPU stepping up at 6–18 s, with and
  without GPU timing, with and without good moments: no lower start
  remembered (without the counter-check, a step-up at 14 s ratchets).
  Fixtures (both twins): the three loads above, a late step-up (with and
  without GPU timing), a frame still over budget once warm (lowered,
  counter-checked, lowered again, proven), a lowering that helps on a
  falling baseline (with and without GPU timing), one that does not (back,
  frozen until the rate holds, lowered for again later), a 30 fps cap
  (tried again after 3 minutes; the last resort fires once), the levers
  not helping at the floor (the game's case: fires, TAA left at 100%), a
  brief dip after a take-back (no last resort), one lowering that fixes the frame outright
  (no second), no verdict in another context, the escape hatch (25 fps:
  lowered at the third report) and 40 fps (waits for the grace), a
  restart's grace and a resize's none. New fixture steps `restart` and
  `startProven`. Hand cases changed with the rules: "TAA Quality on a dense
  display" gains frame rate at each lowering (50 → 54 → 56 fps) and reports
  every second; "no GPU timing, a capped frame rate" goes back after one
  lowering and then fires the last resort; it and "a GPU figure missing" are set mid-session (`ready` 30 s
  before). JS adapter tests run through the opening and the counter-check.

Needs awsm-renderer 0.47.0 (was 0.46.9). `scene_anti_aliasing` is now the
scene loader's `anti_aliasing_to_scene`: 0.47 makes `TaaBloomSource`,
`TaaDisocclusion` and `TaaDofOrder` `#[non_exhaustive]` and adds
`TaaBloomSource::Stabilized` (the default), which the kit's own exhaustive
match could not compile against; the loader is the one place that names the
variants. It also carries TAA's tuning across (the kit's modes keep the
default, so nothing changes for them). The `scene` feature now depends on
`awsm-renderer-scene-loader` (no default features). The stats crate ranks
the renderer's `TimingTier` by comparison rather than naming its variants,
so a tier a later renderer adds cannot break it.

API, all additive unless marked:

- `awsm-renderer-settings` core: `TuneContext` (`from_may_raise`),
  `TunePolicy::report_in(now, &summary, &view, may_raise, context)`
  (`report` = `report_in` with `TuneContext::from_may_raise(may_raise)`),
  `TunePolicy::play_ratio()`, `TunePolicy::seed_play_ratio(Option<f64>)`,
  `TunePolicy::resume_taa(Option<f64>)`, `TunePolicy::start_proven()`,
  `TunePolicy::floor_start()`,
  `ResolutionState::native_size()`,
  `TuneBannerUi` (`text`), `TUNE_BANNER_CSS`. `SettingsStore::reset_keys`
  also clears `tune_play` / `tune_play:*`.
- `ui`: `SettingsPanel::tune_in(summary, may_raise: Option<bool>, context:
  Option<TuneContext>)`, `set_tune_banner(Option<TuneBannerUi>)`,
  `show_tune_banner(Option<Advice>)`, `set_tune_scene(&str)`,
  `INPUT_IDLE_MS`, `PLAY_RATIO_TTL_MS`, `START_SAVE_MS`, `START_KEY`. The
  panel keeps the display's start under `<prefix>tune_start2…`. The panel keeps play's ratio under
  `<prefix>tune_play[:<scene>]`. **Changed:** `AutoTuneHooks {
  on_struggling: None }` / `{ on_advice: None }` now shows the banner (was
  nothing). web-sys features added: `CssStyleSheet`, `Gamepad`,
  `GamepadButton`, `HtmlHeadElement`, `KeyboardEvent`, `Location`, `Node`,
  `PointerEvent`, `Storage`, `StyleSheet`, `Touch`, `TouchEvent`,
  `TouchList`.
- JS `tune.js`: `TunePolicy.report(now, summary, view, mayRaise, context)`
  (fifth argument optional), `playRatio()`, `seedPlayRatio(r)`,
  `resumeTaa(scale)`, `startProven()`, `floorStart()`;
  `Tuner.report(report, mayRaise, context)`; `new Tuner({ banner, scene })`,
  `tuner.showBanner(kind, detail)`, `tuner.setScene(key)`; exports
  `contextOf`, `parsePlayRatio`, `parseStart`, `INPUT_IDLE_MS`,
  `PLAY_RATIO_TTL_MS`, `START_SAVE_MS`, `RAISE_SETTLE_MS`,
  `GPU_MENU_AIM`, `TRIAL_KEEP`, `TRIAL_FIRST_KEEP`, `HEAVY_HOLD_REPORTS`,
  `PROBE_FALL_SHARE`, `FLIP_MIN`, `FLIP_MAX`, `STATS_EMA`, `TRIAL_AGREE`,
  `TRIAL_WATCH_MS`, `TRIAL_BACKOFF_MS`, `TRIAL_MAX`, `CONTEXT_SETTLE_MS`,
  `PENDING_TTL_MS`, `MENU_ALONE_MS`, `MOVE_BUDGET`, `MOVE_WINDOW_MS`,
  `PLAY_RATIO_MIN`, `PLAY_RATIO_MAX`, `FAILED_TTL_MAX_MS`,
  `OPENING_GRACE_MS`, `OPENING_CRISIS_FPS_SHARE`, `OPENING_CRISIS_REPORTS`,
  `EARLY_LOWERING_MS`, `RECHECK_HOLD_MS`, `CAP_CLEAR_REPORTS`, `START_KEY`.
  **Changed:**
  `NO_TIMING_FPS_SHARE` 0.85 → 0.95. **Changed:** `Tuner.report(msg)` with
  no `mayRaise` was "always a good moment" (and every reading a menu's); it
  is now "no input (keys, pointer, wheel, touch, a gamepad) for 3 s and
  nothing held down", every reading play's. **Changed:** `onAdvice` /
  `onStruggling` left out show the banner.
- JS `settings.js`: `settings.prefix()`, `settings.displayKey()`,
  `ResolutionState.nativeSize()`; `resetKeys` also clears `tune_play` /
  `tune_play:*` / `tune_start*`. `SettingsStore::reset_keys` likewise.
  **Changed:** `RAISE_WARMUP_MS` 8 s → 14 s (both twins).
- New file `js/tune-banner.js` (`TuneBanner`, `TUNE_BANNER_UI`,
  `TUNE_BANNER_CSS`, `bannerText`). `tune.js` loads it with a dynamic
  `import()` when it first shows the banner, so a page whose copy lacks it
  still tunes; a project's kit-check flags the missing file until synced.
- The default banner: out of levers and still under 60 fps (no
  `onStruggling`), or frames missed at a user's resolution (no `onAdvice`):
  a `.tune-banner` (`.tune-banner-text` is the polite live region, text set
  just after it shows; `.tune-banner-actions` with `.tune-banner-action`,
  `.tune-banner-dismiss` outside it) with Settings / Use Auto and Dismiss;
  Escape dismisses. Only at a good moment with no input for 3 s and nothing
  held (an app passing `true` for every report gets none over the action);
  once a session per kind and page; a queued one is dropped on Auto, a
  slider move or a mode pick. Styled by the app's CSS like the Settings
  panel; a zero-specificity default look as a constructed stylesheet
  (`adoptedStyleSheets`, CSP-safe), a `<style>` where unsupported.
- `examples/ui-harness`: the Rust panel's auto-tuner without hooks;
  `harness.banner(kind)`, `harness.tune(gpuMs, fps, mayRaise)`.
- `fixtures/tune.json`: report steps may carry `context`; new steps
  `seedPlayRatio`, `playRatio` and `resumeTaa`; generated cases (`"source":
  "gen-tune.mjs"`, from `fixtures/gen-tune.mjs`, a model GPU with two power
  states; `scripts/check.sh` checks they are current). 0.1.8 cases changed
  where 0.1.9 behaves otherwise, each renamed to say so: the 1536x864 case
  (no trial at 74% while play is unknown; play's 96% at 60 fps brings the
  canvas toward native by the GPU time alone, a confirmed probe; play's
  peak holds the menu); the 120 Hz and missing-GPU-figure cases (opening
  reports mid-play); the dense-display TAA, Auto, mode-change and
  cost-change cases (their over-budget readings now report 56 fps: 0.1.9
  lowers TAA only on missed frames; the dense case also has play read light
  for 7 s before the raises in reverse); the no-GPU case (95% line, holds at
  58 fps); the play-dearer case (play runs 6 s, long enough to teach); the
  take-back case (back to 100%, where the raise came from); lowerings land
  where the cost model says (TAA 0.9 instead of 0.95, and so on). For the
  14 s warm-up and the 7 s settle, the hand-made cases start `ready` at
  −12 s instead of −6 s and gained the later reports at which their raise
  now happens; two cases in the browser follow-ups' terms (a failed trial
  waiting for a good moment, at once on missed frames) and a resumed TAA
  scale raised back by the figures.

Migrating (bump the crates' tag to `v0.1.9`, then re-sync `js/`):

- **Dreidel Derby**: nothing to change. Its `tuner.report(msg,
  canRetune())` keeps the title and results as the menu and the rest as
  play, so it gains the contexts (its title's depth of field no longer holds
  play's scale down) and the trials. It passes `onAdvice` and
  `onStruggling`, so the kit's banner never shows: one message, its own.
  Optional: `tuner.report(msg, canSwapGraphics(), canRetune() ? 'menu' :
  'play')` lets a raise worked out in play land at a night's interlude or a
  pause, if those frames cost what play does. Its first visit learns play's
  cost relative to the title and keeps it (`tune_play` under its storage
  prefix); later visits tune the title for play from the start.
- **simple-multithreaded-c, physics-multithreaded-c** (`tuner.report(msg)`,
  no hooks): raises now wait for 3 s without input and nothing held; pass
  `true` for 0.1.8's "any moment". The banner appears (when idle) if the GPU
  runs out of levers: style `.tune-banner` in the page CSS, or `new Tuner({
  banner: false })`. Their pages keep play's cost under `<prefix>tune_play`.
- **The Rust templates** (`settings.tune(summary, true)`, hooks `None`):
  unchanged raising (`true` stays "any moment"; every report is then a
  menu's, so after 2 minutes with no play the menu counts as the app);
  `settings.tune_in(summary, None, None)` for the input-idle default, every
  report play's. The banner now appears (only with no input for 3 s) when
  out of levers or frames are missed at a user's resolution:
  `settings.set_tune_banner(None)` after `auto_tune` to keep them silent, or
  style `.tune-banner`.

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
