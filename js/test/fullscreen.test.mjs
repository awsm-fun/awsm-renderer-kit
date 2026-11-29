// js/fullscreen.js against a stub of the few DOM pieces it touches.
// Run: node --test js/test
import { test, beforeEach } from 'node:test';
import assert from 'node:assert/strict';

class FakeTarget {
  #listeners = {};
  addEventListener(type, listener) {
    (this.#listeners[type] ??= []).push(listener);
  }
  dispatch(type, event = {}) {
    for (const listener of this.#listeners[type] ?? []) listener({ type, ...event });
  }
}

class FakeElement extends FakeTarget {
  attributes = {};
  style = { removeProperty() {}, set display(value) {}, get display() { return ''; } };
  hidden = false;
  isContentEditable = false;
  constructor(field = false) {
    super();
    this.field = field;
  }
  setAttribute(name, value) {
    this.attributes[name] = value;
  }
  closest() {
    return this.field ? this : null;
  }
}

let requests;
let exits;
let page;

beforeEach(() => {
  requests = [];
  exits = 0;
  const root = new FakeElement();
  root.requestFullscreen = (options) => {
    requests.push(options);
    page.document.fullscreenElement = root;
    page.document.dispatch('fullscreenchange');
    return Promise.resolve();
  };
  const document = Object.assign(new FakeTarget(), {
    fullscreenEnabled: true,
    fullscreenElement: null,
    documentElement: root,
    exitFullscreen() {
      exits += 1;
      document.fullscreenElement = null;
      document.dispatch('fullscreenchange');
      return Promise.resolve();
    },
  });
  page = { document, window: new FakeTarget() };
  globalThis.document = document;
  globalThis.window = page.window;
  globalThis.Element = FakeElement;
});

const load = () => import(`../fullscreen.js?${Math.random()}`);
const key = (code, extra = {}) => ({ code, repeat: false, target: null, preventDefault() {}, ...extra });

test('the button toggles, asks to hide the browser UI, and tracks aria-pressed', async () => {
  const { installFullscreen } = await load();
  const button = new FakeElement();
  const changes = [];
  installFullscreen({ button, onChange: (active, { byPage }) => changes.push([active, byPage]) });
  assert.equal(button.attributes['aria-pressed'], 'false');
  assert.equal(button.hidden, false);

  button.dispatch('click');
  assert.deepEqual(requests, [{ navigationUI: 'hide' }]);
  assert.equal(button.attributes['aria-pressed'], 'true');

  button.dispatch('click');
  assert.equal(exits, 1);
  assert.equal(button.attributes['aria-pressed'], 'false');
  assert.deepEqual(changes, [
    [true, true],
    [false, true],
  ]);
});

test('F toggles; modifiers, repeats and typing do not', async () => {
  const { installFullscreen } = await load();
  installFullscreen();
  for (const event of [
    key('KeyF', { metaKey: true }),
    key('KeyF', { shiftKey: true }),
    key('KeyF', { repeat: true }),
    key('KeyF', { target: new FakeElement(true) }),
    key('KeyG'),
  ]) {
    page.window.dispatch('keydown', event);
  }
  assert.equal(requests.length, 0);
  page.window.dispatch('keydown', key('KeyF'));
  assert.equal(requests.length, 1);
});

test('a page that cannot go fullscreen hides the button and ignores F', async () => {
  page.document.fullscreenEnabled = false;
  const { installFullscreen } = await load();
  const button = new FakeElement();
  installFullscreen({ button });
  assert.equal(button.hidden, true);
  page.window.dispatch('keydown', key('KeyF'));
  assert.equal(requests.length, 0);
});

test('leaving by Escape (the browser) still reports the change', async () => {
  const { installFullscreen, toggleFullscreen } = await load();
  const changes = [];
  installFullscreen({ onChange: (active, { byPage }) => changes.push([active, byPage]) });
  await toggleFullscreen();
  // The browser exits on its own: no exitFullscreen() from the page.
  page.document.fullscreenElement = null;
  page.document.dispatch('fullscreenchange');
  assert.deepEqual(changes, [
    [true, true],
    [false, false],
  ]);
});
