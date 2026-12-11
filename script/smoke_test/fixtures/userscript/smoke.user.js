// ==UserScript==
// @name        Smoke userscript
// @version     1.0
// @match       http://127.0.0.1/two.html*
// @exclude-match http://127.0.0.1/two.html?skip*
// @run-at      document-end
// @inject-into content
// @grant       none
// ==/UserScript==

const marker = "MARKER";
document.documentElement.dataset.smokeUserscript = marker;
console.log("smoke userscript ran", marker);
