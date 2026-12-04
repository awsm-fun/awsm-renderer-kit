// The JS twin of the resolution policy against the same fixture as the
// crate (generated from the policy the templates shipped before the kit).
// Run: node --test js/test
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

import {
  ResolutionState,
  backingSize,
  defaultScale,
  initialAa,
  parseStoredScale,
  pickDefault,
  pickDefaultAt,
  resolutionLabel,
  scaleCeiling,
} from '../settings.js';

const fixture = JSON.parse(
  readFileSync(fileURLToPath(new URL('../../fixtures/resolution.json', import.meta.url)), 'utf8'),
);

// ResolutionPolicy::default(), as the worker's `settings-options` sends it.
const POLICY = {
  minScale: 0.5,
  maxScale: 1.0,
  step: 0.05,
  pixelBudget: 2_800_000,
  minEffectiveDpr: 1,
  coarseStart: 0.6,
  softwareStart: 0.5,
  maxTexture: 8192,
};

const close = (a, b, what) => assert.ok(Math.abs(a - b) < 1e-9, `${what}: ${a} != ${b}`);

test('default scale matches the fixture', () => {
  for (const c of fixture.defaultScale) {
    const policy = { ...POLICY, pixelBudget: c.pixelBudget ?? POLICY.pixelBudget };
    const got = defaultScale(policy, c.cssW, c.cssH, c.dpr, { coarse: !!c.coarse, software: !!c.software });
    close(got, c.scale, JSON.stringify(c));
  }
});

test('backing size matches the fixture', () => {
  for (const c of fixture.backing) {
    const { width, height } = backingSize(c.nativeW, c.nativeH, c.scale, c.maxTexture);
    assert.deepEqual([width, height], c.size, JSON.stringify(c));
  }
});

test('state sequences match the fixture', () => {
  for (const c of fixture.state) {
    const storedPixels = c.legacyStored ? Number.NaN : (c.storedPixels ?? c.nativeW * c.nativeH);
    const policy = { ...POLICY, pixelBudget: c.pixelBudget ?? POLICY.pixelBudget };
    const state = new ResolutionState(policy, c.nativeW, c.nativeH, c.dpr, { coarse: !!c.coarse }, c.stored, storedPixels);
    c.steps.forEach((step, index) => {
      const at = `${c.name} step ${index}`;
      if (step.do === 'expect') {
        close(state.scale, step.scale, `${at} scale`);
        const { width, height } = state.backing();
        assert.deepEqual([width, height], step.size, `${at} size`);
        if (step.user !== undefined) assert.equal(state.isUser(), step.user, `${at} user`);
        if (step.ceiling !== undefined) close(state.ceiling, step.ceiling, `${at} ceiling`);
        if (step.tuneCeiling !== undefined) close(state.tuneCeiling, step.tuneCeiling, `${at} tune ceiling`);
      } else if (step.do === 'useAuto') {
        assert.equal(state.useAuto(), step.changed, `${at} changed`);
      } else if (step.do === 'resize') {
        state.resized(step.nativeW, step.nativeH, step.dpr);
      } else if (step.do === 'gpuInfo') {
        assert.equal(state.gpuInfo(step), step.lowered, `${at} lowered`);
      } else if (step.do === 'slider') {
        state.setPercent(step.percent);
      } else if (step.do === 'autoScale') {
        const applied = state.setAutoScale(step.scale);
        if (step.applied === null) assert.equal(applied, null, `${at} applied`);
        else close(applied, step.applied, `${at} applied`);
      } else if (step.do === 'clearAutoScale') {
        assert.equal(state.clearAutoScale(), step.changed, `${at} changed`);
      } else {
        assert.fail(`${at}: unknown step ${step.do}`);
      }
    });
  }
});

test('stored scales', () => {
  assert.equal(parseStoredScale(POLICY, '0.80'), 0.8);
  assert.equal(parseStoredScale(POLICY, '0.3'), 0.5);
  assert.equal(parseStoredScale(POLICY, '1.40'), 1.4);
  assert.equal(parseStoredScale(POLICY, '7'), 2);
  assert.equal(parseStoredScale(POLICY, 'x'), null);
  assert.equal(parseStoredScale(POLICY, null), null);
});

test('initial mode: ?aa=, then stored, then the device default', () => {
  const options = {
    modes: ['off', 'smaa', 'msaa', 'taa', 'taa-quality', 'taa-balanced', 'taa-performance'].map((id) => ({ id })),
    defaults: { desktop: 'taa', coarse: 'off', software: 'off' },
  };
  const desktop = { coarse: false, software: false };
  assert.deepEqual(initialAa(options, desktop, null, null), { mode: 'taa', source: 'default' });
  assert.deepEqual(initialAa(options, { coarse: true }, null, null), { mode: 'off', source: 'default' });
  assert.deepEqual(initialAa(options, { software: true }, null, null), { mode: 'off', source: 'default' });
  assert.deepEqual(initialAa(options, desktop, 'msaa', null), { mode: 'msaa', source: 'stored' });
  assert.deepEqual(initialAa(options, desktop, 'msaa', 'taa-quality'), { mode: 'taa-quality', source: 'url' });
  assert.deepEqual(initialAa(options, desktop, 'msaa8', 'fxaa'), { mode: 'taa', source: 'default' });
  assert.equal(pickDefault(options.defaults, { coarse: true, software: true }), 'off');
});

test('the ceiling by density and device (the crate\'s ceiling_by_density_and_device)', () => {
  const at = (w, h, dpr, device) => scaleCeiling(POLICY, w, h, dpr, 8192, device);
  close(at(1536, 864, 1), 2, '1x');
  close(at(1920, 1080, 1.25), 1.6, '1.25x');
  close(at(2400, 1600, 1.5), 1.3, '1.5x');
  close(at(3024, 1964, 2), 1, '2x');
  close(at(1000, 800, 3), 1, '3x');
  close(at(3840, 2160, 1), 1.35, '16 MP cap (4K)');
  close(at(5120, 2880, 1), 1, '16 MP cap (5K)');
  close(at(2560, 1440, 1), 2, '1440p fits');
  close(at(800, 600, 1, { coarse: true }), 1, 'touch');
  close(at(800, 600, 1, { software: true }), 1, 'software');
});

test('the desktop default by density: no upscaling preset under 1.5', () => {
  const defaults = { desktop: 'taa-quality', coarse: 'off', software: 'off' };
  assert.equal(pickDefaultAt(defaults, {}, 2), 'taa-quality');
  assert.equal(pickDefaultAt(defaults, {}, 1.5), 'taa-quality');
  assert.equal(pickDefaultAt(defaults, {}, 1.25), 'taa');
  assert.equal(pickDefaultAt(defaults, { coarse: true }, 1), 'off');
  const options = {
    modes: ['off', 'msaa', 'taa', 'taa-quality'].map((id) => ({ id })),
    defaults,
  };
  assert.deepEqual(initialAa(options, {}, null, null, 1), { mode: 'taa', source: 'default' });
  assert.deepEqual(initialAa(options, {}, null, null, 2), { mode: 'taa-quality', source: 'default' });
  assert.deepEqual(initialAa(options, {}, 'taa-quality', null, 1), { mode: 'taa-quality', source: 'stored' });
  const noTaa = { ...options, modes: ['msaa', 'taa-quality'].map((id) => ({ id })) };
  assert.deepEqual(initialAa(noTaa, {}, null, null, 1), { mode: 'taa-quality', source: 'default' });
});

test('the resolution label', () => {
  assert.equal(resolutionLabel(100, true), 'Resolution — Auto · 100%');
  assert.equal(resolutionLabel(140, true), 'Resolution — Auto · 140%');
  assert.equal(resolutionLabel(80, false), 'Resolution — 80%');
});
