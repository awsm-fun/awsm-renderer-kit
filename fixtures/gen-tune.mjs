// gen-tune.mjs — writes the 0.1.9 cases of fixtures/tune.json: the JS twin
// (js/tune.js TunePolicy) run against a model of the GPU, its outcomes
// recorded as each step's `expect`. The crate's test then holds the Rust
// twin to the same steps. Cases written here carry `"source": "gen-tune.mjs"`
// and are replaced on each run; the hand-made ones before them are kept.
//
//   node fixtures/gen-tune.mjs          # rewrite fixtures/tune.json
//   node fixtures/gen-tune.mjs --check  # exit 1 if it would change
//
// Each case also states what it is for (`want`), checked here, so a policy
// change that breaks the intent fails before it reaches the fixture.
//
// The model: Dreidel Derby on an M1 Max, 1536x864 at 1x (2026-12-04), in the
// GPU's fast ("Maximum") power state: play 8.4 ms at 100%, 11.9 at 145%; the
// title (depth of field) 8.05 / 13.8; affine in the canvas pixels, and in
// TAA's render scale squared. In the slow ("Medium") state every pass is 1.4×
// (a Metal trace: 7.67 vs 10.09 ms busy, the same frame; the stats read 8.0 vs
// 11.3). macOS steps the GPU up when frames run long: here, over 75% busy (a
// model; measured 2026-12-05 it also stepped up with time alone, at ~66% busy
// after ~10 s: the review's harness covers that).
// The stats smooth the GPU time (EMA 0.35 a ~1 s window); the frame rate is
// 60 while the GPU fits the frame.
import { readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import assert from 'node:assert/strict';

import { TunePolicy, frameBudget } from '../js/tune.js';

const FILE = fileURLToPath(new URL('./tune.json', import.meta.url));
const SOURCE = 'gen-tune.mjs';

const DD_NATIVE = 1536 * 864;
const DD = { play: { a: 5.23, b: 2.39 }, menu: { a: 2.84, b: 3.93 } }; // ms, ms per megapixel
const SLOW = 1.4;
const STEP_UP = 0.75;

const round = (x) => Math.round(x * 1e4) / 1e4;

const ddView = (scale = 1) => ({
  scale,
  minScale: 0.5,
  step: 0.05,
  tuneCeiling: 2,
  ceiling: 2,
  user: false,
  taaScale: 1,
  nativePixels: DD_NATIVE,
});

// A GPU in a power state. `model[context]` = { a, b }: ms = a + b × MP × taa².
class Gpu {
  constructor({ model, state = 'max', stepUp = STEP_UP, budget = 1000 / 60 }) {
    Object.assign(this, { model, state, stepUp, budget });
  }

  cost(context, pixels, taa, scene = 1) {
    const { a, b } = this.model[context];
    const fast = (a + (b * pixels * taa * taa) / 1e6) * scene;
    return this.state === 'max' ? fast : fast * SLOW;
  }

  // The OS's call after a window of frames at `ms`.
  settle(ms) {
    if (this.state === 'medium' && this.stepUp !== null && ms > this.budget * this.stepUp) this.state = 'max';
  }
}

// One case: a policy, its view, and the steps it was given.
function makeCase(name, view, want, script) {
  const policy = new TunePolicy();
  const state = { ...view };
  const steps = [];
  const outs = [];
  let pendingPatch = null;
  const api = {
    view: state,
    policy,
    taa: () => policy.taaScale() ?? state.taaScale ?? 1,
    ready(now) {
      policy.ready(now);
      steps.push({ do: 'ready', now });
    },
    resized(now) {
      policy.resized(now);
      steps.push({ do: 'resized', now });
    },
    // The page visible again (or a mode's pipelines compiled).
    restart(now) {
      policy.restart(now);
      steps.push({ do: 'restart', now });
    },
    // Whether an adapter may remember the levers now, recorded.
    startProven() {
      const proven = policy.startProven();
      steps.push({ do: 'startProven', expect: proven });
      return proven;
    },
    resumeTaa(scale) {
      policy.resumeTaa(scale);
      steps.push({ do: 'resumeTaa', scale });
    },
    seedPlayRatio(ratio) {
      policy.seedPlayRatio(ratio);
      steps.push({ do: 'seedPlayRatio', ratio });
    },
    // The ratio the policy has learned (for an adapter to keep), recorded.
    playRatio() {
      const ratio = policy.playRatio();
      steps.push({ do: 'playRatio', expect: ratio === null ? null : Math.round(ratio * 1e6) / 1e6 });
      return ratio;
    },
    userChose(now, patch = null) {
      policy.userChose(now);
      Object.assign(state, patch ?? {});
      steps.push({ do: 'userChose', now });
      if (patch) pendingPatch = patch;
    },
    costChanged(now, patch = null) {
      const resetTaa = policy.costChanged(now);
      Object.assign(state, patch ?? {});
      steps.push({ do: 'costChanged', now, ...(patch ? { view: patch } : {}), resetTaa });
    },
    report(now, summary, { mayRaise = false, context = null } = {}) {
      const s = {
        gpuMs: summary.gpuMs === null || summary.gpuMs === undefined ? null : round(summary.gpuMs),
        fps: summary.fps === null || summary.fps === undefined ? null : round(summary.fps),
        refreshMs: summary.refreshMs ?? 16.68,
      };
      const out = policy.report(now, s, state, mayRaise, context);
      const step = { do: 'report', now, summary: s };
      if (pendingPatch) {
        step.view = pendingPatch;
        pendingPatch = null;
      }
      if (mayRaise) step.mayRaise = true;
      if (context) step.context = context;
      const expect = {};
      if (out.canvas !== null) expect.canvas = out.canvas;
      if (out.taa !== null) expect.taa = out.taa;
      if (out.advice) expect.advice = { kind: out.advice.kind, suggested: out.advice.suggested };
      if (out.struggling) expect.struggling = true;
      if (Object.keys(expect).length) step.expect = expect;
      steps.push(step);
      outs.push({ now, scale: state.scale, ...out, gpuMs: s.gpuMs, fps: s.fps, context: context ?? (mayRaise ? 'menu' : 'play') });
      if (out.canvas !== null) state.scale = out.canvas;
      return out;
    },
    // Reports every `every` ms from `from` to `to` (inclusive) off a model
    // GPU: what each window costs, the smoothed reading, the frame rate.
    run(gpu, { from, to, every = 1000, context = 'menu', mayRaise = context === 'menu', named = false, scene = () => 1, fps = null, refreshMs = 16.68 }) {
      for (let now = from; now <= to; now += every) {
        const pixels = state.nativePixels * state.scale * state.scale;
        const ms = gpu.cost(context, pixels, api.taa(), scene(now));
        gpu.ema = gpu.ema === undefined ? ms : gpu.ema + 0.35 * (ms - gpu.ema);
        gpu.n = (gpu.n ?? 0) + 1;
        const reading = gpu.ema * (gpu.n % 2 ? 1.003 : 0.997);
        const budget = frameBudget(refreshMs);
        const rate = fps ?? (ms <= budget * 0.97 ? 60 : Math.min(60, 1000 / (ms * 1.03)));
        api.report(now, { gpuMs: reading, fps: rate, refreshMs }, { mayRaise, context: named ? context : null });
        gpu.settle(ms);
      }
    },
    // Two reports 500 ms apart, the same frame (a settled reading).
    steady(now, gpuMs, options = {}) {
      api.report(now - 500, { gpuMs: gpuMs * 1.007, fps: 60, ...options.summary }, options);
      return api.report(now, { gpuMs, fps: 60, ...options.summary }, options);
    },
  };
  script(api);
  const result = { name, view, steps, source: SOURCE };
  if (process.env.DEBUG) {
    console.log(`\n## ${name}`);
    for (const o of outs) {
      const what = [o.canvas !== null ? `canvas ${o.canvas}` : '', o.taa !== null ? `taa ${o.taa}` : '', o.struggling ? 'STRUGGLING' : '']
        .filter(Boolean)
        .join(' ');
      if (what || process.env.DEBUG === 'all') console.log(`  ${o.now} ${o.context} scale ${o.scale} gpu ${o.gpuMs} fps ${o.fps} → ${what}`);
    }
  }
  try {
    want(outs, state);
  } catch (error) {
    error.message = `${name}: ${error.message}`;
    throw error;
  }
  return result;
}

const moves = (outs) => outs.filter((o) => o.canvas !== null).map((o) => o.canvas);
const last = (outs) => outs.at(-1);

const cases = [];

// ── GPU power states ────────────────────────────────────────────────────────

cases.push(
  makeCase(
    'GPU power states: a load whose GPU sits in the slow state (the title at 100% reads 11.3 ms, 68%) still goes above native: no raise fits by the figures, a trial one step up does, the GPU steps up under it, and raises by the figures follow',
    ddView(),
    (outs, view) => {
      assert.equal(moves(outs)[0], 1.1, 'a trial step first');
      assert.ok(view.scale >= 1.35 - 1e-9, `reached ${view.scale}`);
    },
    (c) => {
      const gpu = new Gpu({ model: DD, state: 'medium' });
      c.ready(0);
      c.run(gpu, { from: 3000, to: 60_000 });
    },
  ),
);

cases.push(
  makeCase(
    "GPU power states: the same load in the fast state (8.05 ms at 100%) raises straight to 135% (74%); no trial while play's cost is unknown and the reading is over 70%; once the menu has been alone for two minutes, one trial past the aim, judged on where the GPU time is heading (83%), goes back; then no move for five minutes",
    ddView(),
    (outs, view) => {
      assert.deepEqual(moves(outs), [1.35, 1.45, 1.35], `moves ${moves(outs)}`);
      assert.ok(outs.find((o) => o.canvas === 1.45).now >= 120_000, 'not before the menu is alone');
      assert.equal(view.scale, 1.35);
    },
    (c) => {
      const gpu = new Gpu({ model: DD });
      c.ready(0);
      c.run(gpu, { from: 3000, to: 330_000 });
    },
  ),
);

cases.push(
  makeCase(
    'GPU power states: a flip to the slow state mid-play at 135% (11.0 ms → 15.4, 92%) with the frame rate held lowers nothing while the GPU steps back up; held there for five reports, it lowers',
    ddView(1.35),
    (outs, view) => {
      const first = outs.findIndex((o) => o.canvas !== null);
      assert.ok(first >= 0 && outs[first].now >= 40_000, `no lowering in the brief flip (${outs[first]?.now})`);
      // Over 88% five reports in a row before it lowered.
      const heavy = outs.slice(0, first + 1).reverse().findIndex((o) => !(o.gpuMs > (1000 / 60) * 0.88));
      assert.ok(heavy >= 5, `heavy reports before lowering: ${heavy}`);
      assert.ok(view.scale < 1.35 && view.scale >= 1, `${view.scale}`);
    },
    (c) => {
      const gpu = new Gpu({ model: DD, stepUp: null });
      c.ready(0);
      c.run(gpu, { from: 3000, to: 12_000, context: 'play' });
      // The OS steps the GPU down for a few seconds, then back up.
      gpu.state = 'medium';
      c.run(gpu, { from: 13_000, to: 17_000, context: 'play' });
      gpu.state = 'max';
      c.run(gpu, { from: 18_000, to: 34_000, context: 'play' });
      // Down again, and it stays there.
      gpu.state = 'medium';
      c.run(gpu, { from: 35_000, to: 50_000, context: 'play' });
    },
  ),
);

cases.push(
  makeCase(
    'GPU power states: a failed trial backs off; with a slow state seen (the frame read 8.0 ms before, now 11.6) a second trial may follow once the failed scale is forgotten, and after two failures none',
    { ...ddView(), nativePixels: 1327104 },
    (outs) => {
      assert.deepEqual(moves(outs), [1.1, 1, 1.1, 1], `moves ${moves(outs)}`);
    },
    (c) => {
      c.ready(-12_000);
      // A menu, not a good moment (the app said so): the frame's fastest.
      for (const now of [3000, 3500]) c.report(now, { gpuMs: now === 3000 ? 8.05 : 8.0, fps: 60 }, { context: 'menu' });
      // A minute later, at a good moment: the same frame at 11.6 (70%), a
      // slow state. No raise fits; a trial does.
      let now = 70_000;
      const at = (gpuMs) => {
        c.report(now, { gpuMs: gpuMs * (now % 1000 ? 0.997 : 1.003), fps: 60 }, { mayRaise: true });
        now += 1000;
      };
      at(11.6);
      at(11.6);
      // The trial's scale reads 81.5%: back.
      while (now < 80_000) at(c.view.scale > 1 ? 13.6 : 11.6);
      // Held at 100% (11.6, still the slow state) past the failed scale's
      // three minutes: a second trial, which fails too.
      while (now < 280_000) at(c.view.scale > 1 ? 13.6 : 11.6);
      // Past its (now six) minutes too: no third.
      while (now < 700_000) at(c.view.scale > 1 ? 13.6 : 11.6);
    },
  ),
);

cases.push(
  makeCase(
    'GPU power states: a 50 Hz display (its frame rate never shows 60) raises by the figures only, never a trial; a heavier scene lowers on the frame rate once, gains nothing, and the canvas goes back (no other lever is tried)',
    ddView(),
    (outs, view) => {
      const all = moves(outs);
      assert.equal(all[0], 1.35, `moves ${all}`);
      assert.ok(all.length === 3 && all[1] < 1.35 && all[2] === 1.35, `one lowering, then back: ${all}`);
      assert.ok(outs.every((o) => o.taa === null), 'TAA untouched');
      assert.equal(view.scale, 1.35);
    },
    (c) => {
      const gpu = new Gpu({ model: DD });
      c.ready(0);
      c.run(gpu, { from: 3000, to: 40_000, fps: 50, refreshMs: 20 });
      c.run(gpu, { from: 41_000, to: 80_000, fps: 50, refreshMs: 20, scene: () => 1.1 });
    },
  ),
);

cases.push(
  makeCase(
    "GPU power states: a weak GPU that cannot hold native (45 ms at 100%, 22 fps) steps down at once (under 36 fps: not counter-checked), TAA to its floor first, then the canvas below native on missed frames only (never on the GPU time alone); busier play lowers the canvas 22 s in, early, so the next good moment counter-checks it (back to native), play misses frames again and lowers it again; no raise or trial past native, the title's lighter readings included",
    { scale: 1, minScale: 0.5, step: 0.05, tuneCeiling: 1.15, ceiling: 2, user: false, taaScale: 1, nativePixels: 1920 * 1080 },
    (outs, view) => {
      const all = moves(outs);
      assert.ok(all.length > 0 && all.every((s) => s <= 1), `canvas moves ${all}`);
      assert.equal(all.filter((s) => s === 1).length, 1, `one counter-check back to native: ${all}`);
      assert.equal(outs.find((o) => o.canvas === 1).context, 'menu', 'at a good moment');
      assert.ok(view.scale < 1, `lowered again in play: ${all}`);
      const taa = outs.filter((o) => o.taa !== null).map((o) => o.taa);
      for (let i = 1; i < taa.length; i++) assert.ok(taa[i] < taa[i - 1], `TAA never up: ${taa}`);
      assert.ok(outs.findIndex((o) => o.taa !== null) <= 2, 'promptly');
    },
    (c) => {
      const gpu = new Gpu({ model: { play: { a: 4, b: 20 }, menu: { a: 3, b: 16 } } });
      c.ready(0);
      c.run(gpu, { from: 3000, to: 20_000, context: 'play' });
      // Busier play.
      c.run(gpu, { from: 21_000, to: 60_000, context: 'play', scene: () => 1.3 });
      // The title: lighter, a good moment.
      c.run(gpu, { from: 61_000, to: 100_000, context: 'menu' });
      // Busier play again.
      c.run(gpu, { from: 101_000, to: 140_000, context: 'play', scene: () => 1.3 });
    },
  ),
);

// ── Contexts: the scale is for play ─────────────────────────────────────────

cases.push(
  makeCase(
    "contexts: play's cost known (8.4 ms at 100%), the title (dearer, depth of field) raises with play held to 75% and itself to 82%; a raise play's reading allows waits for the next good moment and is made at its first report: 145%, play 71%, the title 83%",
    ddView(),
    (outs, view) => {
      assert.equal(view.scale, 1.45);
      const applied = outs.find((o) => o.canvas === 1.45);
      assert.equal(applied.context, 'menu');
      const before = outs[outs.indexOf(applied) - 1];
      assert.equal(before.context, 'play', 'at the first report of the good moment');
    },
    (c) => {
      const gpu = new Gpu({ model: DD });
      c.ready(0);
      // Straight into play (legacy wiring: mayRaise false is play).
      c.run(gpu, { from: 3000, to: 20_000, context: 'play' });
      // The title: a good moment, the dearer frame.
      c.run(gpu, { from: 21_000, to: 40_000, context: 'menu' });
      c.run(gpu, { from: 41_000, to: 70_000, context: 'play' });
      c.run(gpu, { from: 71_000, to: 90_000, context: 'menu' });
      c.run(gpu, { from: 91_000, to: 120_000, context: 'play' });
    },
  ),
);

cases.push(
  makeCase(
    "contexts: a good moment inside play (a countdown: mayRaise with context 'play') takes the raise play's readings allow at its first report, unsettled",
    ddView(),
    (outs, view) => {
      const applied = outs.find((o) => o.canvas !== null);
      assert.ok(applied && applied.context === 'play' && applied.now === 21_000, JSON.stringify(applied));
      assert.ok(view.scale > 1);
    },
    (c) => {
      const gpu = new Gpu({ model: DD });
      c.ready(0);
      c.run(gpu, { from: 3000, to: 20_000, context: 'play', named: true });
      // The countdown: the first report is still settling (the scene moved).
      c.report(21_000, { gpuMs: 9.3, fps: 60 }, { mayRaise: true, context: 'play' });
    },
  ),
);

cases.push(
  makeCase(
    "contexts: a raise worked out in play does not land on a menu whose cost is unknown (the title may be dearer): it waits for the menu's own settled reading, 7 s after the switch",
    ddView(),
    (outs) => {
      const at = outs.filter((o) => o.canvas !== null).map((o) => o.now);
      assert.deepEqual(at, [11_000], `raised at ${at}`);
    },
    (c) => {
      c.ready(-12_000);
      c.steady(3500, 8.4); // play: a raise fits, kept for a good moment
      // The title: not on play's figures; its own once settled and 7 s on.
      for (let now = 4000; now <= 12_000; now += 1000) c.report(now, { gpuMs: 9.0 * (now % 2000 ? 1.002 : 0.998), fps: 60 }, { mayRaise: true });
    },
  ),
);

cases.push(
  makeCase(
    'trials: frames missed after a trial step take it back at once, before any settled reading',
    ddView(),
    (outs) => {
      assert.deepEqual(moves(outs), [1.1, 1], `moves ${moves(outs)}`);
      const back = outs.find((o) => o.canvas === 1);
      assert.equal(back.fps, 52);
    },
    (c) => {
      c.ready(-12_000);
      c.steady(3000, 11.4, { mayRaise: true }); // 68%: no raise fits; a trial does
      c.report(6000, { gpuMs: 12.9, fps: 52 }, { mayRaise: true });
    },
  ),
);

// ── Lowering: the canvas below native only when the frame rate says so ─────

cases.push(
  makeCase(
    'lowering without TAA at native: the GPU at 90% with the frame rate held never takes the canvas below native; frames missed take it down after two reports, to where the cost model puts the GPU at the aim (85%)',
    { scale: 1, minScale: 0.5, step: 0.05, tuneCeiling: 1, ceiling: 1, user: false, taaScale: null, nativePixels: 1920 * 1080 },
    (outs) => {
      const at = outs.filter((o) => o.canvas !== null).map((o) => o.now);
      assert.deepEqual(at, [12_000], `lowered at ${at}`);
      assert.equal(moves(outs)[0], 0.85);
    },
    (c) => {
      c.ready(-12_000);
      for (let now = 4000; now <= 8000; now += 1000) c.report(now, { gpuMs: 15 * (now % 2000 ? 1.003 : 0.997), fps: 60 });
      for (let now = 11_000; now <= 12_000; now += 1000) c.report(now, { gpuMs: 15 * (now % 2000 ? 1.003 : 0.997), fps: 52 });
    },
  ),
);

cases.push(
  makeCase(
    'lowering under TAA from above native: a very heavy reading brings the canvas down to native, not below; then TAA\'s render scale',
    ddView(1.35),
    (outs) => {
      assert.deepEqual(moves(outs), [1], `canvas ${moves(outs)}`);
      assert.ok(outs.some((o) => o.taa !== null && o.taa < 1), 'then TAA');
    },
    (c) => {
      c.ready(-30_000);
      for (let now = 3000; now <= 4000; now += 1000) c.report(now, { gpuMs: 25 * (now % 2000 ? 1.003 : 0.997), fps: 40 });
      // A report a second, the smoothed figures following the lowering to 50 fps, still short.
      for (const [now, gpuMs, fps] of [[5000, 22.5, 44], [6000, 20.5, 47.5], [7000, 19.4, 49.2], [8000, 19, 50]]) c.report(now, { gpuMs, fps });
    },
  ),
);

// ── 0.1.9 review: what the frame rate says ──────────────────────────────────

cases.push(
  makeCase(
    "advice: a user's 135% reading 92% of the budget with 60 fps held (a slow power state) gets no 'slow' advice; frames missed at it do",
    { ...ddView(1.35), user: true },
    (outs) => {
      const advised = outs.filter((o) => o.advice);
      assert.equal(advised.length, 1);
      assert.equal(advised[0].advice.kind, 'slow');
      assert.ok(advised[0].fps < 57, 'only once frames are missed');
    },
    (c) => {
      c.ready(-12_000);
      for (let now = 3000; now <= 12_000; now += 1000) c.report(now, { gpuMs: 15.4 * (now % 2000 ? 1.002 : 0.998), fps: 60 }, { context: 'play' });
      for (let now = 13_000; now <= 16_000; now += 1000) c.report(now, { gpuMs: 15.4 * (now % 2000 ? 1.002 : 0.998), fps: 52 }, { context: 'play' });
    },
  ),
);

cases.push(
  makeCase(
    'GPU power states: a load slow from the start, the scene 65% at native in the fast state reading 91% with 60 fps held: TAA and the canvas stay (the GPU time alone touches neither TAA nor native)',
    { ...ddView(), nativePixels: 1536 * 864 },
    (outs) => {
      assert.equal(moves(outs).length, 0);
      assert.ok(outs.every((o) => o.taa === null));
    },
    (c) => {
      const gpu = new Gpu({ model: { play: { a: 4.3, b: 4.9 }, menu: { a: 4.3, b: 4.9 } }, state: 'medium', stepUp: null });
      c.ready(0);
      c.run(gpu, { from: 3000, to: 20_000, context: 'menu' });
      c.run(gpu, { from: 21_000, to: 60_000, context: 'play' });
    },
  ),
);

cases.push(
  makeCase(
    'the GPU time alone above native is a probe: a GPU that holds itself 92% busy whatever the size reads the same after the canvas comes down, so it goes back up and the GPU time alone lowers nothing more',
    ddView(1.35),
    (outs, view) => {
      assert.deepEqual(moves(outs), [1.1, 1.35], `moves ${moves(outs)}`);
      assert.equal(view.scale, 1.35);
    },
    (c) => {
      c.ready(-12_000);
      let now = 3000;
      while (now <= 40_000) {
        c.report(now, { gpuMs: 15.35 * (now % 2000 ? 1.002 : 0.998), fps: 60 }, { context: 'play' });
        now += 1000;
      }
    },
  ),
);

cases.push(
  makeCase(
    'trials: judged on where the GPU time is heading, not on a smoothed reading still short of it: settled readings at 78–80% heading for 81% take the trial back',
    ddView(),
    (outs) => {
      assert.deepEqual(moves(outs), [1.1, 1], `moves ${moves(outs)}`);
    },
    (c) => {
      c.ready(-12_000);
      c.steady(3000, 11.4, { mayRaise: true }); // 68%: a trial
      // After the move the reading creeps up: each report within 2% of the
      // one before, each heading over 80%.
      for (const [now, ms] of [[4000, 11.6], [5000, 12.1], [6000, 12.9], [7000, 13.03], [8000, 13.18], [9000, 13.33]]) {
        c.report(now, { gpuMs: ms, fps: 60 }, { mayRaise: true });
      }
    },
  ),
);

cases.push(
  makeCase(
    'a capped frame rate (56 fps, CPU-bound): no raise past 75% while the frame rate does not hold, so the first menu after play makes no burst of resizes',
    ddView(),
    (outs) => {
      assert.ok(moves(outs).length <= 1, `moves ${moves(outs)}`);
    },
    (c) => {
      const gpu = new Gpu({ model: DD });
      c.ready(0);
      c.run(gpu, { from: 3000, to: 20_000, fps: 56 });
      c.run(gpu, { from: 21_000, to: 140_000, context: 'play', fps: 56 });
      c.run(gpu, { from: 141_000, to: 160_000, fps: 56 });
    },
  ),
);

// ── 0.1.9 review: play's cost, across sessions ──────────────────────────────

cases.push(
  makeCase(
    "contexts: play 1.3x the title's cost, first session: the title raises for itself (play unknown, no trial over 70%); play learns the ratio (an adapter keeps it)",
    ddView(),
    (outs) => {
      assert.ok(moves(outs).length <= 2, `moves ${moves(outs)}`);
    },
    (c) => {
      const gpu = new Gpu({ model: { menu: { a: 2.5, b: 3.0 }, play: { a: 3.25, b: 3.9 } } });
      c.ready(0);
      c.playRatio();
      c.run(gpu, { from: 3000, to: 20_000 });
      c.run(gpu, { from: 21_000, to: 60_000, context: 'play' });
      c.run(gpu, { from: 61_000, to: 70_000 });
      const ratio = c.playRatio();
      assert.ok(ratio > 1.2 && ratio < 1.4, `ratio ${ratio}`);
    },
  ),
);

cases.push(
  makeCase(
    "contexts: the second session, play's ratio seeded (1.3): the title's raise holds play to 75% before play is ever measured; one move",
    ddView(),
    (outs) => {
      assert.equal(moves(outs).length, 1, `moves ${moves(outs)}`);
      assert.ok(outs.filter((o) => o.context === 'play').every((o) => o.fps >= 59.9));
    },
    (c) => {
      const gpu = new Gpu({ model: { menu: { a: 2.5, b: 3.0 }, play: { a: 3.25, b: 3.9 } } });
      c.seedPlayRatio(1.3);
      c.ready(0);
      c.run(gpu, { from: 3000, to: 20_000 });
      c.run(gpu, { from: 21_000, to: 60_000, context: 'play' });
    },
  ),
);

// ── 0.1.9 review: bounded moves ─────────────────────────────────────────────

cases.push(
  makeCase(
    'bounded moves: no raise while four canvas moves that answered no missed frame lie in the last ten minutes (a take-back is always made, and counts); the failed scale remembered 3, then 6 minutes; a resize does not reset the count',
    ddView(),
    (outs) => {
      const all = outs.filter((o) => o.canvas !== null);
      let scale = 1;
      for (const o of all) {
        if (o.canvas > scale) {
          const recent = all.filter((m) => m.now < o.now && o.now - m.now < 600_000).length;
          assert.ok(recent < 4, `raise at ${o.now} with ${recent} moves in the window`);
        }
        scale = o.canvas;
      }
      assert.ok(all.some((o) => o.now > 600_000 && o.canvas > 1.15), 'raised again after the window');
      assert.ok(!all.some((o) => o.now > 193_000 && o.now < 600_000), 'nothing in between');
    },
    (c) => {
      c.ready(-12_000);
      let now = 3000;
      const at = (ms, may = true) => {
        c.report(now, { gpuMs: ms * (now % 2000 ? 1.003 : 0.997), fps: 60 }, { mayRaise: may });
        now += 1000;
      };
      // A raise to 135%, which reads 85% (over the check line): back; the
      // same again once the failed scale is forgotten: four counted moves.
      // Then lots of room (6.0 ms at 100%), and a resize: the next raise
      // waits for the first move to leave the ten-minute window.
      const cost = () => (c.view.scale >= 1.3 ? 14.2 : now < 260_000 ? 8.0 : 6.0);
      while (now < 300_000) at(cost());
      c.resized(now);
      while (now < 700_000) at(cost());
    },
  ),
);

cases.push(
  makeCase(
    "contexts: play's cost is its peak over five minutes, not its latest reading: a round heavy in the middle (84%) and light at the end (42%) keeps the next menu from raising past what the heavy part allows",
    ddView(),
    (outs) => {
      assert.equal(moves(outs).length, 0, `moves ${moves(outs)}`);
    },
    (c) => {
      c.ready(-12_000);
      let now = 3000;
      const at = (ms, may, context) => {
        c.report(now, { gpuMs: ms * (now % 2000 ? 1.003 : 0.997), fps: 60 }, { mayRaise: may, context });
        now += 1000;
      };
      while (now < 40_000) at(9.0, false, 'play');
      while (now < 70_000) at(14.0, false, 'play');
      while (now < 90_000) at(7.0, false, 'play');
      while (now < 120_000) at(8.0, true, 'menu');
    },
  ),
);

// ── Browser findings, 2026-12-05 ────────────────────────────────────────────

cases.push(
  makeCase(
    'trials: one that fails with play already started (60 fps held) goes back at the next good moment, not over the action',
    ddView(),
    (outs) => {
      const all = outs.filter((o) => o.canvas !== null).map((o) => `${o.now}:${o.canvas}:${o.context}`);
      assert.deepEqual(all, ['3000:1.1:menu', '21000:1:menu'], all.join(' '));
    },
    (c) => {
      c.ready(-12_000);
      c.steady(3000, 11.4, { mayRaise: true }); // 68%: a trial (play's cost unknown)
      // Play starts: the trial's scale heads for 79%, over play's 75%; the
      // frame rate holds. Judged failed, it waits.
      for (let now = 4000; now <= 20_000; now += 1000) c.report(now, { gpuMs: 13.2 * (now % 2000 ? 1.002 : 0.998), fps: 60 }, { context: 'play' });
      // The next good moment: back.
      c.report(21_000, { gpuMs: 13.2, fps: 60 }, { mayRaise: true });
    },
  ),
);

cases.push(
  makeCase(
    'trials: a failed one waiting for a good moment goes back at once when frames are missed',
    ddView(),
    (outs) => {
      const all = outs.filter((o) => o.canvas !== null).map((o) => `${o.now}:${o.canvas}`);
      assert.deepEqual(all, ['3000:1.1', '12000:1'], all.join(' '));
    },
    (c) => {
      c.ready(-12_000);
      c.steady(3000, 11.4, { mayRaise: true });
      for (let now = 4000; now <= 11_000; now += 1000) c.report(now, { gpuMs: 13.2 * (now % 2000 ? 1.002 : 0.998), fps: 60 }, { context: 'play' });
      c.report(12_000, { gpuMs: 13.6, fps: 54 }, { context: 'play' });
    },
  ),
);

cases.push(
  makeCase(
    "a session resumed from a remembered TAA render scale (50%, under the mode's 67%) starts there, without the first seconds of missed frames, and still raises it by the figures",
    { ...ddView(), taaScale: 0.67, tuneCeiling: 1, ceiling: 1, nativePixels: 3024 * 1964 },
    (outs) => {
      const taa = outs.filter((o) => o.taa !== null).map((o) => o.taa);
      assert.ok(taa.length > 0 && taa[0] > 0.5 && taa.every((t) => t <= 0.67), `taa ${taa}`);
      assert.equal(moves(outs).length, 0);
    },
    (c) => {
      c.resumeTaa(0.5);
      c.ready(0);
      // At 50% the frame costs 9.5 ms (57%): room to give back.
      for (let now = 3000; now <= 40_000; now += 1000) c.report(now, { gpuMs: 9.5 * (now % 2000 ? 1.002 : 0.998), fps: 60 }, { mayRaise: true });
    },
  ),
);

// ── Browser findings, 2026-12-07: the opening is warm-up ────────────────────
//
// Dreidel Derby on the M1 Max at 1512x982 dpr 2 (canvas 3024x1964, TAA at
// the mode's 67%): every load opened at 53–56 fps with a first GPU reading of
// ~16.97 ms whatever the scale, and 0.1.9 as it was ratcheted across loads:
// load 1 lowered TAA to 50% at ~5.5 s and remembered `1.00,0.50`; load 2
// resumed that, opened just as slow, lowered the canvas to 85% and remembered
// `0.85,0.50`; load 3 resumed that, opened just as slow, went to 75%. The
// model: until the GPU steps up (`warmUntil`) every window costs `openMs` at
// `openFps`; then the frame's own cost in the fast state. Both figures are
// smoothed as the stats smooth them (EMA 0.35 a window).

const RETINA_NATIVE = 3024 * 1964;
// The frame in the fast state: ~8 ms at TAA 67% (2.67 M rendered pixels).
const RETINA = { play: { a: 3.0, b: 1.875 }, menu: { a: 3.0, b: 1.875 } };

const retinaView = (scale = 1) => ({
  scale,
  minScale: 0.5,
  step: 0.05,
  tuneCeiling: 1,
  ceiling: 1,
  user: false,
  taaScale: 0.67,
  nativePixels: RETINA_NATIVE,
});

function warmLoad(c, gpu, { from = 3000, to, warmUntil = 12_000, openMs = 16.97, openFps = 55, context = 'menu', mayRaise = context === 'menu', named = false }) {
  const budget = 1000 / 60;
  for (let now = from; now <= to; now += 1000) {
    const warm = now < warmUntil;
    const pixels = c.view.nativePixels * c.view.scale * c.view.scale;
    const ms = warm ? openMs : gpu.cost(context, pixels, c.taa());
    gpu.ema = gpu.ema === undefined ? ms : gpu.ema + 0.35 * (ms - gpu.ema);
    gpu.n = (gpu.n ?? 0) + 1;
    const raw = warm ? openFps : ms <= budget * 0.97 ? 60 : Math.min(60, 1000 / (ms * 1.03));
    gpu.fps = gpu.fps === undefined ? raw : gpu.fps + 0.35 * (raw - gpu.fps);
    c.report(now, { gpuMs: gpu.ema * (gpu.n % 2 ? 1.003 : 0.997), fps: gpu.fps }, { mayRaise, context: named ? context : null });
  }
}

const lowerings = (outs, view0) => {
  let scale = view0.scale;
  let taa = view0.taaScale;
  const downs = [];
  for (const o of outs) {
    if (o.canvas !== null && o.canvas < scale - 1e-9) downs.push({ now: o.now, canvas: o.canvas });
    if (o.taa !== null && o.taa < taa - 1e-9) downs.push({ now: o.now, taa: o.taa });
    if (o.canvas !== null) scale = o.canvas;
    if (o.taa !== null) taa = o.taa;
  }
  return downs;
};

cases.push(
  makeCase(
    'the opening is warm-up (load 1 of the 2026-12-07 ratchet): 55 fps and 16.97 ms until the GPU steps up 12 s in lowers nothing, and the start stays provable at the mode\'s own levers',
    retinaView(),
    (outs) => {
      assert.deepEqual(lowerings(outs, retinaView()), [], 'nothing lowered');
      assert.ok(outs.filter((o) => o.now < 12_000).every((o) => o.fps < 57), 'the opening missed frames');
    },
    (c) => {
      const gpu = new Gpu({ model: RETINA });
      c.ready(0);
      warmLoad(c, gpu, { to: 60_000 });
      c.startProven();
    },
  ),
);

cases.push(
  makeCase(
    'a resumed start does not ratchet (load 2 of the 2026-12-07 ratchet): resumed at TAA 50%, the opening as slow as ever (16.97 ms, 55 fps) lowers no lever; once warm, the figures take TAA back up to the mode\'s 67% at a good moment',
    retinaView(),
    (outs) => {
      const view0 = { ...retinaView(), taaScale: 0.5 };
      assert.deepEqual(lowerings(outs, view0), [], 'nothing lowered');
      assert.ok(outs.every((o) => o.canvas === null), 'the canvas untouched');
      const taa = outs.filter((o) => o.taa !== null);
      assert.ok(taa.length > 0 && taa[0].now >= 14_000, `raised after the warm-up: ${JSON.stringify(taa)}`);
      assert.equal(taa.at(-1).taa, 0.67);
    },
    (c) => {
      const gpu = new Gpu({ model: RETINA });
      c.resumeTaa(0.5);
      c.ready(0);
      warmLoad(c, gpu, { to: 60_000 });
      c.startProven();
    },
  ),
);

cases.push(
  makeCase(
    'a resumed start does not ratchet (load 3 of the 2026-12-07 ratchet): resumed at the canvas 85% and TAA 50%, the opening slow (55 fps) and play after it (no good moment): no change at all; at the next menu the figures take TAA, then the canvas, back up',
    retinaView(0.85),
    (outs, view) => {
      const view0 = { ...retinaView(0.85), taaScale: 0.5 };
      assert.deepEqual(lowerings(outs, view0), [], 'nothing lowered');
      assert.ok(outs.filter((o) => o.now <= 40_000).every((o) => o.canvas === null && o.taa === null), 'no change through the opening and play');
      assert.ok(outs.some((o) => o.taa !== null), "TAA back up");
      assert.ok(view.scale > 0.85, `the canvas back up: ${view.scale}`);
    },
    (c) => {
      const gpu = new Gpu({ model: RETINA });
      c.resumeTaa(0.5);
      c.ready(0);
      warmLoad(c, gpu, { to: 40_000, context: 'play', named: true, mayRaise: false });
      warmLoad(c, gpu, { from: 41_000, to: 120_000 });
    },
  ),
);

cases.push(
  makeCase(
    'still slow once warm: a frame that misses the budget in the fast state too (20 ms at TAA 67%, 48 fps) lowers once the grace is over (TAA to 50%); it gains and holds, but 13 s in is early (the GPU may only now be stepping up), so it is counter-checked: TAA back to 67% (no resize: at once), frames missed again, lowered again, and only then proven',
    retinaView(),
    (outs) => {
      const taa = outs.filter((o) => o.taa !== null).map((o) => `${o.now / 1000}:${o.taa}`);
      assert.equal(taa.length, 3, taa.join(' '));
      const [down, back, again] = outs.filter((o) => o.taa !== null);
      assert.ok(down.now >= 13_000 && down.taa === 0.5, taa.join(' '));
      assert.ok(back.taa === 0.67 && back.now >= 14_000, taa.join(' '));
      assert.equal(again.taa, 0.5, taa.join(' '));
      assert.ok(outs.every((o) => o.canvas === null), 'the canvas untouched');
    },
    (c) => {
      const gpu = new Gpu({ model: { play: { a: 4, b: 6 }, menu: { a: 4, b: 6 } } });
      c.ready(0);
      warmLoad(c, gpu, { to: 13_000, context: 'play', mayRaise: false });
      assert.equal(c.startProven(), false, 'a lowering awaits its verdict');
      warmLoad(c, gpu, { from: 14_000, to: 16_000, context: 'play', mayRaise: false });
      assert.equal(c.startProven(), false, 'gained and holding, early: to be counter-checked');
      warmLoad(c, gpu, { from: 17_000, to: 60_000, context: 'play', mayRaise: false });
      assert.equal(c.startProven(), true, 'lowered again after the counter-check, and holding');
    },
  ),
);

cases.push(
  makeCase(
    'a lowering that does not help goes back: resumed at TAA 50%, the frame stuck at 55 fps and 16.97 ms past the grace (not the pixels); the canvas below native gains nothing and goes back to native, no other lever is tried, and nothing lower is left to remember',
    retinaView(),
    (outs, view) => {
      const all = moves(outs);
      assert.deepEqual(all, [all[0], 1], `moves ${all}`);
      assert.ok(all[0] < 1, `down first: ${all}`);
      assert.ok(outs.every((o) => o.taa === null), 'TAA stays at its resumed 50%');
      assert.equal(view.scale, 1);
    },
    (c) => {
      const gpu = new Gpu({ model: RETINA });
      c.resumeTaa(0.5);
      c.ready(0);
      warmLoad(c, gpu, { to: 60_000, warmUntil: Infinity, context: 'play', mayRaise: false });
      assert.equal(c.startProven(), true);
    },
  ),
);

cases.push(
  makeCase(
    "the opening's escape hatch: under 36 fps (25) three reports in a row is not warm-up, and lowers in the opening (at the third); the frame rate gains (25 → 45), so it stays",
    retinaView(),
    (outs) => {
      const downs = lowerings(outs, retinaView());
      assert.ok(downs.length === 1 && downs[0].now === 5000, JSON.stringify(downs));
      assert.ok(outs.every((o) => o.canvas === null), 'no other lever in the opening (45 fps is over the hatch)');
    },
    (c) => {
      c.ready(0);
      for (let now = 3000; now <= 11_000; now += 1000) {
        const low = c.policy.taaScale() !== null;
        c.report(now, { gpuMs: (low ? 22 : 38) * (now % 2000 ? 1.003 : 0.997), fps: low ? 45 : 25 }, { context: 'play' });
      }
    },
  ),
);

cases.push(
  makeCase(
    'the opening at 40 fps (over the escape hatch, 36) waits for the grace, then lowers on the frame rate as ever',
    retinaView(),
    (outs) => {
      const downs = lowerings(outs, retinaView());
      assert.ok(downs.length > 0 && downs[0].now === 13_000, JSON.stringify(downs));
    },
    (c) => {
      c.ready(0);
      for (let now = 3000; now <= 13_000; now += 1000) c.report(now, { gpuMs: 24 * (now % 2000 ? 1.003 : 0.997), fps: 40 }, { context: 'play' });
    },
  ),
);

cases.push(
  makeCase(
    'back from a hidden tab (restart): its first seconds at 55 fps are warm-up too, and lower nothing; a resize is not a warm-up, and missed frames after it lower as ever',
    retinaView(),
    (outs) => {
      const downs = lowerings(outs, retinaView());
      assert.ok(downs.length === 1 && downs[0].now === 69_000, JSON.stringify(downs));
    },
    (c) => {
      const gpu = new Gpu({ model: RETINA });
      c.ready(-12_000);
      warmLoad(c, gpu, { to: 30_000, warmUntil: 0, context: 'play', mayRaise: false });
      c.restart(40_000);
      gpu.ema = undefined;
      gpu.fps = undefined;
      warmLoad(c, gpu, { from: 43_000, to: 60_000, warmUntil: 51_000, context: 'play', mayRaise: false });
      c.resized(65_000);
      for (let now = 68_000; now <= 72_000; now += 1000) c.report(now, { gpuMs: 16.97 * (now % 2000 ? 1.003 : 0.997), fps: 50 }, { context: 'play' });
    },
  ),
);

// ── Review of the opening fix, 2026-12-07 ───────────────────────────────────
//
// A frame rate that steps from 60 to `heavy` at `at` (true, per window), each
// lever step down multiplying it by `gain` (capped at 60), each step back up
// dividing it; the stats smooth it (EMA 0.35), the GPU time follows it.

function midSession(c, { heavy, gain, at = 40_000, from = 3000, to = 120_000, timing = true, light = () => false }) {
  let level = 0;
  let fps = 60;
  let gpuMs = 9;
  for (let now = from; now <= to; now += 1000) {
    const raw = now < at || light(now) ? 60 : Math.min(60, heavy * gain ** level);
    fps += 0.35 * (raw - fps);
    gpuMs += 0.35 * ((raw >= 60 ? 9 : (1000 / raw) * 0.98) - gpuMs);
    const [scale, taa] = [c.view.scale, c.taa()];
    const out = c.report(now, { gpuMs: timing ? gpuMs : null, fps }, { context: 'play' });
    const moved = [out.canvas === null ? 0 : Math.sign(scale - out.canvas), out.taa === null ? 0 : Math.sign(taa - out.taa)];
    level += moved[0] + moved[1];
  }
}

for (const timing of [true, false]) {
  cases.push(
    makeCase(
      `the opening, a late step-up (14 s, ${timing ? 'with' : 'without'} GPU timing): the lowering at 13 s "gains" from the step-up itself, but early lowerings are counter-checked: the levers go back once the GPU is warm, hold, and the start is proven at the mode's own (the ratchet of 0.60 → 0.55 → 0.50 → 95% → 90% over five loads, with no raise path without GPU timing)`,
      retinaView(),
      (outs) => {
        const taa = outs.filter((o) => o.taa !== null);
        assert.ok(taa.length === 2 && taa[0].taa < 0.67 && taa[1].taa === 0.67, JSON.stringify(taa));
        assert.ok(outs.every((o) => o.canvas === null), 'the canvas untouched');
      },
      (c) => {
        const gpu = new Gpu({ model: RETINA });
        c.ready(0);
        for (let now = 3000; now <= 60_000; now += 1000) {
          const warm = now < 14_000;
          const pixels = c.view.nativePixels * c.view.scale ** 2;
          const ms = warm ? 16.97 : gpu.cost('play', pixels, c.taa());
          gpu.ema = gpu.ema === undefined ? ms : gpu.ema + 0.35 * (ms - gpu.ema);
          gpu.fps = gpu.fps === undefined ? (warm ? 55 : 60) : gpu.fps + 0.35 * ((warm ? 55 : 60) - gpu.fps);
          c.report(now, { gpuMs: timing ? gpu.ema : null, fps: gpu.fps }, { context: 'play' });
          if (now === 20_000) assert.equal(c.startProven(), false, 'counter-checking');
        }
        assert.equal(c.startProven(), true, 'proven at the levers put back');
      },
    ),
  );
}

for (const timing of [true, false]) {
  cases.push(
    makeCase(
      `a lowering that helps on a falling baseline (${timing ? 'with' : 'without'} GPU timing): play goes from 60 to 50 fps 40 s in, each step down truly +8%; the smoothed rate still falls as the first lowering is made (54.2, heading for 49.9), so it is judged against the heading: gained, kept, and a second step follows (it was reverted and frozen at 50 fps)`,
      retinaView(),
      (outs) => {
        const downs = lowerings(outs, retinaView());
        assert.ok(downs.length >= 2, JSON.stringify(downs));
        assert.ok(outs.every((o) => o.canvas === null || o.canvas < 1), 'no revert');
        assert.ok(outs.filter((o) => o.taa !== null).every((o, i, all) => i === 0 || o.taa < all[i - 1].taa), 'TAA only down');
      },
      (c) => {
        c.ready(0);
        midSession(c, { heavy: 50, gain: 1.08, timing });
        assert.equal(c.startProven(), true);
      },
    ),
  );
}

cases.push(
  makeCase(
    'a lowering that does not help, on a falling baseline: play goes from 60 to 50 fps 40 s in and the levers do nothing for it (CPU-bound); judged against the heading (49.9), the rate has not gained: back, and frozen; the freeze clears once the frame rate holds three reports (the scene light again), and a later heavy stretch is lowered for again',
    retinaView(),
    (outs) => {
      const taa = outs.filter((o) => o.taa !== null).map((o) => `${o.now / 1000}:${o.taa}`);
      assert.equal(taa.length, 4, taa.join(' '));
      const [down, back, down2] = outs.filter((o) => o.taa !== null);
      assert.ok(down.taa < 0.67 && back.taa === 0.67 && back.now - down.now <= 4000, taa.join(' '));
      assert.ok(down2.now >= 90_000, `frozen until the rate held: ${taa.join(' ')}`);
    },
    (c) => {
      c.ready(0);
      // Light 60–89 s; heavy again from 90 s.
      midSession(c, { heavy: 50, gain: 1, light: (now) => now >= 60_000 && now < 90_000, to: 110_000 });
    },
  ),
);

cases.push(
  makeCase(
    'a temporary cap (a 30 fps low-power mode, no GPU timing) never turns tuning off for good: the lowering gains nothing and goes back, and missed frames move nothing for 3 minutes, then are tried once more (back again, 6 minutes); the levers do not help, so the last resort fires once, 8 reports after the first take-back (an app\'s lighter graphics are a fair answer to a 30 fps cap)',
    retinaView(),
    (outs) => {
      const taa = outs.filter((o) => o.taa !== null);
      const downs = taa.filter((o) => o.taa < 0.67).map((o) => o.now);
      assert.equal(downs.length, 2, JSON.stringify(taa));
      assert.ok(downs[1] - downs[0] >= 180_000 && downs[1] - downs[0] < 200_000, JSON.stringify(downs));
      assert.equal(taa.at(-1).taa, 0.67, 'back each time');
      const struggles = outs.filter((o) => o.struggling).map((o) => o.now);
      assert.deepEqual(struggles, [taa[1].now + 10_000], 'once, 8 judged reports after the take-back');
    },
    (c) => {
      c.ready(-30_000);
      for (let now = 3000; now <= 400_000; now += 1000) c.report(now, { gpuMs: null, fps: 30 * (now % 2000 ? 1.002 : 0.998) }, { context: 'play' });
    },
  ),
);

cases.push(
  makeCase(
    "the levers do not help (the game's own case: the canvas at its floor, TAA at 100%, 25 ms and 40 fps whatever the scale): TAA's lowering after the grace gains nothing and goes back; 8 reports under 48 fps later the last resort fires, once, TAA left at 100% (the old descent reached TAA's floor and fired there)",
    { ...retinaView(0.5), taaScale: 1 },
    (outs) => {
      const taa = outs.filter((o) => o.taa !== null).map((o) => o.taa);
      assert.deepEqual(taa, [0.5, 1], `down, back: ${taa}`);
      const struggles = outs.filter((o) => o.struggling).map((o) => o.now);
      assert.equal(struggles.length, 1, `once: ${struggles}`);
      assert.ok(struggles[0] >= 12_000 + 8000 && struggles[0] <= 12_000 + 20_000, `within ~20 s of the grace: ${struggles}`);
    },
    (c) => {
      c.ready(0);
      for (let now = 3000; now <= 90_000; now += 1000) c.report(now, { gpuMs: 25 * (now % 2000 ? 1.001 : 0.999), fps: 40 }, { context: 'play' });
    },
  ),
);

cases.push(
  makeCase(
    'the levers do not help, but a brief hitch is not a struggle: after the take-back the frame rate holds, then dips under 48 fps for 5 reports, then holds again: no last resort',
    retinaView(),
    (outs) => {
      assert.ok(outs.some((o) => o.taa !== null && o.taa < 0.67), 'a lowering was tried');
      assert.equal(outs.filter((o) => o.struggling).length, 0);
    },
    (c) => {
      c.ready(-30_000);
      const fps = (now) => (now < 8000 ? 50 : now < 30_000 ? 60 : now < 35_000 ? 40 : 60);
      for (let now = 3000; now <= 60_000; now += 1000) c.report(now, { gpuMs: 15 * (now % 2000 ? 1.001 : 0.999), fps: fps(now) }, { context: 'play' });
    },
  ),
);

cases.push(
  makeCase(
    'a lowering that fixes the frame outright is not followed by another: 40 fps from 40 s in play, one lowering takes it to 60; the smoothed rate still reads 56.4 three reports on, but it is heading for 60 (rising), so no second lowering takes the canvas below native',
    retinaView(),
    (outs) => {
      const downs = lowerings(outs, retinaView());
      assert.equal(downs.length, 1, JSON.stringify(downs));
      assert.ok(outs.every((o) => o.canvas === null), 'the canvas untouched');
    },
    (c) => {
      c.ready(0);
      midSession(c, { heavy: 40, gain: 1.5 });
      assert.equal(c.startProven(), true);
    },
  ),
);

cases.push(
  makeCase(
    "a lowering's verdict is in its own context: lowered in play, the title next (lighter, holding) gives no verdict, and the lowering stays unproven until play holds at it",
    retinaView(),
    (outs) => {
      assert.equal(lowerings(outs, retinaView()).length, 1);
      assert.ok(outs.filter((o) => o.taa !== null).length === 1, 'no revert, no counter-check');
    },
    (c) => {
      c.ready(-30_000);
      for (let now = 3000; now <= 4000; now += 1000) c.report(now, { gpuMs: 18 * (now % 2000 ? 1.002 : 0.998), fps: 50 }, { context: 'play' });
      // The title (not a good moment, so no raise): 60 fps.
      for (let now = 5000; now <= 12_000; now += 1000) c.report(now, { gpuMs: 9 * (now % 2000 ? 1.002 : 0.998), fps: 60 }, { context: 'menu' });
      assert.equal(c.startProven(), false, 'no verdict in the title');
      for (let now = 13_000; now <= 20_000; now += 1000) c.report(now, { gpuMs: 11 * (now % 2000 ? 1.002 : 0.998), fps: 60 }, { context: 'play' });
      assert.equal(c.startProven(), true, 'play holds at it');
    },
  ),
);

// ── Write ───────────────────────────────────────────────────────────────────

const fixture = JSON.parse(readFileSync(FILE, 'utf8'));
fixture.cases = [...fixture.cases.filter((c) => c.source !== SOURCE), ...cases];
const text = `${JSON.stringify(fixture, null, 1)}\n`;
if (process.argv.includes('--check')) {
  if (readFileSync(FILE, 'utf8') !== text) {
    console.error('fixtures/tune.json is not what fixtures/gen-tune.mjs writes: run it');
    process.exit(1);
  }
  console.log('fixtures/tune.json is current');
} else {
  writeFileSync(FILE, text);
  console.log(`wrote ${cases.length} generated cases (${fixture.cases.length} in all)`);
}
