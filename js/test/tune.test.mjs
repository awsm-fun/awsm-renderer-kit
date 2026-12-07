// The auto-tuner's policy (js/tune.js TunePolicy) against the same fixture
// as the crate (fixtures/tune.json), and the page adapter (Tuner) on a fake
// Settings. Run: node --test js/test
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

import { GPU_AIM, OPENING_GRACE_MS, TunePolicy, Tuner, frameBudget, frameInterval } from '../tune.js';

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
      else if (step.do === 'restart') policy.restart(step.now);
      else if (step.do === 'startProven') assert.equal(policy.startProven(), step.expect, `${at} startProven`);
      else if (step.do === 'resized') policy.resized(step.now);
      else if (step.do === 'userChose') policy.userChose(step.now);
      else if (step.do === 'seedPlayRatio') policy.seedPlayRatio(step.ratio);
      else if (step.do === 'resumeTaa') policy.resumeTaa(step.scale);
      else if (step.do === 'playRatio') {
        const got = policy.playRatio();
        if (step.expect === null) assert.equal(got, null, `${at} play ratio`);
        else close(Math.round(got * 1e6) / 1e6, step.expect, `${at} play ratio`);
      }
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
        const out = policy.report(step.now, step.summary, view, Boolean(step.mayRaise), step.context ?? null);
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
  policy.ready(-14_000); // past the raise warm-up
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
  // From the end of the opening grace on (0.1.9: before it, missed frames
  // are warm-up's). `summary` may be a function of the Settings and the
  // messages posted (a frame rate that follows the levers).
  const feed = (count, summary, mayRaise = false) => {
    for (let i = 0; i < count; i++) {
      now = Math.max(now + 1000, OPENING_GRACE_MS);
      const s = typeof summary === 'function' ? summary(settings, posted) : summary;
      tuner.report({ summary: { refreshMs: 16.67, ...s, gpuMs: jitter(s.gpuMs) } }, mayRaise);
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
  // The lowering gains some frame rate (it is the pixels), not enough.
  feed(40, (_, posted) => (posted.length ? { gpuMs: 22, fps: 44 } : { gpuMs: 25, fps: 40 }));
  assert.deepEqual(posted.at(-1), { type: 'taa-scale', scale: 0.5 });
  assert.equal(fired.length, 1);
});

test('the phone end to end: tuned down from its 60% start, then fires', () => {
  const settings = fakeSettings({ scale: 0.6, taaScale: null });
  const { feed, fired } = makeTuner(settings);
  // 25 fps at 60%, 30 at 50%: each lowering gains some, not enough.
  feed(20, (s) => ({ refreshMs: 40, gpuMs: null, fps: s.scale > 0.55 ? 25 : 30 }));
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
  report(15_000);
  report(16_000);
  assert.equal(settings.scale, 0.6, 'mid-round: held');
  settings.open = true;
  report(17_000);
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

// 0.1.9: with no mayRaise, a good moment is no input for INPUT_IDLE_MS; the
// reports are play's.
test('no mayRaise: raises only after INPUT_IDLE_MS without input', () => {
  const listeners = [];
  globalThis.addEventListener = (type, fn) => listeners.push(fn);
  try {
    const settings = fakeSettings({ scale: 0.6, taaScale: null });
    const { tuner, setNow } = makeTuner(settings);
    const report = (t) => {
      setNow(t);
      tuner.report({ summary: { gpuMs: 6 + t / 1e6, fps: 60, refreshMs: 16.67 } });
    };
    report(15_000);
    for (const fn of listeners) fn(); // input, at 15 s
    report(16_000);
    report(17_000);
    assert.equal(settings.scale, 0.6, 'input 1–2 s ago: held');
    report(18_500);
    assert.ok(settings.scale > 0.6, `idle 3.5 s: raised to ${settings.scale}`);
  } finally {
    delete globalThis.addEventListener;
  }
});

// 0.1.9: the adapter's reports start after the opening grace.
function bannerTuner(options) {
  const shown = [];
  const settings = fakeSettings({ taaScale: null });
  let now = 0;
  const tuner = new Tuner({
    settings,
    post: () => {},
    log: () => {},
    banner: { show: (kind, detail) => shown.push({ kind, detail }) },
    now: () => now,
    ...options,
  });
  tuner.ready();
  const feed = (count, mayRaise) => {
    for (let i = 0; i < count; i++) {
      now = Math.max(now + 1000, OPENING_GRACE_MS);
      tuner.report({ summary: { gpuMs: 25 * (i % 2 ? 1.001 : 0.999), fps: 40, refreshMs: 16.67 } }, mayRaise);
    }
  };
  return { shown, feed };
}

test('banner: out of levers with no onStruggling, shown at the next good moment, once', () => {
  const { shown, feed } = bannerTuner();
  feed(20, false);
  assert.equal(shown.length, 0, 'not mid-action');
  feed(1, true);
  assert.equal(shown.length, 1);
  assert.equal(shown[0].kind, 'struggling');
  feed(20, true);
  assert.equal(shown.length, 1, 'once');
});

test('banner: an app that handles onStruggling gets no banner (no two messages)', () => {
  const fired = [];
  const { shown, feed } = bannerTuner({ onStruggling: (f) => fired.push(f) });
  feed(20, true);
  assert.equal(fired.length, 1);
  assert.equal(shown.length, 0);
});

test('banner: false turns it off', () => {
  const { feed } = bannerTuner({ banner: false });
  feed(20, true); // nothing to show, nothing thrown
});

test('banner: a user resolution too heavy, no onAdvice: the slow banner offers Auto', () => {
  const shown = [];
  const settings = fakeSettings({ user: true, scale: 0.9, taaScale: null });
  let now = 0;
  const tuner = new Tuner({ settings, post: () => {}, log: () => {}, banner: { show: (kind, detail) => shown.push({ kind, detail }) }, now: () => now });
  tuner.ready();
  for (let i = 0; i < 6; i++) {
    now = 10_000 + i * 1000;
    tuner.report({ summary: { gpuMs: 20 * (i % 2 ? 1.001 : 0.999), fps: 50, refreshMs: 16.67 } }, true);
  }
  assert.equal(shown.length, 1);
  assert.equal(shown[0].kind, 'slow');
  assert.ok(shown[0].detail.suggested < 0.9);
});

test('banner text: the percentages filled in', async () => {
  const { bannerText, TUNE_BANNER_UI } = await import('../tune-banner.js');
  assert.equal(
    bannerText(TUNE_BANNER_UI, 'slow', { scale: 1.4, suggested: 1.1 }),
    'Your resolution (140%) is too heavy for a steady 60 fps here; about 110% fits.',
  );
  assert.equal(bannerText(TUNE_BANNER_UI, 'struggling', {}), TUNE_BANNER_UI.strugglingText);
});

// ── 0.1.9 review fixes, in the adapter ─────────────────────────────────────

test('a queued slow banner is dropped when the user presses Auto (or picks a scale or mode)', () => {
  const shown = [];
  const settings = fakeSettings({ user: true, scale: 1.4, taaScale: null });
  let now = 0;
  const tuner = new Tuner({ settings, post: () => {}, log: () => {}, now: () => now, banner: { show: (kind) => shown.push(kind) } });
  tuner.ready();
  for (let i = 0; i < 8; i++) {
    now = 10_000 + i * 1000;
    tuner.report({ summary: { gpuMs: 20 * (i % 2 ? 1.001 : 0.999), fps: 50, refreshMs: 16.67 } }, false); // advice, queued mid-play
  }
  settings.user = false;
  tuner.recalibrate();
  now = 30_000;
  tuner.report({ summary: { gpuMs: 8, fps: 60, refreshMs: 16.67 } }, true);
  assert.deepEqual(shown, []);
});

test('banner: once per kind (a slow one does not keep a later struggling one away)', () => {
  const shown = [];
  const settings = fakeSettings({ taaScale: null });
  const tuner = new Tuner({ settings, post: () => {}, log: () => {}, now: () => 0, banner: { show: (kind) => shown.push(kind) } });
  tuner.showBanner('slow', { scale: 1.4, suggested: 1.1 });
  tuner.showBanner('slow', { scale: 1.4, suggested: 1.1 });
  tuner.showBanner('struggling', {});
  assert.deepEqual(shown, ['slow', 'struggling']);
});

test('banner: not while there is input, even at a good moment the app named', () => {
  const listeners = [];
  globalThis.addEventListener = (type, fn) => listeners.push([type, fn]);
  try {
    const shown = [];
    const settings = fakeSettings({ taaScale: null });
    let now = 0;
    const tuner = new Tuner({ settings, post: () => {}, log: () => {}, now: () => now, banner: { show: (kind) => shown.push(kind) } });
    tuner.ready();
    const key = (type) => listeners.filter(([t]) => t === type).forEach(([, fn]) => fn({ type, code: 'KeyW' }));
    key('keydown'); // held from now on
    for (let i = 0; i < 20; i++) {
      now = 10_000 + i * 1000;
      tuner.report({ summary: { gpuMs: 25 * (i % 2 ? 1.001 : 0.999), fps: 40, refreshMs: 16.67 } }, true);
    }
    assert.deepEqual(shown, [], 'a key held: busy, however long ago it went down');
    now = 40_000;
    key('keyup');
    tuner.report({ summary: { gpuMs: 25, fps: 40, refreshMs: 16.67 } }, true);
    now = 41_000;
    tuner.report({ summary: { gpuMs: 25.02, fps: 40, refreshMs: 16.67 } }, true);
    assert.equal(shown.length, 0, 'let go just now');
    now = 44_000;
    tuner.report({ summary: { gpuMs: 25.01, fps: 40, refreshMs: 16.67 } }, true);
    assert.deepEqual(shown, ['struggling']);
  } finally {
    delete globalThis.addEventListener;
  }
});

test("play's cost relative to a menu's is kept across sessions under the app's prefix and scene", () => {
  const store = new Map();
  globalThis.localStorage = { getItem: (k) => store.get(k) ?? null, setItem: (k, v) => store.set(k, v) };
  try {
    const settings = Object.assign(fakeSettings({ scale: 1, taaScale: null }), { prefix: () => 'app_' });
    settings.tuneView = () => ({ scale: settings.scale, minScale: 0.5, step: 0.05, tuneCeiling: 2, ceiling: 2, user: false, taaScale: null, nativePixels: 1536 * 864 });
    let now = 0;
    const tuner = new Tuner({ settings, post: () => {}, log: () => {}, now: () => now, scene: 'night' });
    tuner.ready();
    const feed = (from, to, gpuMs, mayRaise, context) => {
      for (let t = from; t <= to; t += 1000) {
        now = t;
        tuner.report({ summary: { gpuMs: gpuMs * (t % 2000 ? 1.002 : 0.998), fps: 60, refreshMs: 16.68 } }, mayRaise, context);
      }
    };
    feed(3000, 12_000, 8.0, false, 'menu');
    feed(13_000, 24_000, 10.4, false, 'play');
    const stored = store.get('app_tune_play:night');
    assert.ok(stored, 'stored');
    const [ratio] = stored.split(',').map(Number);
    assert.ok(Math.abs(ratio - 1.3) < 0.02, `ratio ${ratio}`);
    // The next session seeds it.
    const next = new TunePolicy();
    next.seedPlayRatio(ratio);
    assert.equal(next.playRatio(), null, 'seeded, not learned');
  } finally {
    delete globalThis.localStorage;
  }
});

// ── Browser findings, 2026-12-05: the display's remembered start ─────────────

function startRig({ taaScale = 0.67, scale = 1, stored = new Map() } = {}) {
  globalThis.localStorage = {
    getItem: (k) => stored.get(k) ?? null,
    setItem: (k, v) => stored.set(k, v),
    removeItem: (k) => stored.delete(k),
  };
  for (const k of stored.keys()) Object.defineProperty(globalThis.localStorage, k, { value: stored.get(k), enumerable: true, configurable: true });
  const state = { scale, taaScale, posted: [] };
  const settings = {
    attachTuner() {},
    isOpen: () => false,
    prefix: () => 'dd_',
    displayKey: () => '1512x982@2',
    tuneView: () => ({ scale: state.scale, minScale: 0.5, step: 0.05, tuneCeiling: 1, ceiling: 1, user: false, taaScale: state.taaScale, nativePixels: 3024 * 1964 }),
    setAutoScale: (s) => (s === state.scale ? null : (state.scale = s)),
    clearAutoScale: () => {},
  };
  let now = 0;
  const tuner = new Tuner({ settings, post: (m) => state.posted.push(m), log: () => {}, now: () => now });
  tuner.ready();
  const report = (t, summary, mayRaise = false) => {
    now = t;
    tuner.report({ summary: { refreshMs: 16.68, ...summary } }, mayRaise);
  };
  return { tuner, state, stored, report };
}

test("a display's last settled start is remembered, and the next session starts from it when lower (no replay of the missed frames)", () => {
  try {
    // Session 1: TAA Quality reads 17 ms at 54 fps; the tuner lowers TAA, then holds.
    const one = startRig();
    for (let t = 1000; t <= 60_000; t += 1000) {
      const low = one.state.posted.length > 0;
      one.report(t, { gpuMs: (low ? 11.8 : 17.0) * (t % 2000 ? 1.002 : 0.998), fps: low ? 60 : 54 });
    }
    const key = 'dd_tune_start:1512x982@2';
    assert.ok(one.stored.get(key), 'remembered');
    const [canvas, taa, budget] = one.stored.get(key).split(',');
    assert.equal(canvas, '1.00');
    assert.ok(Number(taa) < 0.67, `taa ${taa}`);
    assert.equal(budget, '16.67');
    // Session 2, the same display: starts at that TAA scale, posted at the first report.
    const two = startRig({ stored: new Map(one.stored) });
    two.report(1000, { gpuMs: 12, fps: 60 });
    assert.deepEqual(two.state.posted, [{ type: 'taa-scale', scale: Number(taa) }]);
    // Another refresh budget (a 144 Hz display): not resumed.
    const three = startRig({ stored: new Map(one.stored) });
    three.report(1000, { gpuMs: 12, fps: 72, refreshMs: 6.94 });
    assert.deepEqual(three.state.posted, []);
  } finally {
    delete globalThis.localStorage;
  }
});

test('a remembered start never starts higher than the default, and Auto forgets it', () => {
  try {
    const stored = new Map([['dd_tune_start:1512x982@2', `1.40,,16.68,${Date.now()}`]]);
    const rig = startRig({ taaScale: null, scale: 1, stored });
    rig.report(1000, { gpuMs: 8, fps: 60 });
    assert.equal(rig.state.scale, 1, 'not above the default from memory');
    rig.tuner.recalibrate();
    assert.equal(rig.stored.size, 0, 'Auto forgets');
  } finally {
    delete globalThis.localStorage;
  }
});

// ── Browser findings, 2026-12-07: the opening is warm-up, not cost ───────────
//
// Dreidel Derby, M1 Max, 1512x982 dpr 2: every load opened at ~55 fps reading
// ~16.97 ms whatever the scale, and the remembered start ratcheted down a step
// a load (1.00,0.50 → 0.85,0.50 → 0.75,0.50). The rig's frame: 16.97 ms at
// 55 fps until the GPU steps up 12 s in; then 3 + 1.875 × MP × taa² ms (8 ms
// at TAA 67%) at 60 fps.
function warmLoad(rig, { to = 60_000, mayRaise = false, warmUntil = 12_000 } = {}) {
  for (let t = 1000; t <= to; t += 1000) {
    const taa = rig.state.posted.at(-1)?.scale ?? rig.state.taaScale;
    const ms = t < warmUntil ? 16.97 : 3 + (1.875 * 3024 * 1964 * rig.state.scale ** 2 * taa ** 2) / 1e6;
    rig.report(t, { gpuMs: ms * (t % 2000 ? 1.002 : 0.998), fps: t < warmUntil ? 55 : 60 }, mayRaise);
  }
}

const START_KEY = 'dd_tune_start:1512x982@2';

test('the 2026-12-07 ratchet: a slow opening lowers nothing and remembers nothing lower', () => {
  try {
    const one = startRig();
    warmLoad(one);
    assert.deepEqual(one.state.posted, [], 'TAA untouched');
    assert.equal(one.state.scale, 1, 'the canvas untouched');
    const [canvas, taa] = one.stored.get(START_KEY).split(',');
    assert.deepEqual([canvas, taa], ['1.00', ''], 'the start remembered is the default');
    // The next load from it: nothing to resume, nothing lowered.
    const two = startRig({ stored: new Map(one.stored) });
    warmLoad(two);
    assert.deepEqual(two.state.posted, []);
    assert.equal(two.state.scale, 1);
  } finally {
    delete globalThis.localStorage;
  }
});

test('a start remembered before the fix (TAA 50%) resumes, does not ratchet, and the figures take it back up', () => {
  try {
    const stored = new Map([[START_KEY, `1.00,0.50,16.67,${Date.now()}`]]);
    const rig = startRig({ stored });
    warmLoad(rig, { mayRaise: true });
    assert.deepEqual(rig.state.posted[0], { type: 'taa-scale', scale: 0.5 }, 'resumed');
    assert.ok(rig.state.posted.slice(1).every((m) => m.scale > 0.5), `never lower: ${JSON.stringify(rig.state.posted)}`);
    assert.equal(rig.state.posted.at(-1).scale, 0.67, 'back at the mode\'s own');
    assert.equal(rig.state.scale, 1, 'the canvas untouched');
    assert.equal(rig.stored.get(START_KEY).split(',')[1], '0.67', 'the raised start remembered');
  } finally {
    delete globalThis.localStorage;
  }
});

test('a resumed start (85%, TAA 50%) with a slow opening and no good moment: no change, and not stored again (its 30 days run on)', () => {
  try {
    const value = `0.85,0.50,16.67,${Date.now() - 86_400_000}`;
    const rig = startRig({ stored: new Map([[START_KEY, value]]) });
    warmLoad(rig, { to: 90_000 });
    assert.deepEqual(rig.state.posted, [{ type: 'taa-scale', scale: 0.5 }], 'only the resume');
    assert.equal(rig.state.scale, 0.85);
    assert.equal(rig.stored.get(START_KEY), value, 'the same start, the same time');
  } finally {
    delete globalThis.localStorage;
  }
});

test('a lowering is remembered only once proven: a frame still over budget once warm lowers TAA, gains, holds, and is stored', () => {
  try {
    const rig = startRig();
    // 20 ms at TAA 67% (48 fps); at 50%, 12.9 ms and 60 fps.
    for (let t = 1000; t <= 60_000; t += 1000) {
      const low = rig.state.posted.length > 0;
      const warm = t < 12_000;
      rig.report(t, { gpuMs: (warm ? 16.97 : low ? 12.9 : 20) * (t % 2000 ? 1.002 : 0.998), fps: warm ? 55 : low ? 60 : 48 });
    }
    assert.deepEqual(rig.state.posted, [{ type: 'taa-scale', scale: 0.5 }]);
    assert.equal(rig.stored.get(START_KEY).split(',').slice(0, 2).join(','), '1.00,0.50');
  } finally {
    delete globalThis.localStorage;
  }
});
