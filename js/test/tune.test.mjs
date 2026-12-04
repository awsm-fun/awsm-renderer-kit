// The auto-tuner's policy (js/tune.js TunePolicy) against the same fixture
// as the crate (fixtures/tune.json), and the page adapter (Tuner) on a fake
// Settings. Run: node --test js/test
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

import { GPU_AIM, TunePolicy, Tuner, frameBudget, frameInterval } from '../tune.js';

const fixture = JSON.parse(readFileSync(fileURLToPath(new URL('../../fixtures/tune.json', import.meta.url)), 'utf8'));

const close = (a, b, what) => assert.ok(a !== null && b !== null && Math.abs(a - b) < 1e-9, `${what}: ${a} != ${b}`);
const same = (a, b, what) => (a === null && (b === undefined || b === null) ? undefined : close(a, b ?? null, what));

test('sequences match the fixture', () => {
  for (const c of fixture.cases) {
    const policy = new TunePolicy();
    const view = { ...c.view };
    c.steps.forEach((step, index) => {
      const at = `${c.name} step ${index}`;
      if (step.do === 'ready') policy.ready(step.now);
      else if (step.do === 'resized') policy.resized(step.now);
      else if (step.do === 'userChose') policy.userChose(step.now);
      else if (step.do === 'modeChanged') {
        policy.modeChanged(step.now);
        Object.assign(view, step.view ?? {});
      } else if (step.do === 'recalibrate') {
        assert.equal(policy.recalibrate(step.now), step.resetTaa, `${at} resetTaa`);
        Object.assign(view, step.view ?? {});
      } else if (step.do === 'costChanged') {
        assert.equal(policy.costChanged(step.now), step.resetTaa, `${at} resetTaa`);
        Object.assign(view, step.view ?? {});
      } else if (step.do === 'report') {
        Object.assign(view, step.view ?? {});
        const out = policy.report(step.now, step.summary, view, Boolean(step.mayRaise));
        const expect = step.expect ?? {};
        same(out.canvas, expect.canvas, `${at} canvas`);
        same(out.taa, expect.taa, `${at} taa`);
        if (expect.advice) {
          assert.equal(out.advice?.kind, expect.advice.kind, `${at} advice`);
          close(out.advice.suggested, expect.advice.suggested, `${at} suggested`);
        } else {
          assert.equal(out.advice, null, `${at} advice`);
        }
        assert.equal(out.struggling !== null, Boolean(expect.struggling), `${at} struggling`);
        if (out.canvas !== null) view.scale = out.canvas;
      } else {
        assert.fail(`${at}: unknown step ${step.do}`);
      }
    });
  }
});

test('the budget', () => {
  close(frameBudget(null), 1000 / 60, 'unmeasured');
  close(frameBudget(8.33), 16.66, '120 Hz');
  close(frameBudget(10), 10, '100 Hz');
  close(frameBudget(40), 1000 / 60, '25 Hz is not believed');
});

// 2026-12-04: a ~1500 px wide 1x window's title cost 10.66 ms at 100%, just
// over 62% of the 16.68 ms budget, and the prototype never raised.
test('10.66 ms at 100% with a 16.68 ms budget raises', () => {
  const policy = new TunePolicy();
  policy.ready(-8000); // past the raise warm-up
  const view = { scale: 1, minScale: 0.5, step: 0.05, tuneCeiling: 2, ceiling: 2, user: false, taaScale: 1, nativePixels: 1500 * 820 };
  // Two steady reports: only a settled reading raises.
  policy.report(2500, { gpuMs: 10.7, fps: 60, refreshMs: 16.68 }, view, true);
  const out = policy.report(3000, { gpuMs: 10.66, fps: 60, refreshMs: 16.68 }, view, true);
  assert.ok(out.canvas >= 1.1, `raised to ${out.canvas}`);
  assert.ok(10.66 * (0.4 + 0.6 * out.canvas ** 2) <= 16.68 * GPU_AIM + 1e-9);
});

test('the budget: the slowest rate at or above 60 fps that divides the refresh', () => {
  for (const [hz, frames] of [[60, 1], [75, 1], [90, 1], [100, 1], [110, 1], [120, 2], [144, 2], [165, 2], [240, 4], [360, 6]]) {
    assert.equal(frameInterval(1000 / hz), frames, `${hz} Hz`);
    close(frameBudget(1000 / hz), (1000 / hz) * frames, `${hz} Hz`);
    assert.ok(frameBudget(1000 / hz) <= 1000 / 60 + 1e-6, `${hz} Hz: at least 60 fps`);
  }
});

// The adapter on a fake Settings (the struggle cases Dreidel Derby's own
// tuner was tested with, 2026-12-04).
function fakeSettings({ scale = 0.5, user = false, taaScale = 1, minScale = 0.5 } = {}) {
  const state = { scale, user, taaScale, open: false, attached: null, cleared: 0 };
  return Object.assign(state, {
    attachTuner: (t) => (state.attached = t),
    isOpen: () => state.open,
    tuneView: () => ({
      scale: state.scale,
      minScale,
      step: 0.05,
      tuneCeiling: 1,
      ceiling: 1,
      user: state.user,
      taaScale: state.taaScale,
      nativePixels: 1920 * 1080,
    }),
    setAutoScale: (next) => {
      if (state.user) return null;
      const applied = Math.max(Math.min(next, 1), minScale);
      if (applied === state.scale) return null;
      state.scale = applied;
      return applied;
    },
    clearAutoScale: () => (state.cleared += 1),
  });
}

function makeTuner(settings) {
  let now = 0;
  const posted = [];
  const fired = [];
  const advice = [];
  const tuner = new Tuner({
    settings,
    post: (msg) => posted.push(msg),
    log: () => {},
    onStruggling: (f) => fired.push(f),
    onAdvice: (a) => advice.push(a),
    now: () => now,
  });
  tuner.ready();
  // Real GPU readings never repeat to the bit (a repeat is stale): ±0.1%.
  let n = 0;
  const jitter = (ms) => (ms === null || ms === undefined ? ms : ms * ((n += 1) % 2 ? 1.001 : 0.999));
  const feed = (count, summary, mayRaise = false) => {
    for (let i = 0; i < count; i++) {
      now = Math.max(now + 1000, 10_000);
      tuner.report({ summary: { refreshMs: 16.67, ...summary, gpuMs: jitter(summary.gpuMs) } }, mayRaise);
    }
  };
  return { tuner, posted, fired, advice, feed, setNow: (t) => (now = t) };
}

test('Tuner attaches itself to the Settings', () => {
  const settings = fakeSettings();
  const { tuner } = makeTuner(settings);
  assert.equal(settings.attached, tuner);
});

test('at the floor, GPU over budget and fps down for 8 reports: fires once', () => {
  const { feed, fired } = makeTuner(fakeSettings({ taaScale: null }));
  feed(7, { gpuMs: 25, fps: 40 });
  assert.equal(fired.length, 0);
  feed(1, { gpuMs: 25, fps: 40 });
  assert.equal(fired.length, 1);
  feed(20, { gpuMs: 25, fps: 40 });
  assert.equal(fired.length, 1, 'once');
});

test('a user resolution above the floor: never fires (advice instead)', () => {
  const { feed, fired, advice } = makeTuner(fakeSettings({ user: true, scale: 0.7, taaScale: null }));
  feed(30, { gpuMs: 25, fps: 40 });
  assert.equal(fired.length, 0);
  assert.equal(advice.length, 1);
  assert.equal(advice[0].kind, 'slow');
});

test('GPU over budget but the frame rate holds: never fires', () => {
  const { feed, fired } = makeTuner(fakeSettings({ taaScale: null }));
  feed(30, { gpuMs: 17.5, fps: 59 });
  assert.equal(fired.length, 0);
});

test('TAA: its render scale goes down to 50% first (a taa-scale message), then it fires', () => {
  const settings = fakeSettings({ taaScale: 0.67 });
  const { feed, fired, posted } = makeTuner(settings);
  feed(40, { gpuMs: 25, fps: 40 });
  assert.deepEqual(posted.at(-1), { type: 'taa-scale', scale: 0.5 });
  assert.equal(fired.length, 1);
});

test('the phone end to end: tuned down from its 60% start, then fires', () => {
  const settings = fakeSettings({ scale: 0.6, taaScale: null });
  const { feed, fired } = makeTuner(settings);
  feed(20, { refreshMs: 40, gpuMs: null, fps: 25 });
  assert.equal(settings.scale, 0.5);
  assert.equal(fired.length, 1);
});

test('reports still warming up are skipped', () => {
  const settings = fakeSettings({ scale: 1, taaScale: null });
  const { tuner } = makeTuner(settings);
  tuner.report({ status: 'warming up…', summary: { gpuMs: 30, fps: 20 } });
  tuner.report(null);
  assert.equal(settings.scale, 1);
});

test('Auto resets TAA and re-tunes at once, good moment or not', () => {
  const settings = fakeSettings({ scale: 0.8, taaScale: 1 });
  const { tuner, feed, posted, setNow } = makeTuner(settings);
  // Over budget: TAA's scale comes down.
  feed(2, { gpuMs: 18, fps: 50 });
  assert.equal(posted.length, 1);
  // Auto: the mode's own scale again, and the canvas back to the default.
  setNow(20_000);
  tuner.recalibrate();
  assert.deepEqual(posted.at(-1), { type: 'taa-scale', scale: 1 });
  assert.equal(settings.cleared, 1);
  // Not a good moment by the app, but Auto asked: raises at once (on a
  // settled reading).
  setNow(22_500);
  tuner.report({ summary: { gpuMs: 6.01, fps: 60, refreshMs: 16.67 } }, false);
  setNow(23_000);
  tuner.report({ summary: { gpuMs: 6, fps: 60, refreshMs: 16.67 } }, false);
  assert.equal(settings.scale, 1);
});

test('the Settings open is a good moment to raise', () => {
  const settings = fakeSettings({ scale: 0.6, taaScale: null });
  const { tuner, setNow } = makeTuner(settings);
  const report = (t) => {
    setNow(t);
    tuner.report({ summary: { gpuMs: 6 + t / 1e6, fps: 60, refreshMs: 16.67 } }, false);
  };
  report(9_000);
  report(10_000);
  assert.equal(settings.scale, 0.6, 'mid-round: held');
  settings.open = true;
  report(11_000);
  assert.ok(settings.scale > 0.6, `raised to ${settings.scale}`);
});

test('a mode pick waits for its pipelines: reports are ignored until compiled()', () => {
  const settings = fakeSettings({ scale: 1, taaScale: 1 });
  const { tuner, posted, setNow } = makeTuner(settings);
  setNow(10_000);
  tuner.modeChanged();
  // A long compile: the reports still carry the old mode's figures.
  for (let t = 11_000; t <= 20_000; t += 1000) {
    setNow(t);
    tuner.report({ summary: { gpuMs: 25 + t / 1e6, fps: 30, refreshMs: 16.67 } }, false);
  }
  assert.equal(posted.length, 0, 'nothing moved while compiling');
  setNow(21_000);
  tuner.compiled();
  // The gap after compiled() holds too.
  setNow(22_000);
  tuner.report({ summary: { gpuMs: 25, fps: 30, refreshMs: 16.67 } }, false);
  assert.equal(posted.length, 0);
});

test('costChanged(): TAA back at the mode\'s own scale, the default canvas, a fresh start', () => {
  const settings = fakeSettings({ scale: 0.8, taaScale: 0.67 });
  const { tuner, feed, posted, setNow } = makeTuner(settings);
  feed(2, { gpuMs: 20, fps: 45 });
  assert.ok(posted.at(-1).scale < 0.67, 'TAA lowered');
  setNow(30_000);
  tuner.costChanged();
  assert.deepEqual(posted.at(-1), { type: 'taa-scale', scale: 0.67 });
  assert.equal(settings.cleared, 1);
});
