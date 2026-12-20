// node --test Desktop/openarc-webview/tests/*.mjs
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import vm from 'node:vm';

const source = readFileSync(new URL('../src/webview2_shortcuts.js', import.meta.url), 'utf8');
function page() {
  const tasks = [], listeners = {};
  const context = {
    document: { hasFocus: () => true },
    addEventListener(name, listener) { listeners[name] = listener; },
    setTimeout(fn, delay) { tasks.push({fn, delay}); },
  };
  const read = vm.runInNewContext(source, context);
  function key(options = {}) {
    const e = {
      key: ',', keyCode: 188, ctrlKey: true, isTrusted: true, defaultPrevented: false,
      getModifierState: () => false, composedPath: () => [], ...options,
    };
    listeners.keydown(e);
    return e;
  }
  function tick(time = 0) {
    for (const task of [...tasks]) {
      if (task.delay <= time) {
        tasks.splice(tasks.indexOf(task), 1);
        task.fn();
      }
    }
  }
  return { key, read, tick, listeners, context };
}

test('WebView2 keydown can run before or after the native request, once only', async () => {
  for (const before of [true, false]) {
    const { key, read, tick } = page();
    if (before) { key(); tick(); }
    const answer = read(188, 2);
    if (!before) { key(); tick(); }
    assert.equal(await answer, true);
    const duplicate = read(188, 2);
    tick(200);
    assert.equal(await duplicate, false);
  }
});

test('an unrelated keydown before the native request cannot consume the next shortcut', async () => {
  for (const previous of [{ key: 'a', keyCode: 65 }, { shiftKey: true }]) {
    for (const settled of [true, false]) {
      const { key, read, tick } = page();
      key(previous);
      if (settled) tick();
      const answer = read(188, 2);
      tick(); // The previous keydown can finish while the native request waits.
      key();
      tick();
      assert.equal(await answer, true);
      const duplicate = read(188, 2);
      tick(200);
      assert.equal(await duplicate, false);
    }
  }
});

test('a late request cannot replay the first of two keydowns or swallow the second', async () => {
  for (const secondRequested of [false, true]) {
    const { key, read, tick } = page();
    key({ key: 'a', keyCode: 65 });
    tick();
    key();
    tick();
    const late = read(65, 2);
    const current = secondRequested && read(188, 2);
    tick(200);
    assert.equal(await late, false);
    if (secondRequested) assert.equal(await current, true);
  }
});

test('a different keydown after a request cancels it before the shortcut repeats', async () => {
  const { key, read, tick } = page();
  const pending = read(188, 2);
  key({ key: 'a', keyCode: 65 });
  tick();
  key();
  tick();
  tick(200);
  assert.equal(await pending, false);
});

test('a page can consume an accelerator after the capture handler runs', async () => {
  const { key, read, tick } = page();
  const answer = read(188, 2);
  key().defaultPrevented = true;
  tick();
  assert.equal(await answer, false);
  key();
  tick();
  assert.equal(await read(188, 2), true);
});

test('synthetic events, wrong keys, IME, AltGr and editable Ctrl+Alt stay on the page', async () => {
  for (const options of [
    { isTrusted: false }, { keyCode: 187 }, { shiftKey: true }, { isComposing: true },
    { getModifierState: name => name === 'AltGraph' },
    { altKey: true, composedPath: () => [{ isContentEditable: true }] },
    { altKey: true, composedPath: () => [{ matches: () => true }] },
  ]) {
    const { key, read, tick } = page();
    const answer = read(188, options.altKey ? 6 : 2);
    key(options);
    tick(200);
    assert.equal(await answer, false);
  }
});

test('a late request cannot act on a stale, hidden or unfocused page', async () => {
  for (const reason of ['blur', 'pagehide', 'unfocused', 'expired']) {
    const { read, key, listeners, context, tick } = page();
    key();
    if (reason === 'unfocused') context.document.hasFocus = () => false;
    else if (reason === 'expired') tick(200);
    else listeners[reason]();
    tick();
    const answer = read(188, 2);
    tick(200);
    assert.equal(await answer, false);
  }
});

test('Ctrl+Alt+N outside editable fields, Escape and function keys reach the host', async () => {
  const { read, key, tick } = page();
  for (const [name, code, flags] of [['n', 78, 6], ['Escape', 27, 0], ['F3', 114, 1]]) {
    key({key: name, keyCode: code, ctrlKey: !!(flags & 2), altKey: !!(flags & 4), shiftKey: !!(flags & 1)});
    tick();
    assert.equal(await read(code, flags), true);
  }
});
