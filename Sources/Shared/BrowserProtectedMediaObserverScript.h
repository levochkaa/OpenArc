#ifndef OPENARC_SHARED_BROWSER_PROTECTED_MEDIA_OBSERVER_SCRIPT_H_
#define OPENARC_SHARED_BROWSER_PROTECTED_MEDIA_OBSERVER_SCRIPT_H_

namespace shared {

// Notices when a page's protected video fails in Chromium. Chromium has a
// Widevine CDM but no VMP signature, so the failure may come at any step:
// every key system request refused, a license request the CDM can't make, a
// license the page's server refuses (no usable key in time), a key error or a
// decode error on an element with keys. Every signal needs a Widevine, PlayReady or FairPlay
// key system the page asked for, and a video on the page, now or within
// seconds: pages without protected video, and pages that only probe for a key
// system, never report. A usable key means Chromium plays the page, which then
// reports nothing. It reports once per document: the key system and the reason
// (`BrowserProtectedMediaFailure`); the browser may move the page to WebKit.
inline constexpr char kProtectedMediaObserverScript[] = R"JS(
(function (report) {
  'use strict';
  if (typeof Navigator.prototype.requestMediaKeySystemAccess !== 'function') return;
  const apply = Reflect.apply;
  const protectedSystem = /^(com\.widevine\.alpha|com\.microsoft\.playready|com\.apple\.fps)/;
  const licenseTimeout = 15000;
  const keySystems = new WeakMap();
  const watched = new WeakSet();
  let finished = false;
  let granted = false;
  let licenseTimer = 0;
  const hasVideo = () => !!document.querySelector('video');
  function fail(system, reason) {
    if (finished) return;
    if (hasVideo()) {
      finished = true;
      clearTimeout(licenseTimer);
      report(system, reason);
      return;
    }
    setTimeout(() => {
      if (!finished && hasVideo()) {
        finished = true;
        report(system, reason);
      }
    }, 3000);
  }
  // Players probe configurations, and some are refused: a refusal counts only
  // when no request for a protected key system succeeds within seconds.
  function refused(system) {
    setTimeout(() => {
      if (!granted) fail(system, 'access');
    }, 3000);
  }
  function played() {
    finished = true;
    clearTimeout(licenseTimer);
  }
  // An element plays with these keys: a probe's session alone never fails.
  const hasKeyedElement = () =>
    Array.prototype.some.call(document.querySelectorAll('video,audio'), (element) =>
      !!element.mediaKeys && keySystems.has(element.mediaKeys));
  function waitForKey(system) {
    if (finished || licenseTimer) return;
    licenseTimer = setTimeout(() => {
      licenseTimer = 0;
      if (hasKeyedElement()) {
        fail(system, 'license-timeout');
      }
    }, licenseTimeout);
  }
  // Chromium installs the secure-context EME interfaces after this script
  // runs, so each prototype is wrapped when the first object of its kind
  // reaches the page.
  const wrapped = new Map();
  function wrap(proto, name, after) {
    const native = proto && proto[name];
    if (typeof native !== 'function') return;
    let names = wrapped.get(proto);
    if (!names) wrapped.set(proto, (names = new Set()));
    if (names.has(name)) return;
    names.add(name);
    proto[name] = new Proxy(native, {
      apply(target, receiver, args) {
        const result = apply(target, receiver, args);
        try {
          after(receiver, args, result);
        } catch (_) {}
        return result;
      },
    });
  }
  function onRejected(result, handler) {
    if (result && typeof result.then === 'function') result.then(null, handler);
  }
  function watchElement(element) {
    if (watched.has(element)) return;
    watched.add(element);
    element.addEventListener('waitingforkey', () => {
      const system = element.mediaKeys && keySystems.get(element.mediaKeys);
      if (system) waitForKey(system);
    });
    element.addEventListener('error', () => {
      const system = element.mediaKeys && keySystems.get(element.mediaKeys);
      const code = element.error && element.error.code;
      if (system && (code === 3 || code === 4)) fail(system, 'playback');
    });
  }
  function watchSession(session, system) {
    keySystems.set(session, system);
    const proto = Object.getPrototypeOf(session);
    wrap(proto, 'generateRequest', (target, _, result) => {
      const known = keySystems.get(target);
      if (known) onRejected(result, () => fail(known, 'request'));
    });
    wrap(proto, 'update', (target, _, result) => {
      const known = keySystems.get(target);
      if (known) onRejected(result, () => fail(known, 'license'));
    });
    session.addEventListener('message', (event) => {
      if (!event.messageType || event.messageType === 'license-request') waitForKey(system);
    });
    session.addEventListener('keystatuseschange', () => {
      const statuses = [];
      session.keyStatuses.forEach((status) => statuses.push(status));
      if (statuses.some((status) => status === 'usable' || status === 'output-downscaled')) {
        played();
      } else if (statuses.includes('internal-error')) {
        fail(system, 'key-error');
      } else if (statuses.length && statuses.every((status) => status === 'output-restricted')) {
        fail(system, 'output-restricted');
      }
    });
  }
  function watchKeys(keys, system) {
    keySystems.set(keys, system);
    wrap(Object.getPrototypeOf(keys), 'createSession', (target, _, session) => {
      const known = keySystems.get(target);
      if (known && session) watchSession(session, known);
    });
    wrap(HTMLMediaElement.prototype, 'setMediaKeys', (element, args, result) => {
      const known = args[0] && keySystems.get(args[0]);
      if (!known) return;
      onRejected(result, () => fail(known, 'media-keys'));
      watchElement(element);
    });
  }
  function watchAccess(access, system) {
    wrap(Object.getPrototypeOf(access), 'createMediaKeys', (target, _, result) => {
      const known = String(target.keySystem || '');
      if (!protectedSystem.test(known) || !result || typeof result.then !== 'function') return;
      result.then((keys) => {
        if (keys) watchKeys(keys, known);
      }, () => fail(known, 'access'));
    });
  }
  wrap(Navigator.prototype, 'requestMediaKeySystemAccess', (_, args, result) => {
    const system = String(args[0] || '');
    if (!protectedSystem.test(system) || !result || typeof result.then !== 'function') return;
    result.then((access) => {
      if (!access) return;
      granted = true;
      watchAccess(access, system);
    }, () => refused(system));
  });
})
)JS";

}  // namespace shared

#endif  // OPENARC_SHARED_BROWSER_PROTECTED_MEDIA_OBSERVER_SCRIPT_H_
