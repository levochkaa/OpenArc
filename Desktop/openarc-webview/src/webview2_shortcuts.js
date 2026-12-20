// The native accelerator and its keydown can arrive in either order. Pair them
// once, after the page has had a chance to preventDefault. Never send typed
// text, a target, or an action id to the host.
(() => {
  let press, pending;
  const clear = () => {
    press = null;
    pending?.resolve(false);
    pending = null;
  };
  addEventListener('blur', clear);
  addEventListener('pagehide', clear);
  const sameShortcut = (a, b) => a.code === b.code && a.flags === b.flags;
  const match = () => {
    // A different key already on the page may precede this accelerator's keydown.
    if (!press || press.passed === undefined || !pending || !sameShortcut(press, pending)) return;
    pending.resolve(press.passed && document.hasFocus());
    press = pending = null;
  };
  addEventListener('keydown', e => {
    if (!e.isTrusted || ['Control', 'Alt', 'Meta', 'Shift'].includes(e.key)) return;
    if (e.isComposing || e.keyCode === 229 || e.getModifierState('AltGraph')
        || (e.altKey && e.ctrlKey && e.composedPath().some(n =>
          n.isContentEditable || n.matches?.('input, textarea, select')))
        || !(e.ctrlKey || e.altKey || e.metaKey || e.key === 'Escape' || /^F\d+$/.test(e.key))) {
      clear();
      return;
    }
    const flags = +e.shiftKey | (e.ctrlKey << 1) | (e.altKey << 2) | (e.metaKey << 3);
    const key = { code: e.keyCode, flags };
    // Only the next keydown may answer an outstanding request.
    if (pending && !sameShortcut(key, pending)) clear();
    press = key;
    setTimeout(() => {
      if (press !== key) return;
      key.passed = !e.defaultPrevented;
      match();
    }, 0);
    setTimeout(() => { if (press === key) press = null; }, 200);
  }, true);
  return (code, flags) => new Promise(resolve => {
    pending?.resolve(false);
    const request = { code, flags, resolve };
    pending = request;
    match();
    setTimeout(() => { if (pending === request) clear(); }, 200);
  });
})()
