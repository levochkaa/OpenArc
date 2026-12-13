// node --test Desktop/openarc-webview/tests/share-navigation.mjs
// Exercise the listeners shipped to WebView2 without opening a web view or contacting a server.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import vm from 'node:vm';

const rust = readFileSync(new URL('../src/webview2.rs', import.meta.url), 'utf8');
function script(name) {
  const start = 'const ' + name + ': &str = r#"';
  assert.ok(rust.includes(start));
  return new vm.Script(rust.split(start)[1].split('"#;')[0]);
}
const childGuard = script('BLOCK_CHILD_SHARE');
const topGuard = script('SHARE_CLICKS');
const share = 'openarc://share/PairTest29';

class HTMLAnchorElement {
  constructor(href, target) {
    this.href = href;
    this.target = target;
  }
  hasAttribute(name) { return name === 'download' && this.download; }
  getAttribute(name) { return name === 'target' ? this.target : null; }
}

function documentWithListeners(parent) {
  const listeners = {};
  let now = 0;
  const context = vm.createContext({
    HTMLAnchorElement,
    document: { querySelector: () => null },
    navigator: { userActivation: { isActive: true } },
    performance: { now: () => now },
    addEventListener(name, listener) { (listeners[name] ??= []).push(listener); },
  });
  context.window = context;
  context.top = parent ?? context;
  childGuard.runInContext(context);
  const read = topGuard.runInContext(context);
  function dispatch(name, event) {
    for (const listener of listeners[name] ?? []) listener(event);
  }
  function click(href = share, target = '_self', options = {}) {
    const anchor = new HTMLAnchorElement(href, target);
    const event = {
      button: 0, isTrusted: true, defaultPrevented: false,
      composedPath: () => [{}, anchor],
      preventDefault() { this.defaultPrevented = true; },
      ...options,
    };
    dispatch('click', event);
    return { event, anchor };
  }
  return { context, click, read, dispatch, advance: ms => { now += ms; } };
}

test('a trusted child click cannot authorize a share, including _top and newly created frames', () => {
  const root = documentWithListeners();
  for (const target of ['_self', '_top', '_parent', 'named']) {
    const child = documentWithListeners(root.context);
    assert.equal(child.read, undefined);
    assert.equal(child.click(share, target).event.defaultPrevented, true);
    assert.equal(child.click('https://example.org/', target).event.defaultPrevented, false);
    assert.equal(root.read(), '');
  }
});

test('WebView2 may consume activation before reading a genuine top-level click, once', () => {
  const root = documentWithListeners();
  for (const target of ['', '_self', '_top', '_parent']) {
    root.context.navigator.userActivation.isActive = true;
    assert.equal(root.click(share, target).event.defaultPrevented, false);
    root.context.navigator.userActivation.isActive = false;
    assert.equal(root.read(), share);
    assert.equal(root.read(), '');
  }
  root.click();
  assert.equal(root.read(), '');
});

test('no authorization for a cancelled, modified, retargeted, synthetic or stale click', () => {
  const root = documentWithListeners();
  for (const options of [{ isTrusted: false }, { ctrlKey: true }, { button: 1 }]) {
    root.click(share, '_self', options);
    assert.equal(root.read(), '');
  }
  root.click().event.preventDefault();
  assert.equal(root.read(), '');
  root.click().anchor.href = 'https://example.org/';
  assert.equal(root.read(), '');
  root.click(share, '_blank');
  assert.equal(root.read(), '');
  for (const event of ['keydown', 'pointerdown', 'pagehide', 'blur']) {
    root.click();
    root.dispatch(event);
    assert.equal(root.read(), '');
  }
  root.click();
  root.advance(1001);
  assert.equal(root.read(), '');
});
