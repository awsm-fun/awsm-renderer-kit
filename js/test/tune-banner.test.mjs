// js/tune-banner.js against a stub of the few DOM pieces it touches.
// Run: node --test js/test
import { test, beforeEach } from 'node:test';
import assert from 'node:assert/strict';

import { TUNE_BANNER_CSS, TuneBanner } from '../tune-banner.js';

class FakeElement {
  #listeners = {};
  children = [];
  attributes = {};
  hidden = false;
  textContent = '';
  className = '';
  id = '';
  style = {
    zIndex: '',
    display: '',
    removeProperty(name) {
      this[name] = '';
    },
  };
  constructor(tag) {
    this.tag = tag;
  }
  addEventListener(type, listener) {
    (this.#listeners[type] ??= []).push(listener);
  }
  dispatch(type, event = {}) {
    for (const listener of this.#listeners[type] ?? []) listener({ type, stopPropagation() {}, ...event });
  }
  setAttribute(name, value) {
    this.attributes[name] = value;
  }
  append(...nodes) {
    this.children.push(...nodes);
  }
  prepend(node) {
    this.children.unshift(node);
  }
  find(className) {
    if (this.className.split(' ').includes(className)) return this;
    for (const child of this.children) {
      const found = child.find?.(className);
      if (found) return found;
    }
    return null;
  }
}

let calls;
let settings;

beforeEach(() => {
  calls = [];
  const head = new FakeElement('head');
  const body = new FakeElement('body');
  globalThis.document = {
    head,
    body,
    createElement: (tag) => new FakeElement(tag),
    getElementById: (id) => head.children.find((child) => child.id === id) ?? null,
  };
  settings = { open: () => calls.push('open'), useAuto: () => calls.push('useAuto') };
});

test('slow: the percentages (after it shows, in a live region apart from the buttons), Use Auto, which presses Auto and hides it', async () => {
  const banner = new TuneBanner({ settings });
  const done = banner.show('slow', { scale: 1.4, suggested: 1.1 });
  const root = document.body.children[0];
  assert.equal(root.className, 'tune-banner');
  assert.equal(root.hidden, false);
  assert.equal(root.style.zIndex, '24');
  assert.equal(root.attributes.role, undefined);
  const text = root.find('tune-banner-text');
  assert.equal(text.attributes.role, 'status');
  assert.equal(text.textContent, '', 'not yet: the region is shown first');
  await done;
  assert.match(text.textContent, /140%.*110%/);
  assert.equal(root.find('tune-banner-actions').attributes.role, undefined);
  const action = root.find('tune-banner-action');
  assert.equal(action.textContent, 'Use Auto');
  action.dispatch('click');
  assert.deepEqual(calls, ['useAuto']);
  assert.equal(root.hidden, true);
  assert.equal(root.style.display, 'none');
});

test('struggling: Settings opens them; Dismiss and Escape hide; the look is added once, words overridable', async () => {
  const container = new FakeElement('div');
  const keys = [];
  const ups = [];
  globalThis.addEventListener = (type, fn, options) => {
    assert.equal(options?.capture, true, 'ahead of the page');
    (type === 'keydown' ? keys : ups).push(fn);
  };
  const banner = new TuneBanner({ settings, container, strugglingText: 'Too slow here.' });
  banner.show('struggling', { gpuMs: 25, fps: 40, budget: 16.7 });
  await banner.show('struggling', { gpuMs: 25, fps: 40, budget: 16.7 });
  assert.equal(document.head.children.length, 1);
  assert.equal(document.head.children[0].textContent, TUNE_BANNER_CSS);
  const root = container.children[0];
  assert.equal(container.children.length, 1, 'built once');
  assert.equal(root.find('tune-banner-text').textContent, 'Too slow here.');
  root.find('tune-banner-action').dispatch('click');
  assert.deepEqual(calls, ['open']);
  banner.show('struggling', {});
  assert.equal(banner.isShown(), true);
  root.find('tune-banner-dismiss').dispatch('click');
  assert.equal(banner.isShown(), false);
  banner.show('struggling', {});
  const stopped = [];
  const press = (list, extra = {}) => {
    const event = { key: 'Escape', code: 'Escape', preventDefault() {}, stopImmediatePropagation: () => stopped.push(extra.type), ...extra };
    for (const fn of list) fn(event);
  };
  press(keys, { type: 'down' });
  assert.equal(banner.isShown(), false, 'Escape');
  press(ups, { type: 'up' });
  assert.deepEqual(stopped, ['down', 'up'], 'neither the Escape nor its keyup reaches the page');
  // Hidden: the next Escape is the page's.
  press(keys, { type: 'down2' });
  press(ups, { type: 'up2' });
  assert.deepEqual(stopped, ['down', 'up']);
  // Enter on its button: down and up stay in it.
  const inside = [];
  for (const type of ['keydown', 'keyup']) root.dispatch(type, { key: 'Enter', stopPropagation: () => inside.push(type) });
  assert.deepEqual(inside, ['keydown', 'keyup']);
  delete globalThis.addEventListener;
});
