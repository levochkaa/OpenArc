// BrowserMobilePinch.js
// Tells the app whether the page has its own use for two fingers, as a map that zooms with them does; otherwise they
// open the tab switcher. Runs in every frame, in the app's own content world.
(function () {
  "use strict";
  if (window.__openArcPinch) return;
  window.__openArcPinch = true;
  const post = (message) => {
    try {
      window.webkit.messageHandlers.openArcPageTools.postMessage(message);
    } catch (e) {}
  };
  let isTaken = false;
  let areDown = false;
  function report(taken) {
    if (taken !== isTaken) post({ takesPinch: (isTaken = taken) });
  }
  /// The same the other way round, for an app that waits to hear it: the Android app's WebView.
  let hasLeft = false;
  function leave(left) {
    if (left !== hasLeft) post({ leavesPinch: (hasLeft = left) });
  }
  /// Whether `touch-action` of the element or of one around it leaves pinching to the page's script.
  function forbidsPinch(node) {
    for (; node; node = node.assignedSlot || node.parentNode || node.host) {
      if (!(node instanceof Element)) continue;
      const action = getComputedStyle(node).touchAction;
      if (action && !/auto|manipulation|pinch-zoom/.test(action)) return true;
    }
    return false;
  }
  function touched(event) {
    if (event.type === "touchstart" && forbidsPinch(event.composedPath()[0])) return report(true);
    if (event.touches.length < 2) return;
    // The page's own listeners run after this one.
    setTimeout(() => {
      if (!areDown) return;
      if (event.defaultPrevented) report(true);
      else if (event.type === "touchmove" && !isTaken) leave(true);
    });
  }
  function pressed(event) {
    areDown = true;
    // The last fingers may have left an element that was gone by then.
    if (event.touches.length === event.changedTouches.length) release();
    touched(event);
  }
  /// Taken back as the fingers leave: by the next ones the app must know.
  function lifted(event) {
    areDown = event.touches.length > 0;
    if (!areDown) release();
  }
  function release() {
    report(false);
    leave(false);
  }
  const options = { capture: true, passive: true };
  window.addEventListener("touchstart", pressed, options);
  window.addEventListener("touchmove", touched, options);
  window.addEventListener("touchend", lifted, options);
  window.addEventListener("touchcancel", lifted, options);
})();
