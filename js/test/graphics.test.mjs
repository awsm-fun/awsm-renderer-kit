// The parts of js/graphics.js that need no browser. Its words and look are compared with the crate's by a Rust test.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { addressAfterChoice, baseOf, changesFrom, costOf, drawing, drawingChoice, drawingQuery, forgetChoices, reportText } from '../graphics.js';

test('the address of the worker', () => {
  assert.equal(drawingQuery({ forward: false, prepass: false }), '');
  assert.equal(drawingQuery({ forward: true, prepass: false }), '?forward');
  assert.equal(drawingQuery({ forward: true, prepass: true }), '?forward&prepass');
});

test('how it is drawn: the address, then what was chosen, then the default', () => {
  const how = (search, kept = {}, forwardByDefault = false) =>
    drawing({ prefix: 'x_', query: new URLSearchParams(search), stored: (key) => kept[key] ?? null, forwardByDefault });
  assert.deepEqual(how(''), { forward: false, prepass: false });
  assert.deepEqual(how('', {}, true), { forward: true, prepass: false });
  assert.deepEqual(how('', { x_forward: '0' }, true), { forward: false, prepass: false });
  assert.deepEqual(how('', { x_forward: '1', x_prepass: '1' }), { forward: true, prepass: true });
  assert.deepEqual(how('visibility', { x_forward: '1', x_prepass: '1' }), { forward: false, prepass: false });
  assert.deepEqual(how('forward&prepass'), { forward: true, prepass: true });
  assert.deepEqual(how('prepass'), { forward: false, prepass: false }, 'depth first is for forward only');
});

test('a choice in the panel is not undone by the address', () => {
  assert.equal(addressAfterChoice('http://x/?reset&forward&stats=1&prepass#a'), 'http://x/?stats=1#a');
  assert.equal(addressAfterChoice('http://x/?visibility'), 'http://x/');
});

test('a choice on a visit to ?forward keeps the rest of what is drawn', () => {
  assert.deepEqual(drawingChoice('prepass', true, { forward: true, prepass: false }), { forward: true, prepass: true });
  assert.deepEqual(drawingChoice('prepass', false, { forward: true, prepass: true }), { forward: true, prepass: false });
  assert.deepEqual(drawingChoice('forward', false, { forward: true, prepass: false }), { forward: false });
});

test('stored changes: unknown names and other types are left out', () => {
  assert.deepEqual(changesFrom('{"bloom":true,"haze":"yes","gone":true}'), { bloom: true });
  assert.deepEqual(changesFrom(null), {});
  assert.deepEqual(changesFrom('{oops'), {});
  assert.deepEqual(changesFrom('{"fence":false}', ['fence']), { fence: false }, "an app's own switch");
});

test('a cost is the middle one of the rounds, with half of what lies between them', () => {
  const pairs = [[10, 8], [12, 7], [10, 9]].map((pair) => pair.map((gpuMs) => ({ gpuMs })));
  assert.deepEqual(costOf(pairs, true), { cost: 2, error: 2 });
  assert.equal(costOf(pairs, false).cost, -2);
  assert.equal(costOf([[{ frameMs: 20 }, { frameMs: 16 }]], true).cost, 4, 'frame lengths, where the GPU is not timed');
});

test('the report has the most expensive first, and noise apart', () => {
  const text = reportText({
    title: 'Game',
    about: [['drawn', 'forward']],
    base: { gpuMs: 9, cpuMs: 1, frameMs: 16.7, range: [8.5, 12] },
    rows: [
      { label: 'Shadows', on: true, cost: 0.2, error: 0.1 },
      { label: 'Haze', on: true, cost: 2.6, error: 3 },
      { label: 'Beams', on: false, cost: 4, error: 0.5 },
    ],
    probes: [{ label: 'Half as wide', cost: 3, error: 0.1, asSet: 8.9 }],
  });
  const at = (word) => text.indexOf(word);
  assert.ok(at('Beams') < at('Shadows') && at('Shadows') < at('noise') && at('noise') < at('Haze'), text);
  assert.match(text, /Beams +\+4\.00 ±0\.50 +\(off/);
  assert.match(text, /as set, GPU +9\.00 ms \(8\.50 to 12\.00 along the way\)/);
  assert.match(text, /Half as wide +3\.00 ms ±0\.10 +\(as set, in turns with it: 8\.90 ms\)/);
});

test('the total is the middle one of all the times it was measured, not the first', () => {
  const all = [18, 7, 7.5, 7.2, 7.1].map((gpuMs) => ({ gpuMs, cpuMs: 1, frameMs: 16.7 }));
  assert.deepEqual(baseOf(all), { gpuMs: 7.2, cpuMs: 1, frameMs: 16.7, range: [7, 18] });
  const untimed = [{ gpuMs: null, cpuMs: 1, frameMs: 20 }, { gpuMs: null, cpuMs: 1, frameMs: 16 }];
  assert.deepEqual(baseOf(untimed), { gpuMs: null, cpuMs: 1, frameMs: 20, range: [16, 20] }, 'where the GPU is not timed');
});

test('a lost GPU: all that was chosen is forgotten, and nothing else', (t) => {
  const kept = new Map([['x_graphics', '{"beams":true}'], ['x_forward', '0'], ['x_aa', 'smaa'], ['y_graphics', '{}']]);
  globalThis.window = { localStorage: { getItem: (key) => kept.get(key) ?? null, removeItem: (key) => kept.delete(key) } };
  t.after(() => delete globalThis.window);
  assert.equal(forgetChoices('x_'), true);
  assert.deepEqual([...kept.keys()], ['x_aa', 'y_graphics']);
  assert.equal(forgetChoices('x_'), false, 'there was nothing left');
});
