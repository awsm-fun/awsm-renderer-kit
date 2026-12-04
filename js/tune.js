// tune.js — the resolution auto-tuner: the JS twin of the
// awsm-renderer-settings crate's `TunePolicy` (crates/settings/src/tune.rs,
// whose docs say why each rule is there), and `Tuner`, which runs it on the
// page's Settings (settings.js).
//
// What it is for: at least 60 fps with headroom, then the sharpest picture
// that fits. It follows the GPU from the stats reports (`stats.lastReport()`
// or the `stats` message, about once a second):
//
//   budget  one refresh, two on a display of 110 Hz or more; a refresh slower
//           than 60 Hz is never believed (a slow GPU holds the page's own
//           frames back too, so a phone at 25 fps measures 25 Hz)
//   lower   after two reports over 92% of the budget, to 80% of it
//   raise   when the cost at the raised scale, predicted with a fixed share of
//           the frame that does not depend on the pixels (learned from the
//           reports either side of a canvas move, else 40%), stays within 80%; only for a gain worth
//           a canvas resize (~10%), only on a settled reading (the stats
//           smooth the GPU time: right after a resize it lags), only at a good moment (`mayRaise`: between
//           rounds, a title screen, the Settings open), and never back to a
//           scale that went over budget (until a resize, a mode change or
//           Auto), so it cannot oscillate
//   levers  under TAA: a canvas above native comes down to native first, then
//           TAA's internal render scale (the mode's own down to 50%: a
//           `taa-scale` message to the render worker, no compile, no history
//           reset), then the canvas below native; raising reverses that.
//           Without TAA the canvas is the only lever
//
// The first move after start (and after Auto, or a mode change) goes
// straight to where the figures point; later ones move at most 15%. Nothing
// is raised for 8 s after the scene is on screen (its first seconds read
// light), and a raise whose first settled reading is over 86% of the budget
// is taken back. A
// resolution the user chose is never moved: `onAdvice` hears if it looks
// well off, once per choice. Every lever at its floor and still too slow for
// 8 reports: `onStruggling`, once (an app's last resort, such as lighter
// graphics).
//
//   import { Tuner } from './kit/tune.js';
//   const tuner = new Tuner({ settings, post: (msg) => worker.postMessage(msg) });
//   tuner.ready();                       // the scene is on screen
//   tuner.report(statsMessage, mayRaise); // each stats report
//
// The render worker applies `{ type: 'taa-scale', scale }` with the crate's
// `apply_taa_scale` (it is one of the kit's `SettingsToWorker` messages).
// fixtures/tune.json holds sequences both twins are tested against.

export const FAST_DISPLAY_MS = 9.1;
export const SLOWEST_REFRESH_MS = 1000 / 60;
export const GPU_OVER = 0.92;
export const GPU_AIM = 0.8;
export const GPU_UNDER = 0.62;
export const NO_TIMING_FPS_SHARE = 0.85;
export const NO_TIMING_FACTOR = 0.9;
export const TUNE_MAX_STEP = 0.15;
export const TUNE_GAP_MS = 3000;
export const TUNE_WARMUP_MS = 2500;
export const RAISE_WARMUP_MS = 8000; // the scene's first seconds read light
export const RAISE_CHECK = 0.86; // a raise whose first settled reading is over this is taken back
export const TAA_MIN_SCALE = 0.5;
export const RAISE_FIXED_SHARE = 0.4;
export const RAISE_MIN_GAIN = 0.1;
export const SETTLE_SHARE = 0.02;
export const LEARN_WINDOW_MS = 30_000;
export const LEARN_MIN_SPREAD = 0.1;
export const LEARN_MAX_SHARE = 0.6;
export const ADVICE_REPORTS = 3;
export const ADVICE_GAP = 0.15;
export const STRUGGLE_REPORTS = 8;
export const STRUGGLE_FPS_SHARE = 0.8;
export const STRUGGLE_FPS_SHARE_TIMED = 0.92;

// The frame budget (ms) for a measured refresh period (null: not yet).
export function frameBudget(refreshMs) {
  let refresh = Number.isFinite(refreshMs) && refreshMs > 0 ? refreshMs : SLOWEST_REFRESH_MS;
  refresh = Math.min(refresh, SLOWEST_REFRESH_MS);
  return refresh < FAST_DISPLAY_MS ? refresh * 2 : refresh;
}

// Rounded down to the step (float error forgiven).
function onGrid(scale, step) {
  const steps = Math.max(Math.round(1 / step), 1);
  return Math.floor(scale * steps + 1e-9) / steps;
}

const has = (value) => value !== null && value !== undefined;

// The policy, pure and clock-free (`now` is passed in): the twin of the
// crate's TunePolicy. `view` is Settings.tuneView(); `summary` a stats
// report's { gpuMs, fps, refreshMs }. report() returns { canvas, taa,
// advice, struggling } (each null when there is nothing to do).
export class TunePolicy {
  #readyAt = null;
  #tunedAt = 0;
  #overCount = 0;
  #taaScale = null; // the render scale asked of the worker; null: the mode's
  #calibrated = false;
  #raiseNow = false;
  #checking = false; // a raise awaits its check (RAISE_CHECK)
  #lastGpu = null; // the report before's GPU time (settled readings)
  #failedCanvas = null;
  #failedTaa = null;
  #movedAt = null; // the measurement at the last canvas move
  #pair = null; // [before, after] a canvas move
  #struggleCount = 0;
  #struggled = false;
  #advice = null; // { kind, count }
  #advised = false;

  ready(now) {
    this.#readyAt ??= now;
  }

  taaScale() {
    return this.#taaScale;
  }

  restart(now) {
    this.#struggleCount = 0;
    this.#overCount = 0;
    this.#advice = null;
    this.#lastGpu = null;
    this.#tunedAt = now;
  }

  resized(now) {
    this.#advised = false;
    this.#failedCanvas = null;
    this.#failedTaa = null;
    this.restart(now);
  }

  userChose(now) {
    this.#advised = false;
    this.restart(now);
  }

  modeChanged(now) {
    this.#taaScale = null;
    this.#calibrated = false;
    this.#checking = false;
    this.#advised = false;
    this.#failedCanvas = null;
    this.#failedTaa = null;
    this.#movedAt = null;
    this.#pair = null;
    this.restart(now);
  }

  // Returns whether the TAA render scale was the tuner's (post the mode's).
  recalibrate(now) {
    const hadTaa = this.#taaScale !== null;
    this.modeChanged(now);
    this.#raiseNow = true;
    return hadTaa;
  }

  report(now, summary, view, mayRaise) {
    const out = { canvas: null, taa: null, advice: null, struggling: null };
    if (this.#readyAt === null) return out;
    if (now - this.#readyAt < TUNE_WARMUP_MS) return out;
    const gpu = has(summary.gpuMs) ? summary.gpuMs : null;
    // Settled: within SETTLE_SHARE of the report before (the stats smooth
    // the GPU time; right after a resize it still carries the old cost).
    // The same GPU time to the bit is no new measurement: the stats keep the
    // last one through windows without a GPU sample (after a resize).
    const stale = gpu !== null && gpu === this.#lastGpu;
    const settled = gpu !== null && this.#lastGpu !== null && !stale && Math.abs(gpu - this.#lastGpu) <= SETTLE_SHARE * gpu;
    this.#lastGpu = gpu;
    if (now - this.#tunedAt < TUNE_GAP_MS || stale) return out;
    const fps = has(summary.fps) ? summary.fps : null;
    const budget = frameBudget(summary.refreshMs);
    const taa = has(view.taaScale) ? (this.#taaScale ?? view.taaScale) : null;
    out.struggling = this.#judgeStruggle(gpu, fps, budget, view, taa);
    if (view.user) {
      out.advice = this.#advise(gpu, fps, budget, view, mayRaise);
      return out;
    }
    const sample =
      gpu === null || !settled ? null : { at: now, pixels: view.nativePixels * view.scale * view.scale, taa, quiet: Boolean(mayRaise), ms: gpu };
    this.#learn(sample);
    const raise = mayRaise || this.#raiseNow;
    this.#raiseNow = false;
    let lower = null;
    if (gpu === null) {
      const over = fps !== null && fps < (1000 / budget) * NO_TIMING_FPS_SHARE;
      this.#overCount = over ? this.#overCount + 1 : 0;
      if (this.#overCount >= 2) lower = NO_TIMING_FACTOR;
    } else {
      this.#overCount = gpu > budget * GPU_OVER ? this.#overCount + 1 : 0;
      if (this.#overCount >= 2) lower = Math.sqrt((budget * GPU_AIM) / gpu);
    }
    // The first settled reading after a raise checks it.
    if (this.#checking && (lower !== null || settled)) {
      this.#checking = false;
      if (lower === null && gpu > budget * RAISE_CHECK) lower = Math.sqrt((budget * GPU_AIM) / gpu);
    }
    const warm = now - this.#readyAt >= RAISE_WARMUP_MS;
    if (lower !== null) {
      this.#overCount = 0;
      this.#lower(lower, now, view, taa, out);
    } else if (gpu !== null && raise && settled && warm) {
      this.#raise(gpu, budget, now, view, taa, out);
      this.#checking = out.canvas !== null || out.taa !== null;
    }
    if (out.canvas !== null) this.#movedAt = sample;
    return out;
  }

  // ── private ──

  #stepped(current, next, step) {
    if (this.#calibrated) next = Math.min(Math.max(next, current - TUNE_MAX_STEP), current + TUNE_MAX_STEP);
    return onGrid(next, step);
  }

  #moveCanvas(scale, now, out) {
    out.canvas = scale;
    this.#calibrated = true;
    this.#tunedAt = now;
  }

  #moveTaa(scale, now, out) {
    this.#taaScale = scale;
    out.taa = scale;
    this.#calibrated = true;
    this.#tunedAt = now;
  }

  #lower(factor, now, view, taa, out) {
    const scale = view.scale;
    if (has(view.taaScale) && taa !== null) {
      // A canvas above native comes back down to native first.
      if (scale > 1 + 1e-3) {
        const target = Math.max(this.#stepped(scale, scale * factor, view.step), 1);
        if (scale - target >= 0.01) {
          this.#failedCanvas = this.#failedCanvas === null ? scale : Math.min(this.#failedCanvas, scale);
          this.#moveCanvas(target, now, out);
          return;
        }
      }
      // Then TAA's own render scale, down to its floor.
      if (taa > TAA_MIN_SCALE + 1e-3) {
        const target = Math.min(Math.max(this.#stepped(taa, taa * factor, view.step), TAA_MIN_SCALE), view.taaScale);
        if (taa - target >= 0.01) {
          this.#failedTaa = this.#failedTaa === null ? taa : Math.min(this.#failedTaa, taa);
          this.#moveTaa(target, now, out);
          return;
        }
      }
      // TAA already at its floor: the canvas, below native.
    }
    const target = Math.min(Math.max(this.#stepped(scale, scale * factor, view.step), view.minScale), view.tuneCeiling);
    if (scale - target >= 0.01) {
      this.#failedCanvas = this.#failedCanvas === null ? scale : Math.min(this.#failedCanvas, scale);
      this.#moveCanvas(target, now, out);
    }
  }

  #raiseTo(current, gpu, aim, share, step) {
    const room = Math.max((aim / gpu - share) / (1 - share), 0);
    return this.#stepped(current, current * Math.sqrt(room), step);
  }

  #raise(gpu, budget, now, view, taa, out) {
    const aim = budget * GPU_AIM;
    if (!(gpu > 0 && gpu < aim)) return;
    if (has(view.taaScale) && taa !== null && taa < view.taaScale - 1e-3) {
      // TAA's own lever first, back toward the mode's scale; the canvas only
      // with it back.
      let target = Math.min(this.#raiseTo(taa, gpu, aim, RAISE_FIXED_SHARE, view.step), view.taaScale);
      if (this.#failedTaa !== null) target = Math.min(target, onGrid(this.#failedTaa - view.step * 0.5, view.step));
      if (target - taa >= 0.01) this.#moveTaa(target, now, out);
      return;
    }
    const scale = view.scale;
    let target = Math.min(this.#raiseTo(scale, gpu, aim, this.#fixedShare(gpu, now, taa), view.step), view.tuneCeiling);
    if (this.#failedCanvas !== null) target = Math.min(target, onGrid(this.#failedCanvas - view.step * 0.5, view.step));
    const gain = Math.min(scale * RAISE_MIN_GAIN, 2 * view.step);
    if (target - scale >= gain - 1e-9) this.#moveCanvas(target, now, out);
  }

  // The first settled measurement after a canvas move, with the (settled)
  // one at the move: the pair #fixedShare reads, if only the pixels changed,
  // and not too long after.
  #learn(sample) {
    const before = this.#movedAt;
    if (!before || !sample) return;
    this.#movedAt = null;
    const spread = Math.abs(sample.pixels - before.pixels);
    if (sample.at - before.at <= LEARN_WINDOW_MS && before.taa === sample.taa && before.quiet === sample.quiet && spread >= LEARN_MIN_SPREAD * Math.max(sample.pixels, before.pixels)) {
      this.#pair = [before, sample];
    }
  }

  #fixedShare(gpu, now, taa) {
    if (this.#pair) {
      const [a, b] = this.#pair;
      const perPixel = (b.ms - a.ms) / (b.pixels - a.pixels);
      if (b.taa === taa && now - b.at <= LEARN_WINDOW_MS && Number.isFinite(perPixel) && perPixel > 0) {
        const fixed = b.ms - perPixel * b.pixels;
        return Math.min(Math.max(fixed / gpu, 0), LEARN_MAX_SHARE);
      }
    }
    return RAISE_FIXED_SHARE;
  }

  #judgeStruggle(gpu, fps, budget, view, taa) {
    if (this.#struggled) return null;
    const atFloor = view.scale <= view.minScale + 1e-3 && (taa === null || taa <= TAA_MIN_SCALE + 1e-3);
    const target = 1000 / budget;
    let missing = false;
    if (fps !== null) {
      missing = gpu === null ? fps < target * STRUGGLE_FPS_SHARE : gpu > budget && fps < target * STRUGGLE_FPS_SHARE_TIMED;
    }
    this.#struggleCount = atFloor && missing ? this.#struggleCount + 1 : 0;
    if (this.#struggleCount < STRUGGLE_REPORTS) return null;
    this.#struggled = true;
    return { gpuMs: gpu, fps, budget };
  }

  #advise(gpu, fps, budget, view, mayRaise) {
    if (this.#advised) return null;
    const scale = view.scale;
    let kind = null;
    let factor = 1;
    if (gpu !== null) {
      factor = Math.sqrt((budget * GPU_AIM) / gpu);
      if (gpu > budget * GPU_OVER) kind = 'slow';
      else if (mayRaise && gpu < budget * GPU_UNDER && Math.min(scale * factor, view.ceiling) >= scale + ADVICE_GAP) {
        kind = 'sharper';
      }
    } else if (fps !== null && fps < (1000 / budget) * NO_TIMING_FPS_SHARE) {
      kind = 'slow';
      factor = NO_TIMING_FPS_SHARE;
    }
    if (kind === null) {
      this.#advice = null;
      return null;
    }
    const count = this.#advice?.kind === kind ? this.#advice.count + 1 : 1;
    this.#advice = { kind, count };
    if (count < ADVICE_REPORTS) return null;
    this.#advised = true;
    const suggested = Math.min(Math.max(onGrid(scale * factor, view.step), view.minScale), view.ceiling);
    return { kind, scale, suggested };
  }
}

const pct = (scale) => Math.round(scale * 100);

// The auto-tuner on the page's Settings (settings.js). It attaches itself:
// the Settings tell it about window resizes, slider moves, mode changes and
// the Auto button (which re-tunes from scratch at once).
//
//   settings      the kit's Settings
//   post          sends a message to the render worker ({ type: 'taa-scale', scale })
//   log           a line for the console (default: console.info with [tune])
//   onAdvice      ({ kind: 'slow' | 'sharper', scale, suggested }): a user's
//                 resolution looks well off; offer settings.useAuto(). Once
//                 per choice.
//   onStruggling  ({ gpuMs, fps, budget }): still too slow with every lever
//                 at its floor. Once.
export class Tuner {
  #settings;
  #post;
  #log;
  #onAdvice;
  #onStruggling;
  #now;
  #policy = new TunePolicy();

  constructor({
    settings,
    post,
    log = (line) => console.info(`[tune] ${line}`),
    onAdvice = () => {},
    onStruggling = () => {},
    now = () => performance.now(),
  }) {
    this.#settings = settings;
    this.#post = post;
    this.#log = log;
    this.#onAdvice = onAdvice;
    this.#onStruggling = onStruggling;
    this.#now = now;
    settings.attachTuner(this);
    globalThis.document?.addEventListener('visibilitychange', () => this.#policy.restart(this.#now()));
  }

  // The scene is on screen (again after every reload; the first counts).
  ready() {
    this.#policy.ready(this.#now());
  }

  // A stats report (the whole `stats` message, or `stats.lastReport()`).
  // `mayRaise`: a good moment for a canvas resize (between rounds, a menu;
  // default true, for an app without such moments). The Settings being open
  // counts as one.
  report(report, mayRaise = true) {
    const summary = report?.summary;
    if (report?.status || !summary) return; // starting… / warming up…
    if (globalThis.document?.hidden) return;
    const may = mayRaise || this.#settings.isOpen();
    const out = this.#policy.report(this.#now(), summary, this.#settings.tuneView(), may);
    this.#apply(out);
  }

  // From the Settings (and for an app that needs them itself).
  resized() {
    this.#policy.resized(this.#now());
  }

  userChose() {
    this.#policy.userChose(this.#now());
  }

  modeChanged() {
    this.#policy.modeChanged(this.#now());
    // The worker builds the new mode at its own render scale.
    this.#settings.clearAutoScale();
  }

  // The Auto button (Settings.useAuto() has gone back to the default).
  recalibrate() {
    const resetTaa = this.#policy.recalibrate(this.#now());
    this.#settings.clearAutoScale();
    const own = this.#settings.tuneView().taaScale;
    if (resetTaa && own !== null) this.#post({ type: 'taa-scale', scale: own });
    this.#log('Auto: tuning from scratch');
  }

  #apply(out) {
    if (out.canvas !== null) {
      const applied = this.#settings.setAutoScale(out.canvas);
      if (applied !== null) this.#log(`auto-tune: resolution ${pct(applied)}%`);
    }
    if (out.taa !== null) {
      this.#post({ type: 'taa-scale', scale: out.taa });
      this.#log(`auto-tune: TAA render scale ${pct(out.taa)}%`);
    }
    if (out.advice) {
      const { kind, scale, suggested } = out.advice;
      this.#log(
        `advice: the chosen resolution ${pct(scale)}% looks ${kind === 'slow' ? 'too heavy' : 'low'} (about ${pct(suggested)}% fits)`,
      );
      this.#onAdvice(out.advice);
    }
    if (out.struggling) {
      const { gpuMs, fps, budget } = out.struggling;
      this.#log(
        `struggling: every lever at its floor, still over budget (GPU ${gpuMs === null ? 'n/a' : `${gpuMs.toFixed(1)} ms`}, ` +
          `${fps === null ? 'n/a' : fps.toFixed(0)} fps, budget ${budget.toFixed(1)} ms)`,
      );
      this.#onStruggling(out.struggling);
    }
  }
}
