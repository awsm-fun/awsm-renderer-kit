# awsm-renderer-kit

The settings and stats code every [awsm-renderer](https://github.com/awsm-fun/awsm-renderer)
app used to copy by hand, in one place:

| Piece | What it is |
|---|---|
| `awsm-renderer-settings` (crate) | Anti-aliasing modes (Off, SMAA, MSAA 4×, TAA, TAA Quality / Balanced / Performance), defaults per device class and display density, the resolution policy (above native on a ~1x display), the resolution auto-tuner, storage and URL flags, applying a mode to the renderer behind a "compiling pipelines" overlay, the GPU probe, the settings messages, a web-sys Settings panel, and Advanced graphics: forward rendering, a switch per effect, and what each costs |
| `awsm-renderer-stats` (crate) | The stats panel's numbers: a worker-side collector (frame windows, warm-up, EMA, refresh rate, missed frames, frame budget, renderer CPU scopes and GPU passes), a serde `FrameReport` with app sections, and a web-sys panel that shows it |
| `awsm-renderer-kit-web` (crate, internal) | localStorage, URL flags, `postMessage` and DOM helpers both crates share |
| `js/` | The page-side twins for apps whose page is plain JS (the C family): `settings.js`, `tune.js`, `tune-banner.js`, `graphics.js`, `stats.js`, `fullscreen.js`, `kit-web.js`. Synced into a project by `scripts/sync-js.sh` |

Built for awsm-renderer **0.56.0**. MIT OR Apache-2.0.

Contents: [The shape](#the-shape) · [API](#api) · [Protocol](#protocol) ·
[Depending on it](#depending-on-it) · [How to adopt](#how-to-adopt) ·
[An auto-tuner](#an-auto-tuner) · [Advanced graphics](#advanced-graphics) · [GPU power states](#gpu-power-states) · [Above native](#above-native) ·
[TAA and the resolution setting](#taa-and-the-resolution-setting) ·
[Decisions](#decisions) · [Working on the kit](#working-on-the-kit)

## The shape

Three levels:

- **The core** (no features, unit-tested natively) holds the policy and the
  tables: the modes and their words, the defaults, the resolution numbers, the
  stats windows, smoothing and formatting, the wire types.
- **Thin adapters** on each side: a worker adapter that drives `AwsmRenderer`
  (`renderer` feature), a page adapter and panels in Rust (`web`, `ui`), and
  the JS twins for a JS page.
- **Hooks** where the app plugs in: where the panels mount and the buttons
  that open them, the app's own Settings rows, the app's stats sections, and
  how messages travel (the app posts them; the kit only serializes).

Who computes what:

```
render worker (Rust, awsm-renderer)                page (Rust or JS)
──────────────────────────────────                 ─────────────────
probe_gpu  ─┐
            └─ settings-options ─────────────────▶  Settings: stored choice / ?aa= / device default,
               (menu, defaults, policy, GPU)        canvas size from the policy (ResizeObserver)
                                    ◀───────────── init {width, height, aa}   (the app's message)
apply_anti_aliasing                 ◀───────────── anti-alias {mode}
  aa-compile-start/-progress/-done ──────────────▶  compile overlay
canvas resize                       ◀───────────── resize {width, height}
apply_taa_scale                     ◀───────────── taa-scale {scale}   (the auto-tuner, under TAA)
StatsCollector (every frame)        ◀───────────── stats-view {shown, open}   (on change)
                                    ◀───────────── stats-page {gaps, page, frames}   (1 Hz)
  stats {FrameReport} (≈1 Hz) ───────────────────▶  StatsPanel / stats.js: shows it;
                                                    the auto-tuner reads its summary
```

The worker owns the words and numbers; the JS page is a view. The policy the
page runs itself is the resolution formula (the canvas size is a page fact)
and the auto-tuner (it moves that size), and their JS twins are tested
against the same fixtures as the Rust (`fixtures/resolution.json`, generated
from the policy the templates shipped; `fixtures/tune.json`).

## API

### `awsm-renderer-settings`

Core:

| Item | |
|---|---|
| `AaMode` | `Off`, `Smaa`, `Msaa`, `Taa`, `TaaQuality` (0.67), `TaaBalanced` (0.58), `TaaPerformance` (0.5). `ALL`, `id()` / `from_id()` (`off`, `smaa`, `msaa`, `taa`, `taa-quality`, `taa-balanced`, `taa-performance`; serde uses the id), `label()`, `description()`, `is_taa()`, `taa_render_scale()`, `info()` |
| `AaDefaults { desktop, coarse, software }` | default `Taa` / `Off` / `Off`; `pick(DeviceClass)` (software, then coarse, then desktop), `pick_at(DeviceClass, dpr)` (an upscaling preset as the desktop default is plain `Taa` under `UPSCALE_MIN_DPR`, 1.5: `density_default(mode, dpr)`) |
| `DeviceClass { coarse, software }` | |
| `SettingsConfig { modes, defaults, resolution }` | `Default` = all seven modes, the defaults above, the shared policy; `offers`, `parse`, `default_for(device, dpr)`, `initial_aa(device, dpr, stored, url) -> (AaMode, AaSource)` |
| `SettingsConfig::forward()` | For an app built with awsm-renderer's `OpaquePath::Forward`: Off, SMAA and MSAA 4×, MSAA on a desktop. The forward path has no TAA, and an app that asks for it (as `Default` does on a desktop) doesn't start |
| `ResolutionPolicy` | `min_scale` 0.5, `max_scale` 1.0 (the default's ceiling), `step` 0.05, `pixel_budget` 2.8 MP, `min_effective_dpr` 1, `coarse_start` 0.6, `software_start` `Some(0.5)`, `max_texture` 8192, `max_effective_dpr` 2.0, `max_pixels` 16 MP ([above native](#above-native)); `cap`, `ceiling(native_w, native_h, dpr, max_texture, device)`, `scale_limit`, `floor_to_step`, `auto_scale`, `default_scale(css_w, css_h, dpr, device)`, `backing_size(native_w, native_h, scale, max_texture)`, `parse_stored` / `format_stored` (`"0.80"`), `percent`, `from_percent` |
| `ResolutionState` | the page's state: `new`, `resized`, `gpu_info`, `set_percent`, `use_auto`, `backing`, `native_size` (0.1.9), `scale`, `percent`, `is_user`, `auto_scale`, `dpr`, `cap`, `ceiling` (the slider's top), `tune_ceiling` (an auto-tuner's); for an auto-tuner `set_auto_scale`, `clear_auto_scale`, `scale_for`, `is_auto_tuned` ([below](#an-auto-tuner)) |
| `migrate_legacy_aa(msaa, smaa)` | the Rust v1 projects' pre-0.42 `awsm_msaa` / `awsm_smaa` keys, as they migrated them |
| `show_quality_notice(device, stored_scale, stored_aa)` | |
| `retune_target(mode) -> RetuneLever { CanvasScale, TaaRenderScale }` | which lever an auto-tuner moves |
| `TunePolicy` | the auto-tuner's policy, pure and clock-free: `ready`, `report(now, &TuneSummary, &TuneView, may_raise) -> TuneOutcome { canvas, taa, advice, struggling }`, `report_in(now, &TuneSummary, &TuneView, may_raise, TuneContext)`, `play_ratio`, `seed_play_ratio`, `resume_taa` (0.1.9), `resized`, `user_chose`, `mode_changed`, `cost_changed`, `recalibrate`, `restart`; `frame_interval` (refreshes per frame for a pacer), `frame_budget` ([below](#an-auto-tuner)) |
| `TuneContext` | `Menu`, `Play` (default): what a report's frames show (0.1.9); `from_may_raise(bool)` (a good moment is a menu, the rest play: 0.1.8's meaning) |
| `TuneBannerUi` | the auto-tuner's default banner's words (`struggling_text`, `slow_text` with `{scale}` / `{suggested}`, `settings_label`, `auto_label`, `dismiss_label`), `text(Option<&Advice>)`; `TUNE_BANNER_CSS`, its default look (0.1.9) |
| `AaModeInfo { id, label, description, taa_scale }` | a menu entry; `taa_scale` (`taaScale`) is the mode's own TAA render scale |
| `SettingsToPage`, `SettingsToWorker`, `SettingsOptions`, `GpuInfo`, `InitSettings`, `KIT_VERSION` | the protocol, below |

`renderer` feature (worker side):

| Item | |
|---|---|
| `AaMode::to_anti_aliasing()` / `AaMode::from_anti_aliasing(&AntiAliasing)` | the renderer's constructors (`none`, `smaa`, `msaa4`, `taa(TaaConfig::native() / preset(..))`); back to the closest mode |
| `apply_anti_aliasing(renderer, mode, on_event) -> Result<(), String>` | `set_anti_aliasing`, then `commit_load` with `LoadingStats::phase_label()` as progress when the structure changed (none between TAA presets; also after the renderer's own TAA → MSAA fallback, whose pipelines need it); `on_event(AaCompileEvent::{Start {mode, compiles}, Progress {message}, Done {ok, error, mode, taa_fallback}})`, `Done` always. `SettingsToPage::from(event)` is the message |
| `probe_gpu() -> GpuInfo` | the worker's own lightweight `requestAdapter`: `is_fallback`, `max_texture_dim` |
| `apply_taa_scale(renderer, scale) -> Result<Option<f32>, String>` | the auto-tuner's `taa-scale`: `set_taa_render_scale` (no compile, history kept); `Ok(None)` without TAA. Call it from the frame loop, not while an `anti-alias` is pending (drop a pending `taa-scale` when one arrives) |
| `post_to_page(&msg)` | serialize and post from a dedicated worker |
| `SettingsToWorker::from_js(&JsValue)` | `None` for a message that is not the kit's |

`scene` feature: `scene_anti_aliasing(&AntiAliasing) -> AntiAliasingConfig`, so
a scene load keeps the app's mode (`scene.post_process.anti_aliasing = …`
before `load_scene_for_player`). It is the scene loader's
`anti_aliasing_to_scene` (awsm-renderer 0.47), so **the `scene` feature
pulls in `awsm-renderer-scene-loader`** (with no default features: no LOD
baking) and what it depends on (the glTF loader, the Basis transcoder,
materials, meshgen, particles, curves, glb-export). An app that loads scenes depends on
it already; one that only wants `scene_anti_aliasing` gets it too.

`web` feature (page side): `SettingsStore::new(prefix)` with
`with_reset_keys(..)`, `with_legacy_aa_keys(..)`, `res_scale` /
`set_res_scale`, `res_pixels` / `set_res_pixels` / `clear_res_scale`,
`migrate_supersample` (0.1.6's `ss` → the user's scale; the panel calls it),
`aa` / `aa_id` / `set_aa`, `get_bool` / `set_bool`,
`migrate_legacy_aa`, `reset_if_asked`, `reset_keys`, `url_aa`;
`observe_canvas(canvas, FnMut(CanvasSize))`, `CanvasSize::of(canvas)`;
`SettingsToPage::from_js`; `fullscreen::install(Some(&button),
FullscreenHooks { key, on_change })`, `fullscreen::toggle()`,
`fullscreen::is_fullscreen()`, `fullscreen::available()` ([Fullscreen](#fullscreen)).

`ui` feature: `SettingsPanel::new(container, canvas, store, &options, SettingsUi, log)`,
`.start(canvas, SettingsHooks { on_resize, on_anti_alias, open_button, extra_rows })`,
`.backing()`, `.aa()`, `.scale()`, `.open()`, `.close()`, `.ready()`,
`.handle(&SettingsToPage)`, `.handle_js(&JsValue) -> bool`,
`.is_user_scale()`, `.dpr()`, `.ceiling()`, `.is_open()`, `.use_auto()` (the Auto button), `.cost_changed()`,
`.set_auto_scale(scale)`, `.clear_auto_scale()`, `.tune_view()`; the auto-tuner
`.auto_tune(AutoTuneHooks { post_taa_scale, log, on_advice, on_struggling })`,
`.tune_ready()`, `.tune(TuneSummary, may_raise)`, `.tune_in(TuneSummary,
Option<bool>, Option<TuneContext>)`, `.set_tune_banner(Option<TuneBannerUi>)`
and `.show_tune_banner(Option<Advice>)` (0.1.9), `INPUT_IDLE_MS`
([An auto-tuner](#an-auto-tuner)). `SettingsUi`
holds the words and knobs (`title`, `hint`, `close_class`, notice and
overlay text, `show_aa`, `escape_stops`).

### `awsm-renderer-stats`

Core:

| Item | |
|---|---|
| `StatsCollector::new(StatsConfig)` | the worker-side collector |
| per frame | `begin_frame(now)`, `lap(phase, now)`, `skip_lap(now)` (time in the frame that is no phase's: a single-threaded app's physics steps), `end_frame(FrameInput, &impl TimingSource) -> Option<Window>`, then `report(&window, app_sections) -> FrameReport` |
| lifecycle | `mark_ready()` (scene on screen: warm-up starts), `reset()` (scene reload), `restart()` (a new app instance), `placeholder()`; each returns the report to post |
| from the page | `handle(StatsToWorker)`, `set_view(shown, open)`, `page_sample(gaps, parts, frames)`, `is_open(id)`, `renderer_detail()`, `refresh_ms()` |
| app figures | `smooth(key, value)`, `smoothed(key)` |
| `StatsConfig` | `renderer_label`, `page_label`, `phases`, `render_phase`, `sections: Vec<SectionSpec>`, `pacing_row`, `renderer_in_budget`, `report_span_ms` |
| `FrameInput { t_ms, cpu_ms, late, interval, paced_skips }` | one presented frame |
| `Window { seconds, frames, span_ms, late: LateStats }` | `LateStats::row(label)` is the shared "late frames" row |
| `FrameReport { status, budget, display, gpu, renderer, app, page, summary }` | `groups()` in display order; `summary` has the raw `refresh_ms`, `fps`, `cpu_ms`, `gpu_ms`, `page_ms`, `frame_interval` for a governor (`gpu_ms` only for a window with a fresh GPU sample and the GPU group collapsed, 0.1.8) |
| `StatGroup` (= `AppSection`) | `id`, `label`, `lane`, `headline`, `bad`, `rows`, `budget_ms` (joins the frame budget), `budget_label` (the lane's label when not the group's, e.g. one lane for a thread two sections share); builder methods |
| `StatRow` | `label`, `value` (the display string), `depth`, `bad`, `lane` + `share` (a budget bar) |
| `TimingSource` | the renderer's running totals (`()` = none) |
| helpers | `format::{duration, per_frame, per_step, tenths, share, ordinal, fixed, value_pieces}`, `step_headline`, `frame_headline`, `duration_row`, `Smoother`, `NamedMeans`, `RefreshEstimator`, the constants (`EMA_ALPHA`, `WARMUP_FRAMES`, `GAP_MS`, `MIN/MAX_WINDOW_MS`, `LATE_WINDOWS`, …) |

`renderer` feature: `RendererTimings` (awsm-renderer's `profiling` as a
`TimingSource`), `StatsCollector::begin_renderer_frame(&mut renderer, now)`
(also switches `renderer.logging.cpu` between `SubFrame` and `Off` with the
renderer group), `stats_logging()` (build with it: GPU `Frame` tier),
`post_report(report)`.

`ui` feature: `StatsPanel::mount(prefix, panel, button, StatsHooks { post, on_help, page_part, app_sections, section_rows, shown })`
(`section_rows(group_id, &report) -> Vec<StatRow>`: page-side rows added to the end of an expanded group the worker sent),
`.handle(&StatsToPage)`, `.handle_js(&JsValue)`, `.page_frame(ms, part, count_frame)`,
`.set_open(bool)`, `.is_open()`, `.last_report()`.

### The JS twins (`js/`)

```js
import { Settings, resetSettingsIfAsked } from './kit/settings.js';
import { installStats } from './kit/stats.js';

resetSettingsIfAsked({ prefix, extraKeys: [], legacyAaKeys: null });   // → bool
const settings = new Settings({ prefix, canvas, container, options, ui: {}, log });
settings.backing(); settings.aa(); settings.scale();
settings.start({ onResize({ width, height }), onAntiAlias(id), openButton, extraRows: () => [els] });
settings.handleMessage(msg);   // → true for the kit's settings messages
settings.ready(); settings.open(); settings.close();
settings.isUserScale(); settings.dpr(); settings.ceiling(); settings.isOpen(); settings.useAuto();
settings.prefix(); settings.displayKey();   // 0.1.9: what the auto-tuner keeps is keyed by them
settings.setAutoScale(scale); settings.clearAutoScale(); settings.tuneView();

import { Tuner } from './kit/tune.js';
const tuner = new Tuner({ settings, post, log, onAdvice, onStruggling, banner });   // attaches to settings
tuner.ready();                                 // the scene is on screen
tuner.report(statsMessage, mayRaise, context); // each `stats` report (0.1.9: both optional, below)
tuner.costChanged();                           // the app changed what a frame costs
tuner.showBanner(kind, detail);                // the kit's banner now (0.1.9: 'struggling' | 'slow')

const stats = installStats({ prefix, panel, button, post, onHelp, pagePart, appSections, sectionRows, shown });
stats.handleMessage(msg);      // → true for `stats`
stats.pageFrame(ms, part, { frame });
stats.setOpen(open); stats.isOpen(); stats.lastReport();

import { installFullscreen, toggleFullscreen, isFullscreen } from './kit/fullscreen.js';
installFullscreen({ button, key: 'KeyF', onChange(active) {} });
```

`settings.js` also exports the policy functions (`ResolutionState`,
`autoScale`, `defaultScale`, `backingSize`, `scaleCeiling`, `initialAa`,
`pickDefaultAt`, …) and `SETTINGS_UI`, the default words; `tune.js` exports
`TunePolicy` (the crate's twin), `frameInterval`, `frameBudget`, `contextOf`
and the constants; `tune-banner.js` exports `TuneBanner`, `TUNE_BANNER_UI`,
`TUNE_BANNER_CSS`, `bannerText`. `kit-web.js` exports `KIT_VERSION`;
`Settings` warns in the console when the worker's `kitVersion` (in
`settings-options`) differs, i.e. when the crates' tag and the synced JS
are out of step.

**Showing and hiding.** Every element the kit shows and hides (overlays,
the anti-aliasing row, the stats panel and its groups' rows) gets the
`hidden` attribute *and* an inline `display: none`, removed again when shown
(`setShown` / `dom::set_shown`). The attribute alone loses to an app rule
such as `.settings-overlay { display: flex }`, which the Rust templates
have. An app that shows or hides a kit element itself should do the same,
or call the kit (`open()`, `close()`, `setOpen()`).

### Per-pass call counts

The stats panel's **render passes** group (0.1.7, under GPU): per frame,
each render / compute pass's runs, draws (instances) and dispatches
(workgroups), busiest first. Counted only while the group is open
(`TimingSource::set_pass_counting` → awsm-renderer's
`profiling::set_pass_counting`), so closed it costs nothing. An indirect
draw or dispatch counts one instance / workgroup.

## Protocol

Every message is a plain object with a kebab-case `type` and camelCase
fields (the C family's envelope; Rust deserializes the same objects with
serde-wasm-bindgen).

| Direction | `type` | Fields |
|---|---|---|
| worker → page | `settings-options` | `modes: [{id, label, description, taaScale}]`, `defaults: {desktop, coarse, software}`, `resolution: {minScale, maxScale, step, pixelBudget, minEffectiveDpr, coarseStart, softwareStart, maxTexture, maxEffectiveDpr}`, `gpu: {isFallback, maxTextureDim} \| null`, `kitVersion` |
| worker → page | `gpu-info` | `isFallback`, `maxTextureDim` (for apps that probe later; also inside `settings-options`) |
| worker → page | `aa-compile-start` | `mode`, `label`, `compiles` (false between TAA presets: no overlay) |
| worker → page | `aa-compile-progress` | `message` |
| worker → page | `aa-compile-done` | `ok`, `error`, `mode` (what runs now), `taaFallback` (why TAA was replaced, if it was) |
| worker → page | `stats` | a `FrameReport` |
| page → worker | `anti-alias` | `mode` |
| page → worker | `resize` | `width`, `height` |
| page → worker | `taa-scale` | `scale` (the auto-tuner's TAA render scale; 0.1.8) |
| page → worker | `stats-view` | `shown`, `open: [groupId]` |
| page → worker | `stats-page` | `gaps: [ms]`, `page: [{name, ms}]`, `frames` |

The app's `init` carries the canvas and its own fields; it adds `width`,
`height` and `aa` (the mode id) — `InitSettings`.

Storage (all under the app's prefix): `res_scale` (`"0.80"`, `"1.40"`), `res_pixels` (the canvas's native pixels when it was chosen), `aa` (the id), the auto-tuner's `tune_play[:<scene>]` and `tune_start2[:<scene>]:<display>` (0.1.9),
`stats` (`"1"`/`"0"`), `stats_open_<group>`. 0.1.6's `ss` / `ss_amount` are
migrated once (an `ss` becomes `res_scale`) and removed. URL: `?reset` clears
exactly those (plus registered keys); `?aa=<id>` overrides the mode for the session,
unstored.

## Depending on it

```toml
[dependencies]
awsm-renderer-settings = { git = "https://github.com/awsm-fun/awsm-renderer-kit", tag = "v0.1.3", features = ["renderer", "scene"] }
awsm-renderer-stats = { git = "https://github.com/awsm-fun/awsm-renderer-kit", tag = "v0.1.3", features = ["renderer"] }

# While iterating on the kit next to the project:
[patch."https://github.com/awsm-fun/awsm-renderer-kit"]
awsm-renderer-settings = { path = "../awsm-renderer-kit/crates/settings" }
awsm-renderer-stats = { path = "../awsm-renderer-kit/crates/stats" }
```

- Cargo still resolves the git source when a `[patch]` replaces it, so the
  tag must exist on the remote (or be in Cargo's cache) even while patched.
  Before a tag exists, use plain `path =` dependencies.
- Features: worker crate `renderer` (+ `scene` if it loads scenes); a Rust
  page `web` + `ui`; a Rust crate that is both (the Rust family's single
  crate) enables both sets — they only compile web-sys bindings.
- The kit needs what awsm-renderer needs: `--cfg=web_sys_unstable_apis` in
  `.cargo/config.toml` under `[target.wasm32-unknown-unknown] rustflags`
  (an env `RUSTFLAGS` replaces it; add the cfg there too), and a wasm-capable
  clang for `meshopt` (`CC_wasm32_unknown_unknown` etc.).
- awsm-renderer 0.46.0 does not build with `default-features = false`
  (`animation` is referenced unconditionally), so the kit uses its defaults.

### Syncing the JS twins

```sh
../awsm-renderer-kit/scripts/sync-js.sh <project-dir>            # copy into <project>/dom/runtime/kit/
../awsm-renderer-kit/scripts/sync-js.sh <project-dir> --check    # CI: fail if they differ from this kit
../awsm-renderer-kit/scripts/sync-js.sh <project-dir> --dest web/kit
```

Each copy starts with a header naming the kit version. Never edit the copies;
re-sync after bumping the kit tag in the project's Cargo.toml, so the worker
and the page speak the same version.

In a project's CI, without a kit checkout next to it: fetch the pinned
tag's tarball and run its script (a shallow `git clone --branch <tag>` of an
annotated tag prints "… is not a commit!" warnings):

```sh
tag=v0.1.3   # the tag in renderer/Cargo.toml
tmp=$(mktemp -d)
curl -sL "https://codeload.github.com/awsm-fun/awsm-renderer-kit/tar.gz/refs/tags/$tag" | tar -xz -C "$tmp"
"$tmp"/awsm-renderer-kit-*/scripts/sync-js.sh . --check
```

### Fullscreen

The page's real fullscreen (the Fullscreen API) for the app's own
Fullscreen button and the F key: `fullscreen::install` in the crate (re-exported
by `awsm-renderer-settings` with `web`), `installFullscreen` in
`js/fullscreen.js`.

- **The whole page** goes fullscreen, not the canvas, so the HUD, menus and
  panels stay over it. The canvas follows the screen through the settings'
  canvas observer, within the pixel budget, like any other resize.
- **The app owns the button**: its place, look and words. The kit makes it
  toggle, keeps `aria-pressed` on it in step (style the icon on that), and
  hides it where the page cannot go fullscreen (an iPhone; an iframe without
  `allow="fullscreen"`). Pass no button for the key alone, or `key: None` /
  `null` for the button alone.
- **F** toggles unless a modifier is held, the key repeats, or the focus is in
  a field.
- **Escape** is the browser's while fullscreen: it leaves fullscreen and the
  page never sees the keydown. `on_change(active, by_page)` /
  `onChange(active, { byPage })` hears every change, whatever caused it;
  `by_page` / `byPage` is true when this page's own toggle (its button, F)
  asked for it. A game that pauses on Escape should pause on a leave the
  page did not ask for (`active` and `byPage` both false).
- **In an iframe** (awsm.fun plays bundles in one, with `allow="fullscreen"`)
  the frame goes fullscreen with the page. The host sees its iframe match
  `:fullscreen`, and can hide its own chrome with CSS alone.
- **GPU cost while fullscreen:** a `backdrop-filter` over the live canvas
  (a frosted button or panel) re-reads the canvas every frame. Drop it while
  fullscreen (`:root:fullscreen .my-button { backdrop-filter: none }` with an
  opaque background) so the screen is the canvas and solid overlays only.

## How to adopt

Seven projects adopted v0.1.1; each is a worked example of one shape:

| Shape | Project | Look at |
|---|---|---|
| JS page, Rust render worker, C app worker | `templates/simple-multithreaded-c` (the pilot), `templates/physics-multithreaded-c`, `games/dreidel-derby` | `renderer/src/render.rs` (`start`, `kit_message`, the frame), `renderer/src/stats.rs` (the app's sections), `dom/runtime/main.js` |
| Rust page, render worker, shared memory | `templates/physics-multithreaded`, `templates/physics-isaac`, `templates/physics-mujoco` | `main_thread.rs` (the panels), `render_thread.rs` (the collector), `stats.rs` |
| Rust page, one game worker, no shared memory | `templates/physics-singlethreaded` | `game.rs`, `stats.rs` |

### Every project

1. Bump to awsm-renderer 0.46.0 (`AntiAliasing { .. }` and
   `AntiAliasingConfig { .. }` literals need `taa: None`; the kit replaces
   most of them anyway). Bump the Basis transcoder cache key if the project
   has one (the vendored files are unchanged in 0.46).
2. Add the two crates at a tag (above), no `[patch]` in what you commit.
   Keep the storage prefix: stored choices carry over (`aa` ids
   `off`/`smaa`/`msaa` are the same strings; `res_scale` and the stats keys
   are the same keys). Users who never chose get the new desktop default,
   TAA.
3. Choose the defaults in one `settings_config()`. Every port offers all
   seven modes. Isaac and MuJoCo had a fixed MSAA 4× and kept it as the
   touch default (`AaDefaults { coarse: AaMode::Msaa, .. }`); Dreidel Derby
   sets `pixel_budget: 2_000_000.0`. Everyone took the software-GPU seed
   (Isaac and MuJoCo had none before).
4. The GPU probe and the options:
   - **Rust page**: the page is the same crate, so it calls `probe_gpu()`
     itself, then `SettingsPanel::new(.., &SettingsOptions::new(&settings_config(), Some(gpu)), ..)`
     before it sizes and transfers the canvas. No round trip.
   - **JS page**: the worker runs `probe_gpu()` at module start and posts
     `settings-options` (and `post_report(collector.placeholder())`); the
     page builds `Settings` from it, then sizes the canvas, transfers it and
     posts `init { …, width, height, aa }`.
5. Worker: build the renderer with `mode.to_anti_aliasing()` and
   `stats_logging()`. Before a scene load,
   `scene.post_process.anti_aliasing = scene_anti_aliasing(&renderer.anti_aliasing)`.
   On `anti-alias`, keep only the latest pick, take the renderer out of the
   frame loop and run
   `apply_anti_aliasing(.., |e| post_to_page(&SettingsToPage::from(e)))`.
6. Stats, per frame: `begin_renderer_frame`, `lap` between your phases
   (`skip_lap` over time that is no phase's; read the clock only when
   `renderer_detail()`), then
   `end_frame(FrameInput { late, interval, paced_skips, ..FrameInput::new(t, cpu_ms) }, &RendererTimings)`;
   on `Some(window)`, build your sections and `post_report(collector.report(&window, sections))`.
   `mark_ready()` with your `ready`, `reset()` when a scene reload starts,
   `restart()` when the app's own counters restart.
7. Messages: dispatch the worker's incoming messages with
   `SettingsToWorker::from_js` / `StatsToWorker::from_js` before your own
   enum, and the page's with `SettingsPanel::handle_js` /
   `StatsPanel::handle_js` (`settings.handleMessage` / `stats.handleMessage`
   in JS). Each returns "not mine" for anything else, so the kit's
   `{type: …}` objects live beside an app's own `msg` / `kind` enums.
8. Delete the project's own AA enum, resolution code, `?reset`, GPU probe,
   compile overlay, stats panel and profiling code, and its stats atomics or
   timing-table writes that only the panel read.

### The C family

- `renderer/web/worker.js`: `init(canvas, baseUrl, width, height, aa)`;
  `anti-alias`, `stats-view` and `stats-page` go whole to one `kit(message)`
  export.
- `dom/runtime/settings.js` and `stats.js` are replaced by the synced
  `dom/runtime/kit/`. The static Settings modal, notice and compile overlay
  leave `index.html` (the kit builds them into `#ui` with the same ids and
  classes); the buttons and `#stats` stay. PMC and DD added a
  `dom:kit-check` task (the tag's tarball, `sync-js.sh --check`; see
  [Syncing the JS twins](#syncing-the-js-twins)).
- **Stats move into the render worker.** The worker builds the C app's
  group from the bridge block (`step_work_us`, `latest_step`, the timing
  table's `APP_PHASE` entries) as an app section with a budget lane, and
  writes `bridge_stats.detail` itself from the open groups (the C app keeps
  reading it; the page no longer writes it). `bridge.h`'s layout is
  unchanged; the renderer's own timing-table entries are gone (they are in
  the report).
- **PMC**: a second section `physics` (Box3D stages, solve parts, the
  thread-count label set per report). One budget lane for the app worker's
  whole step: `budget_ms` on the app section only, with
  `.budget_label("app worker (app + Box3D step)")`. The page's game rows
  ("balls dropped") and "last cue" (audio runs on the page) go under the
  app group with `installStats({ sectionRows })`.
- **DD**: `ui: { escapeStops: true, noticeText: … }` replaces its modal.js
  patch and notice wording; the Settings checkbox for stats is an
  `extraRows` row calling `stats.setOpen`; `settings.open()` serves the
  title and pause menus; its renderer `Pacing` feeds
  `FrameInput { interval, paced_skips }`. Its auto-tuner became the kit's
  in 0.1.8 ([An auto-tuner](#an-auto-tuner)); the game keeps the hooks
  (Lite graphics on `onStruggling`, an advice banner, `mayRaise` between
  rounds). Its game
  keys (`muted`, `best`, `learned`) are no longer cleared by `?reset`; pass
  `extraKeys` to `resetSettingsIfAsked` for any game *option* that should
  be.

### The Rust family

- **Page**: `SettingsPanel` and `StatsPanel` are web-sys, no dominator, and
  build the DOM the dominator code did (`settings-overlay`,
  `settings-modal`, `settings-row`, `res-slider`, `settings-select`,
  `stats-group`, …), so the inline CSS kept working unchanged (the kit hides
  with an inline `display: none`, see "Showing and hiding"). The panels go
  into `body` after the app's own Settings button; mount order sets the
  Tab order. Isaac and MuJoCo keep their `×` class and hint
  (`SettingsUi { close_class: "settings-close", hint: … }`).
- **v1 legacy keys** (MT, ST):
  `SettingsStore::new(prefix).with_legacy_aa_keys("awsm_msaa", "awsm_smaa")`,
  then `reset_if_asked()`, then `migrate_legacy_aa()`, once at start.
- **MT**: the collector runs in the render worker. The physics worker's
  figures (step time, late steps, pool split) still live in the
  `BodyMotion` atomics; the render worker reads them at window close and
  builds the `physics` section (label with the pool size). Don't lock the
  renderer's `profiling` tables from the main thread (an `Atomics.wait` trap
  risk). `RenderMsg::Timings` and the `DETAIL_*` bits are gone.
- **ST**: the collector runs in the one game worker:
  `renderer_label: "renderer (game worker)"`, `renderer_in_budget: false`,
  one budget lane for the whole worker on the physics section
  (`.budget_label(…)`), and the physics steps inside the frame kept out of
  the renderer's phases with `skip_lap`. No COOP/COEP, which the kit does not
  need.
- **Isaac**: a `poses` section from the pose-block counters (samples/s per
  robot, late via `FrameInput::late`, dropped stream frames), no budget
  lane.
- **MuJoCo**: the MuJoCo JS worker still reports `{kind: "stats"}` to the
  main thread, which forwards it to the render worker (`{kind:
  "sim-stats"}`); the `sim` section is built there and joins the budget.
  `{kind: "profile", on}` to the MuJoCo worker follows the panel (sim group
  open and panel shown).
- The About modal's Stats tab is each app's own text: keep it in step with
  the group labels.

## An auto-tuner

The kit's resolution auto-tuner (0.1.8; it began as Dreidel Derby's): the
policy is `TunePolicy` in the crate's core (pure, clock-free, unit-tested)
and its twin in `js/tune.js`, run against the same sequences
(`fixtures/tune.json`). The page adapters wire it to the Settings: `Tuner`
in `js/tune.js`, `SettingsPanel::auto_tune` in the crate.

**What it holds to: at least 60 fps with headroom, then the sharpest picture
that fits.** The frame rate says when a frame is in trouble; the GPU time is
a relative figure, comparable only within one power state of the GPU
([GPU power states](#gpu-power-states)). From each stats report (`summary`:
`gpuMs`, `fps`, `refreshMs`; reports with a `status` are skipped):

- **Budget**: the frame interval of the slowest rate at or above 60 fps that
  divides the refresh (`frame_interval` / `frameInterval`: 60 Hz 16.7 ms,
  75 Hz 13.3, 110 Hz 9.1, 120 Hz 16.7, 144 Hz 13.9, 240 Hz 16.7, 360 Hz
  16.7). A frame pacer should present at that same interval: use the kit's
  helper rather than a threshold of its own. A refresh slower than 60 Hz is
  never believed (a GPU that cannot keep up holds the page's own frames back
  too: a phone at 25 fps measures 25 Hz).
- **The GPU figure** is `summary.gpuMs`, which awsm-renderer-stats 0.1.8
  gives only for a window with a fresh GPU sample, and not while the stats
  panel's GPU group is open (its per-pass timestamps inflate the cost on
  some GPUs); the panel shows a held figure as "(held)". Without it the
  tuner goes by the frame rate.
- **Lower on missed frames**: the frame rate under 95% of its target (not
  known to be capped by something else) with the GPU over 75%, two reports
  in a row: any lever, to where the cost model (the same as for raising,
  below) puts the GPU at 75% (a one-second mean near the budget hides the
  frames over it). Without a GPU figure: two reports under 95% of the frame
  rate, 10% lower.
- **The GPU time alone** (over 88%, the frame rate held or unknown) moves
  only a canvas **above** native, toward native: that extra is where
  headroom is spent. Never TAA's render scale, never the canvas below
  native: those need missed frames. Two reports (five while the reading is a
  slow power state's: 1.25–1.6× the fastest settled reading of the same
  frame, the same pixels, TAA scale and context, in the last 5 minutes). And
  the lowering is a probe: if its first settled reading in that context has
  not fallen by half of what the pixels predict (a GPU that holds itself
  busy at a share of its choosing reads the same at any size), the canvas
  goes back up and the GPU time alone lowers nothing more until the next
  calibration. A reading still falling (more than 2% under the one before)
  with the frame rate held does not count: it is the smoothed figure
  catching up with a lowering (EMA 0.35 a window: after a drop from 45 ms to
  14 it reads over a 16.7 ms budget for ~7 s, the frame rate at 60 all
  along).
- **The opening is warm-up, not cost** (0.1.9). For 12 s after `ready`
  and after a restart (the page visible again, a mode's pipelines compiled;
  not a resize, a slider move or Auto) missed frames lower nothing, the GPU
  time alone lowers nothing, nothing counts toward the last resort or
  "slow" advice, and no reading is settled (none teaches a context's cost,
  raises, or judges a move). Dreidel Derby on an M1 Max at 1512x982 dpr 2
  opened every load at 53–56 fps with a first GPU reading of ~16.97 ms
  whatever the scale (pipeline compiles, texture uploads, and macOS taking
  ~10 s to step the GPU up), and the remembered start ratcheted down a step
  a load: `1.00,0.50` → `0.85,0.50` → `0.75,0.50`. Twelve seconds: the GPU
  stepped up on its own ~10–11 s after the scene was on screen, and the
  stats' smoothed frame rate shows it two windows later. The escape hatch:
  under 36 fps (60% of the target) three reports in a row is not warm-up (a
  slow power state is at most ~1.4–1.6× dearer, so the frame would miss the
  budget in the fast state too) and lowers as missed frames do, with no
  counter-check (below).
- **The frame rate's heading** (0.1.9). The stats smooth the frame rate as
  they do the GPU time (EMA 0.35 a window), so the tuner reads where it is
  heading too (the report before plus the change over 0.35). A rate rising
  and heading for the line is recovering, not missing (three reports after
  a lowering that fixed a 40 fps frame outright it still reads 56.4 and
  took a second lever before).
- **A lowering must show it helps** (0.1.9). A lowering on missed frames
  (busy GPU or not) is judged at the next report 3 s on, in the same
  context (in another, no verdict: it stays unproven): where the frame rate
  is heading must be 3% over the lower of the reading and its heading when
  the lowering was made (a rate still falling as it was made is judged
  against where it was going: 60 → 50 fps, a lowering worth +8% read 54.1
  against 54.2 and was undone). Up and holding, it is proven; up but still
  short, the next lever may follow; not up, it was not the pixels (a 30 fps
  cap, a 50 Hz display, a throttled page, a GPU still warming up): the
  levers and the failed scales go back to where they were before it (a
  canvas take-back counts toward the move budget), no other lever is tried,
  and missed frames move nothing and count toward no last resort until the
  frame rate holds 3 reports, or for 3 minutes (6, 12, … up to 24 each
  time this session), or the canvas size, the mode or the cost changes: a
  temporary cap never turns tuning off for good. While the frame rate does
  not hold, nothing is raised past 75% and no trial is made (no burst of
  resizes at the first menu after play).
- **An early lowering is counter-checked** (0.1.9). A GPU that steps up
  later than the grace (12.5–18 s in) does so just after a lowering at
  13 s, and its step-up reads as the lowering's gain: simulated, the start
  ratcheted 0.60 → 0.55 → 0.50 → 95% → 90% over five loads, one way without
  GPU timing (no raise path). So a lowering within 30 s of the opening
  (not under the escape hatch), once proven, goes back once a grace, at a
  quiet moment 14 s or more in (TAA's lever at any moment: no resize; the
  canvas at a good moment); only missed frames lower it again, and 5 s
  held in the lowering's context proves the levers put back. A device that
  needs the lowering pays one dip in its first session; the next resumes
  the proven start.
- **Contexts** (0.1.9): **the scale is chosen for play.** Each report is
  `menu` (a title, results, an interlude) or `play` (the scene as it is
  played; a paused game whose frame costs what play costs is play). Play's
  cost is its **peak** settled reading over 5 minutes at the current canvas
  size (else at the size it was measured at last), so a round that turns
  heavy keeps counting; a menu's is its latest. A context teaches only once
  it has run 5 s (the smoothed figure still carries the other context's cost
  before). Every raise, of the canvas or of TAA's render scale, keeps play
  within 75%, and a menu within 82% once play's cost is known and the frame
  rate holds (75% otherwise): Dreidel Derby's title, ~1.9 ms dearer than
  play at 145% (depth of field), no longer holds play ~2 ms under what it
  affords. Play's cost is also known as a ratio to a menu's at the same
  pixels (`play_ratio()` / `playRatio()`), which the adapters keep across
  sessions (`<prefix>tune_play`, `<prefix>tune_play:<scene>`: `"1.300,<epoch
  ms>"`, believed 30 days, replaced when a session measures it again;
  `?reset` clears it) and seed at the start (`seed_play_ratio`), so a second
  session's title holds play to 75% before play is ever measured. A raise
  that a settled reading in play allows is kept for the next good moment (up
  to a minute) and made at its first report, with the frame rate held (and
  only if the moment's context was held to: a title whose cost is unknown
  waits for its own reading).
- **Raise** when the cost at the raised scale, by the cost model (a share of
  the frame that does not grow with the pixels: learned from the report at a
  canvas move and the first settled one after it, same TAA scale, same
  context, within 30 s; else 40%, at most 60%), fits every context's aim;
  only for a gain worth a resize (10%, or two steps if less); only on a
  settled reading (within 2% of the report before: the GPU figure is
  smoothed, EMA 0.35 a window, so after a resize it lags) at least 7 s after
  a lever move or a context change, going by the reading or where it is
  heading, whichever is higher (in Dreidel Derby a reading 4 s after a move
  passed the 2% test still a few percent short, and the title ended at
  84–85% against its 82% aim; simulated with ±0.6% noise, raises kept over
  84.5%: 6 → 0); never in the first 14 s after `ready` (the GPU starts in the
  fast state the load put it in, then steps down; and a load that starts
  slow often steps up on its own by then, [GPU power
  states](#gpu-power-states)); only at a good moment (`mayRaise` / `may_raise`;
  the Settings modal open counts as one; and for 15 s after Auto), because a
  canvas resize hitches and resets TAA's history. Two settled readings over
  82% after a raise (over 88% for a menu allowed 82%) put it back where it
  came from, and it counts as failed.
- **Trials** (0.1.9): when no raise fits by the figures but the frame rate
  holds and the GPU reads (and is heading) under the trial line (75% in
  play; in a menu 80%, and 70% while play's cost is unknown: a reading that
  low with no full step fitting is a slow state's, not the 74% of a GPU
  already at its aim), one step up (the least gain worth a resize) is tried
  at a good moment if its predicted cost where it is watched stays under 88%
  (every other known context's under its aim): a slow power state usually
  steps up under the added load. It is judged on where the smoothed GPU time
  is heading (the report before plus the change over the EMA's 0.35), once
  two reports agree within 3% (or with no verdict in 20 s): kept within the
  line; else back at the next good moment, so a verdict that lands after
  play has started makes no resize over the action (at once only if frames
  are missed meanwhile); the scale counts as failed, and no trial follows
  for a minute. Two trials at most between
  calibrations (Auto, a mode or a cost change; a resize does not reset the
  count), the second only after a kept one or with a slow power state seen.
  (The fast-state title at 135%, true cost at 145% 83%: back in 200 of 200
  noise seeds, where judging on the smoothed reading kept it in 96.)
- **Bounded moves** (0.1.9): canvas moves that answer no missed frame
  (raises, trials, their take-backs, the GPU time's lowerings) are at most 4
  in any 10 minutes; a raise waits for the window (a take-back is always
  made, and counts). Auto clears the count; a resize or a mode change does
  not. A scale that failed caps raises at `failed × sqrt(0.75 / 0.88)` for
  3 minutes, twice as long each time the same lever fails again (6, 12, up
  to 24 minutes) until the next calibration.
- **A remembered start** (0.1.9): the adapters keep the levers the tuner
  settled at (no move for 30 s, the scale the tuner's, and either the frame
  rate held with any lowering proven, `start_proven()` / `startProven()`, or
  the levers where the last resort fired, `floor_start()` / `floorStart()`,
  so a device that never reaches the rate does not replay its descent each
  load) for each display (`<prefix>tune_start2[:<scene>]:<css w>x<css h>@<dpr>`,
  `START_KEY`: `"<canvas>,<taa or empty>,<budget ms>,<epoch ms>"`, believed
  30 days; the first 0.1.9 builds' `tune_start:…` keys are dropped at start,
  never resumed) and,
  at the next session's first report on the same display and refresh budget,
  resume each lever that is **lower** than the default (`resume_taa` /
  `resumeTaa` for TAA's render scale, `set_auto_scale` for the canvas):
  never higher, so a raise is still earned by measurement, and the normal
  raise path takes them back up when the figures allow. A machine that
  needed a lowering does not replay its missed frames on every visit. A
  resumed start opens like any other load: its slow opening is warm-up and
  lowers nothing (it never ratchets), and it is not a failed scale, so the
  figures (and trials) take it back up. Resumed and unchanged, it is not
  stored again: its 30 days run from the session that proved it, so one bad
  session cannot hold a display low for good. Auto forgets every remembered
  start; so does `?reset`. A window resize or another display writes under
  its own key. Not for a user's scale.
- **Levers**, under a TAA mode: a canvas above native comes down to native
  first; then TAA's internal render scale, from the mode's own down to 50%
  (`taa-scale` → `apply_taa_scale`: no compile, history kept); then the
  canvas below native. Raising reverses that. So the canvas is never
  stretched below native while TAA still has a lever. Without TAA the
  canvas is the only lever.
- **Steps**: the first move after start (and after Auto, a mode or a cost
  change) goes straight to where the figures point; later ones move at most
  15%. Nothing is judged for 2.5 s after `ready` (every scene load: call it
  again), nor for 3 s after a change, nor while the page is hidden, nor
  between an anti-aliasing pick and its `aa-compile-done`; and nothing is
  lowered in the 12 s opening after `ready` or a restart (above).
- **The user's choice is never moved** (below). If the figures say it is
  well off, `onAdvice({ kind: 'slow' | 'sharper', scale, suggested })`
  hears it after three such reports, once per choice: offer
  `settings.useAuto()`. "Slow" needs frames missed at it with the GPU over
  75% (or the GPU over the whole budget): a high GPU reading with 60 fps held
  may be a slow power state. "Sharper": under 62% with 15% more scale to
  gain, at a good moment.
- **The last resort**: every lever at its floor (canvas and TAA at 50%) and
  the frame still missing the budget for 8 reports in a row, **or** (0.1.9)
  a lowering on missed frames that gained nothing has gone back and the
  frame rate stays under 48 fps (80% of the target) for 8 reports in a row,
  the levers left where they are (lowering does not help: a CPU-bound
  phone, a frame too slow at any scale; in Dreidel Derby's model 13 s after
  the opening grace, where the old descent to the floor took about as
  long): `onStruggling({ gpuMs, fps, budget })`, once (Dreidel Derby
  switches to Lite graphics). A fixed 30 fps cap (a low-power mode) fires
  it too, by design: lighter graphics are a fair answer there; a 50 Hz
  display at 50 fps does not. A 5-report dip does not. The default banner
  says the same for both ("can't hold a steady 60 fps here … a lighter
  anti-aliasing mode may help"). Only a firing at the floor is a floor
  start (`floor_start`): with the levers not lowered there is nothing to
  remember. An app that changes what a frame costs (lighter graphics,
  another kind of scene) calls `tuner.costChanged()` /
  `SettingsPanel::cost_changed()`: the model and the failed scales are
  forgotten, the canvas goes back to the default and TAA to the mode's own
  scale (posted to the worker), and tuning starts afresh.
- **The default banner** (0.1.9): an app that does not pass `onStruggling`
  / `on_struggling` gets the kit's banner when the tuner runs out of levers
  ("can't hold a steady 60 fps here … a lighter anti-aliasing mode in
  Settings may help", with a Settings button), and one without `onAdvice` /
  `on_advice` gets it for a user's resolution at which frames are missed
  (with Use Auto). Shown only at a good moment with no input for 3 s and
  nothing held (so an app passing `true` for every report still gets none
  over the action); at most once a session per kind and page
  (sessionStorage); Dismiss, or Escape (caught ahead of the page, in the
  capture phase on the window, and neither the Escape nor its keyup reaches
  the page's own handlers, so a game does not pause for it; keys pressed on
  its buttons stay in it, down and up; hidden, it takes no keys). A queued
  banner is dropped when the
  user presses Auto, moves the slider or picks a mode. A hook the app passes
  replaces it for that kind, so a game that handles them gets one message,
  its own. `banner: false` / `set_tune_banner(None)` turns it off; `banner:
  { container, ...words }` / `set_tune_banner(Some(TuneBannerUi { .. }))`
  words it (`TUNE_BANNER_UI`); JS `banner: { show(kind, detail) }` replaces
  it. An app's own hook can still show it: `tuner.showBanner(kind, detail)`
  / `show_tune_banner(advice)`. `tune.js` loads `tune-banner.js` only when it
  first shows the banner (a deploy missing the file still tunes). Styled
  like the Settings panel: the app's CSS on `.tune-banner`,
  `.tune-banner-text` (the polite live region, `role="status"`, its text set
  just after the banner shows so it is announced; the buttons are outside
  it), `.tune-banner-actions`, `.tune-banner-action`,
  `.tune-banner-dismiss`; shown and hidden with `hidden` plus an inline
  `display: none`, inline z-index 24; a default look as one constructed
  stylesheet in `document.adoptedStyleSheets` (a strict CSP's `style-src`
  does not block it; a `<style id="awsm-kit-tune-banner-style">` at the start
  of `<head>` where that is unsupported), every rule `:where(…)` (zero
  specificity: any app rule wins).
- **Another display** (a window dragged between a Retina and a 1x screen):
  a default anti-aliasing mode follows the density (an upscaling preset
  under 1.5 becomes plain TAA, and back), and the tuner starts over. A
  stored or `?aa=` mode is kept.

Simulated (`fixtures/gen-tune.mjs`) with the measured Dreidel Derby model
(1536x864 at 1x, the fast state: play 8.4 ms at 100%, 11.9 at 145%; the
title 8.05 / 13.8; the slow state 1.4×): the title alone settles at 135%
(74%; after two minutes with no play, one trial to 145%, heading for 83%,
goes back); a load whose GPU sits in the slow state (11.3 ms at 100%) takes
a trial step to 110%, the GPU steps up, and it settles at 140%; with play's
cost known, 145% (play 71%, the title 83%).

Wiring, JS page (the Settings tell the tuner about resizes, slider moves,
mode changes, compiles, the display and Auto themselves):

```js
const tuner = new Tuner({ settings, post: (msg) => worker.postMessage(msg), onAdvice, onStruggling });
// the worker's messages:
if (stats.handleMessage(msg)) tuner.report(msg, mayRaise, context);
// the scene is on screen (after every load):
tuner.ready();
```

`mayRaise` and `context` (0.1.9), both optional:

| The app passes | A good moment | Context |
|---|---|---|
| nothing | no input (keys, pointer, wheel, touch, a gamepad) for `INPUT_IDLE_MS` (3 s) and nothing held down; 0.1.8: always | `play` |
| `mayRaise` | as given | a good moment `menu`, the rest `play` (0.1.8's two kinds) |
| `mayRaise`, `context` | as given | as given: a countdown or pause is `mayRaise: true` with `'play'` |

The Settings modal open is always a good moment. Dreidel Derby's wiring
(`mayRaise` = title or results) keeps working as it was and gains the
contexts: its title is the menu, the rest play.

Rust page: `settings.auto_tune(AutoTuneHooks { post_taa_scale: Box::new(|scale|
post(SettingsToWorker::TaaScale { scale })), log, on_advice, on_struggling })`,
`settings.tune_ready()` with the scene, and after each stats message
(`stats.handle_js(..)`): `settings.tune(TuneSummary { gpu_ms, fps,
refresh_ms }, may_raise)` (or `settings.tune_in(summary, may_raise:
Option<bool>, context: Option<TuneContext>)`, as the table) from
`stats.last_report()` when its `status` is `None`. A scene key for play's
kept cost: JS `new Tuner({ scene })` / `tuner.setScene(key)`, Rust
`settings.set_tune_scene(key)`. Worker: on
`SettingsToWorker::TaaScale { scale }` keep the latest and apply it in the
frame loop with `apply_taa_scale` (drop it on an `anti-alias`).

An app with a tuner of its own can still drive the levers directly:
`retune_target(mode)` says which applies; `setAutoScale` /
`SettingsPanel::set_auto_scale` (ignored for a user's scale, clamped to
`tune_ceiling`, remembered as canvas pixels across resizes, forgotten on a
new pixel ratio, never stored), `clearAutoScale`, and `taa-scale`.

### Known limits

- The cost model is two numbers (a share of the frame that does not grow
  with the pixels, and the rest that does); a scene whose cost is not like
  that (a sudden effect) is caught by missed frames, not predicted.
- **The GPU time alone never takes TAA's render scale or the canvas below
  native**: a GPU reading 90%+ with the frame rate held stays there (in the
  review's model GPUs, 58.5 fps at 93% busy holds; fps under 95% of target
  does not). A tighter frame-rate line would catch more of that, and more
  noise with it (±4 fps noise already trips the 95% line now and then).
- On the M1 Max the slow state resolved on its own after ~10 s of
  sustained load at ~66% busy (below). Another GPU may only step up under
  heavier load: in a first session (play's cost unknown) its trial is kept
  within 70%, so a GPU that waits for 80% busy or more stays where the
  figures put it (one trial up and back); once play's cost is known (or the
  menu has been alone for 2 minutes) the trial line is 80% (75% in play).
- A governor that flips state every few seconds never gives a settled
  reading inside a short good moment: the tuner then raises rarely (in the
  review's model, 125% where a steadier GPU reaches 145%).
- A slow power state is only seen on a frame measured faster before.
- A scene that grows 25–60% dearer in place (more on screen) reads like a
  slow power state: the GPU time's lowering above native waits five reports
  instead of two, as long as the frame rate holds.
- A fresh session may spend its four counted moves in the first minute
  (raise, raise, trial, back); then it is bounded.
- A GPU shared with another heavy tab or app reads as a dearer scene: the
  tuner lowers on missed frames, and raises again once the failed scale is
  forgotten.
- A warm-up that outlasts 30 s (the counter-check's window) can still have
  a lowering "proven" by its end. Such a start is resumed without a further
  lowering and taken back up by the figures at a good moment (with GPU
  timing), or expires 30 days after the session that proved it.
- A load that is genuinely too heavy (but over 36 fps) misses frames for
  the 12 s opening before the first lowering, and once more for the
  counter-check, in its first session on a display: the next session
  resumes the proven start.
- An early canvas lowering in a context that never has a good moment is
  never counter-checked, so never proven or remembered (TAA's lever needs
  no good moment).
- After a lowering that gains nothing, a scene that turns genuinely too
  heavy is not lowered for until the cap clears (3 held reports, or 3
  minutes, doubling).
- A CPU-bound device whose GPU reads under 75% is never lowered for (missed
  frames lower only with the GPU busy), so its last resort never fires
  either; without GPU timing the frame rate alone lowers, and it fires.

## Advanced graphics

A panel beside the picture (0.1.23). It has forward rendering and its depth
prepass, a switch for each effect, and a button that flips every switch a few
times and reports what each costs.

- **The scene decides what is on.** After each load the worker sends the
  switches there are, as the scene has them. The page stores and sends only
  what somebody changed, so a new scene brings its own picture.
- **How things are drawn is fixed once the renderer runs.** The page decides
  before it starts the worker, and the switch loads the page again. `?forward`,
  `?visibility` and `?prepass` are for one visit.
- **Forward** has no TAA, no screen-space reflections, no contact shadows and
  no screen-space shadow mask. Those switches are not offered there, and
  `Drawing::settings` swaps TAA for MSAA 4×. Defaults of the app's own that
  aren't TAA stay.
- **A cost** is the median of three rounds, each with and without. What is
  smaller than the spread between rounds is reported as noise.
- **The total** is the median of every time the picture was measured as set, in
  turns with all the rest, and its range is beside it: the GPU changes its
  speed while that goes on ([GPU power states](#gpu-power-states)).

The worker:

```rust
let drawing = Drawing::of_worker();          // worker.js?forward&prepass. Elsewhere: Drawing::from_query(…)
drawing.settings(settings_config())          // wherever the app's SettingsConfig is used
builder.with_features(drawing.features(RendererFeatures::default()))

// after every scene load, before the app changes anything
let graphics = SceneGraphics::new(&renderer, &loaded.lights);
post_to_page(&GraphicsToPage::GraphicsOptions { values: graphics.options() });

// messages: GraphicsToWorker::from_js(&message). Keep the latest `Graphics`, and once the scene is on
// screen apply it instead of drawing a frame, as with `anti-alias`:
let error = graphics.apply(&mut renderer, &values).await.err();
post_to_page(&GraphicsToPage::GraphicsDone { id, error });
// `Measure`: measuring = Some(Measuring::new(id, settle, samples)), and after each frame:
if let Some(measured) = measuring.frame(frame_ms, cpu_ms) {
    post_to_page(&GraphicsToPage::Measured(measured));
    // and drop `measuring`
}
```

A preallocation measured for the visibility buffer doesn't fit the forward
path, which keeps its geometry another way: leave it at the default there.

A JS page:

```js
const how = drawing({ prefix, query: new URLSearchParams(location.search), forwardByDefault: true });
const worker = new Worker(`renderer/worker.js${drawingQuery(how)}`, { type: 'module' });
const graphics = createGraphics({ title, container, prefix, drawing: how, settings: () => settings, post: (m) => worker.postMessage(m) });
```

A Rust page: `Drawing::of_page(&store, true)` and
`GraphicsPanel::new(container, store, title, drawing, GraphicsHooks { post, freeze })`,
and `drawing.query()` in what starts the worker.

Then, on both (Rust: `handle_js`, `settings_row`, `is_measuring`):

- `graphics.started(…)` once `init` is posted. From then on, the Settings, the
  auto-tuner and the stats panel send to the worker through `graphics.post()`:
  the panel keeps track of what is drawn, and keeps them quiet while it
  measures.
- The worker's messages go to `graphics.message(msg)`; a stats report also to
  `graphics.stats(msg)`, and to the auto-tuner only when not
  `graphics.isMeasuring()`.
- `graphics.ready()` and `graphics.loading()` beside the Settings' own.
- `graphics.lost()` when the GPU is gone for good (`on_device_lost` in the
  worker). What was switched may be why, and would be sent again on every
  visit, so it is forgotten. It returns whether something was being tried: a
  game that remembers to start lighter next time then shouldn't.
- `graphics.settingsRow()` in the Settings' extra rows, and `graphics.rows()`
  in the stats panel's `gpu` group.
- A game that pauses for its Settings pauses while `graphics.isOpen()`, too.

An app's own switches (JS: `extraSwitches`): the worker adds them to
`graphics.options()` before it posts them, and reads them from the same
`graphics` message. The panel's look is `GRAPHICS_CSS`; any rule of the app's
wins over it.

## GPU power states

Measured on an M1 Max (Dreidel Derby, 1536x864 at 1x, 2026-12-04, with a
Metal System Trace): the same frozen title frame reads ~8 ms of GPU time in
one page load and ~11 ms in another (the stats: 7.97 and 8.08 ms vs 11.22
and 11.3). The trace shows why: in the fast loads the GPU ran in its
"Maximum" performance state 99% of the time (busy 7.67 ms a frame), in the
slow one in "Medium" 94% of the time (busy 10.09 ms), and every pass was
slower by the same factor (~1.32 busy, ~1.4 as the stats read it). macOS
drops the GPU to the slower state when frames finish early, and raises it
again when they run long. A paused play frame read 8.3 ms in three loads and
9.8–10.1 in three others; the first seconds after a load read light (7.9 ms)
before settling at 9.5–10.7 as the state stepped down.

**When it steps back up** (measured 2026-12-05, a slow-state load, the same
machine): an unchanged 1536x864 frame read 10.9–11.2 ms (~66% of the
16.7 ms budget) for about 7 s; macOS then stepped the GPU up on its own at
~11 s, before any trial, and the reading fell to 8.3 ms by 15 s (1.33× per
pixel). A second possible step at 130% canvas (11.9 → 10.0 ms) was
ambiguous. So here the slow state resolved with time alone, at ~66% busy
after ~10 s of sustained load; it did not need more load. The tuner
therefore makes no raise in the first 14 s of a scene (it was 8 s):
simulated with this behaviour, a slow-state load went from 3 moves and 140 s
to reach 135% (a trial spent at 8 s, then the settle wait pushing the raise
past the title) to 1–2 moves and 17–52 s, at the cost of a fast-state
load's first raise at 14 s instead of 8. The trials stay for a GPU that
only steps up under load.

What it means for a tuner that reads GPU time as headroom:

- **The same scene settled at different scales**: 110% canvas in a slow
  load, 140% in a fast one, both holding 60 fps. A slow state's figure
  looks like a dearer scene.
- **Resolution-independent work is ~1 ms of ~8** (shadow maps, culling,
  geometry). 0.1.8's "about 6 ms fixed of 9–10" compared readings from two
  states, as did an apparent 3–6 ms more for later nights (within one load,
  nights 1–8 cost 8.2–8.5 ms). The GPU time does grow slower than the
  pixel count, though: in the fast state the paused play frame read 8.4 ms
  at 100% and 11.9 at 145% (2.1× the pixels), the title 8.05 and 13.8.
  `RAISE_FIXED_SHARE` (0.4) stands for that, not for fixed work.
- **Headroom is relative to the state.** A reading under 75–80% of the
  budget is headroom in whatever state the GPU is in, and a faster state
  only adds more. A reading near the line in a slow state may not be a
  problem at all: with time, or under more load, the OS steps the GPU up
  rather than drop frames.

So 0.1.9's tuner takes the frame rate as the signal of trouble and the GPU
time as relative within a state: it lowers any lever on missed frames, and
on the GPU time alone only a canvas above native, as a probe that is undone
if the reading does not fall with the pixels; it compares a frame's reading
with the fastest it has seen of that frame (a jump of 1.25–1.6× is a slow
state); and where the figures allow no raise but the frame rate holds, it
tries one step and keeps it only if the GPU time it settles toward shows
headroom (within 80% in a menu, 75% in play), in whatever state the GPU is
in by then. Trials and every other move that answers no missed frame are
bounded (two trials per calibration, a failed scale remembered for 3
minutes and longer each time, a minute's pause, four such canvas moves in
any ten minutes), so a GPU that does not step up costs one step up and back.

Comparing GPU timings yourself: compare within one page load, or repeat
loads and compare like with like (a Metal trace says which state a frame
ran in: awsm-renderer's `docs/PROFILING-METAL.md`).

## The default resolution and the user's choice

- The default is the policy's (the pixel budget, the device class), worked
  out again on every resize, and never above native; the auto-tuner moves it
  from there.
- Settings marks it with the Auto button pressed, and the label says what
  it is: "Resolution — Auto · 140%" (the row's tooltip says what above 100%
  means). Moving the slider makes it the user's: stored (`res_scale`) with
  the canvas's native pixels at that moment (`res_pixels`), and no
  auto-tuner moves it ("Resolution — 140%"). Up to 100% it applies as it
  moves; above, only where it is let go (`change`), so a drag to 200% does
  not render every step on the way nor store a scale before it is seen to
  run.
- **The choice holds near the size it was made at:** while the canvas has at
  most `USER_SCALE_GROWTH` (1.25) times those pixels. A smaller canvas is
  cheaper, so it always holds. On a much bigger one (fullscreen, a larger
  screen, an embed opened full size) the choice no longer says what it costs:
  the default applies, or the choice if that is lower (never heavier than
  either), and Auto shows pressed. Back near its size, the choice returns.
  A choice above native holds only up to the current ceiling (150% chosen on
  a 1x display is 100% on a dense one).
- **Auto** (the `.settings-auto` button beside the slider, `aria-pressed`
  while automatic; `useAuto()` / `use_auto()`): a press, pressed or not,
  forgets the choice (both keys go), goes back to the default, and the
  auto-tuner tunes from scratch at once: TAA back at the mode's own scale,
  an unbounded first move, allowed to raise without waiting for a good
  moment (the user asked).
- A scale stored before 0.1.5 has no `res_pixels` and holds nowhere, so such
  a load starts from the default.

## Above native

0.1.6 had a separate, opt-in Supersampling row; 0.1.8 folds it into the
Resolution row, which the auto-tuner drives like everything else. On a
display whose pixels are big enough that even good anti-aliasing reads as
stepped (a 1x monitor: an object ~100 pixels across stair-steps at one
sample per screen pixel, whatever TAA does), the canvas renders **above**
native and the browser scales it down.

- **The range** is `min_scale ..= ceiling`: enough for `max_effective_dpr`
  (2) device pixels per CSS pixel, rounded down to the step, within
  `max_texture` on the longer side and `max_pixels` (16 million) in all,
  never below `max_scale` (a 1x 2560x1440 screen reaches 200%, a 1x 4K
  screen 135%): 200% at a ratio
  of 1, 160% at 1.25, 130% at 1.5, 100% at 2 and above (dense displays are
  unchanged). A touch device or a software GPU gets no room above native.
  The slider's maximum follows it (it changes with the display).
- **The default stays at most native** (the pixel budget's first guess, as
  before). Only a GPU measured to have the time gets more: the auto-tuner
  may go up to `tune_ceiling`, the ceiling held to the pixel budget too
  (`sqrt(pixel_budget / native pixels)`); a user's choice may go to the full
  ceiling.
- It costs about the scale squared in GPU time (Dreidel Derby on an M1 Max,
  1536x864: 100% 8.1 ms, 140% 11.4, 150% 12.6, 200% 22).
- A stored 0.1.6 `ss` amount becomes the user's scale (`res_scale`, with this
  canvas's `res_pixels`) once, and `ss` / `ss_amount` go; on a display with
  no room above native (2x and up) it is only dropped.

## TAA and the resolution setting

- The resolution slider keeps its meaning: the **output** canvas size. TAA
  presets scale the renderer's internal render size on top of it (TAA
  Quality at 80% shades 0.8 × 0.67 of the width; plain TAA at 140% shades
  1.4 of the width and the browser scales the result down).
- **Upscaling presets need a dense display.** On a desktop under
  `UPSCALE_MIN_DPR` (1.5) device pixels per CSS pixel the default is plain
  TAA even when the app's desktop default is a preset (`AaDefaults::pick_at`,
  JS `pickDefaultAt`): on a ~1x screen 67% is under one rendered pixel per
  CSS pixel, and the screen has a quarter of a dense one's pixels, so native
  TAA costs little more. A stored choice or `?aa=` is the user's and is kept.
- A canvas size change changes TAA's output size, which resets its history
  (one frame without anti-aliasing). Fine for a user's drag; an auto-tuner
  under TAA should move `AwsmRenderer::set_taa_render_scale` instead (sync,
  no compile, no history reset; step every few seconds at most, with
  hysteresis): the kit's auto-tuner does (`taa-scale`). `retune_target(mode)`
  says which lever applies.
- Switching between TAA presets needs no pipeline (`compiles: false`): no
  overlay. Switching into or out of TAA compiles once per direction; the
  renderer caches the pipelines afterwards.
- If TAA cannot run on a device, the renderer falls back to MSAA 4× once and
  says why: `aa-compile-done` carries `mode: "msaa"` and `taaFallback`; the
  panels disable the TAA entries (the stored choice is kept).

## Decisions

The spec left these to the kit; this is what it does and why.

- **Internal web crate**: yes, `awsm-renderer-kit-web`, so storage, URL,
  `postMessage` and the modal behaviour exist once for both crates.
- **Envelope**: `{type: "<kebab-case>", …camelCase}`, the C family's. The
  options message is `settings-options` rather than `options`, so it cannot
  collide with an app's generic message names.
- **The GPU probe runs before `init`** and travels inside
  `settings-options`, so the page knows a software GPU before it picks the
  first size and mode (the software default, Off, could not apply otherwise).
  `gpu-info` remains for apps that probe later.
- **Stats are computed and formatted in the worker**, including the frame
  budget, the display group (from the page's raw frame gaps) and the page
  group (from the page's raw work times): every number and string comes
  from one Rust implementation, and the JS is a view.
- **The C family's app section is built in the render worker** from the
  bridge block, not on the page as the spec sketched: the worker already
  maps the block, this keeps every figure in Rust (no EMA or windowing in
  JS), and it lets the app join the frame budget. The page-side section hook
  still exists (`appSections` / `StatsHooks::app_sections`) for sources only
  the page sees; those don't join the budget.
- **Rows carry the whole display string** (`"1.23 ms / frame"`), no separate
  `unit`: the view splits numbers from units with the rule every project
  used (`format::value_pieces`, `/<?\d[\d.]*%?/`).
- **Windows** are the v2 model (the worker windows presented frames, about
  one second; intervals over 250 ms are pauses) plus the C/v1 trust rule
  (a window counts only if it lasted 200–3000 ms of wall time) and the
  60-frame warm-up after `ready`.
- **Compile overlay line**: the mode's label (`TAA Quality (67%)`) instead
  of `MSAA 4× on · SMAA off`, which no longer describes seven modes. Mode
  descriptions are tooltips (`title`), so the modal looks as before.
- **Inline z-index** on the notice (25) and the compile overlay (30), as the
  Rust v1 code had, so the overlays stack right without app CSS.
- **`?aa=` that names no offered mode** is ignored with a log line.
- **Coarse-pointer defaults** are unchanged (Off at 60%); software GPU is
  Off at 50%; desktop is TAA native.
- **One Resolution row** (0.1.8): above native is the same lever as below
  it, so it is one slider and one Auto, and the auto-tuner moves the whole
  range. The default stays at most native; only measured GPU time buys more.
  `max_effective_dpr` (2: what a dense display has) is the ceiling's
  measure, the twin of `min_effective_dpr`, rather than a fixed 200%.
- **The auto-tuner lives in the kit** with its policy in the core (pure,
  fixture-tested in both twins) and thin page adapters; the app keeps its
  hooks (`mayRaise`, `onAdvice`, `onStruggling`, the log). It raises by the
  predicted cost, not by a low reading, and remembers what failed, so it
  settles instead of oscillating between a title screen and play.
- **The frame rate is the signal of trouble, the GPU time a relative one**
  (0.1.9, [GPU power states](#gpu-power-states)): no tuner can tell a slow
  power state (or a GPU that holds itself busy) from a dearer scene by the
  GPU time alone, so it is trusted within a frame (the fastest reading of
  the same frame), checked by a bounded one-step trial, and allowed to lower
  only the luxury above native, as a probe; never by a guessed state
  factor.
- **Contexts are two, menu and play** (0.1.9), not app-named strings: the
  kit has to know which one the scale is for. `mayRaise` alone keeps
  0.1.8's meaning, so no existing game changes; a game can split "good
  moment" from "what is on screen" with the optional context.
- **Safer defaults for an app that wires nothing** (0.1.9): no `mayRaise`
  means a moment without input rather than any moment, and the kit's own
  banner speaks when the app has no struggling or advice hook.
- **The density rule for the AA default** moved from Dreidel Derby into
  `AaDefaults::pick_at`, so every app with an upscaling default gets it.

## Working on the kit

```sh
scripts/check.sh                       # fmt, cargo test, node tests, the generated fixture, clippy (wasm + native), wasm check per feature set
node --test js/test/*.test.mjs         # the JS twins against fixtures/resolution.json and fixtures/tune.json
node fixtures/gen-tune.mjs [--check]   # the auto-tuner's generated cases (a model GPU; DEBUG=1 prints each case's moves)
scripts/ui-harness.sh <out-dir> [port] # the Rust panels on a page with fake data (examples/ui-harness)
```

The harness page has `harness.banner('slow' | 'struggling')` (the Rust
banner; `sessionStorage.clear()` to see it again) and `harness.tune(gpuMs,
fps, mayRaise)` (a report for the Rust panel's auto-tuner, which has no
hooks); everything the panels do is in `window.__harness`.

Changing the policy: change the Rust, regenerate or extend
`fixtures/resolution.json` (or `fixtures/tune.json` for the auto-tuner:
hand-made cases first, then `node fixtures/gen-tune.mjs`, whose cases state
their intent and fail the generator if the policy breaks it), mirror the
change in `js/settings.js` / `js/tune.js`, run both test suites, then bump
the version and the CHANGELOG.
