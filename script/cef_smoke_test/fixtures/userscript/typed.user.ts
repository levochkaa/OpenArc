// ==UserScript==
// @name        Smoke typed userscript
// @match       http://127.0.0.1/two.html*
// ==/UserScript==

import { mark } from "./mark";

const value: string = "typed";
mark(value);
