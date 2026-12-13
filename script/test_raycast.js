// Run from the repository root with /usr/bin/osascript -l JavaScript script/test_raycast.js.
// Bind Application to a fixture before evaluating the command. No Apple events are sent.
ObjC.import("Foundation");
const source = $.NSString.stringWithContentsOfFileEncodingError(
    "script/raycast/lib/tabs.js", $.NSUTF8StringEncoding, null
);
if (source.isNil()) throw Error("Cannot read tabs.js");
const events = [];
const secret = "https://private.invalid/";
const url = "https://example.test/path?q=$()&a='1'#here";
const first = {
    incognito: () => false,
    activeTab: () => ({id: () => "a", url: () => url}),
    tabs: () => [
        {url: () => "openarc://settings", title: () => { throw Error("Internal title read"); }},
        {id: () => "a", url: () => url, title: () => "Index", select: () => events.push("first")}
    ],
    minimized: () => false,
    set index(value) { events.push("first:" + value); }
};
first.tabs.push = tab => events.push("opened " + tab.url);
const second = {
    incognito: () => false,
    activeTab: () => ({id: () => "b"}),
    tabs: () => [{
        id: () => "b", url: () => "http://[::1]:8080/", title: () => "Заметки", select: () => events.push("second")
    }],
    get minimized() { return () => true; },
    set minimized(value) { events.push("minimized:" + value); },
    set index(value) { events.push("second:" + value); }
};
function forbidden() {
    events.push("private data accessed");
    throw Error(secret);
}
const hidden = {mode: () => "normal", incognito: () => true, get tabs() { return forbidden(); }, activeTab: forbidden};
const unknown = {incognito: () => undefined, get tabs() { return forbidden(); }, activeTab: forbidden};
const app = {
    running: () => true,
    windows: () => [hidden, unknown, first, second],
    Tab: properties => properties,
    activate: () => events.push("activate")
};
let connections = 0;
const invoke = Function("Application", ObjC.unwrap(source) + "\nreturn run;")(bundle => {
    if (bundle !== "com.levochkaa.OpenArc") throw Error("Wrong bundle");
    connections++;
    return app;
});

let checks = 0;
function check(args, expected, actions = []) {
    events.length = 0;
    const result = invoke(args);
    if (result !== expected || JSON.stringify(events) !== JSON.stringify(actions)) {
        throw Error("Unexpected result for " + JSON.stringify(args) + ": " + result + " " + JSON.stringify(events));
    }
    checks++;
}
for (const invalid of ["file:///tmp/a", "openarc://settings", "javascript:alert(1)", "data:,hi", "https:///x",
    "https://a:b@example.test/", "https://@example.test", "https://%0atest", "https://a:65536", "https://a\nb"]) {
    check(["open", invalid], "Enter an HTTP or HTTPS URL without credentials.");
}
check(["switch", " "], "Enter part of a title or URL.");
check(["show", "unexpected"], "Check the command arguments.");
if (connections) throw Error("An invalid argument reached the app");
check(["open", url], "Sent to OpenArc.", ["opened " + url, "first:1", "activate"]);
check(["show"], url);
check(["switch", " EXAMPLE.TEST "], "Switched tabs.", ["first", "first:1", "activate"]);
check(["switch", "заметки"], "Switched tabs.", ["second", "minimized:false", "second:1", "activate"]);
second.activeTab = () => ({id: () => "other"});
check(["switch", "заметки"], "Could not select that tab.", ["second"]);
check(["switch", "private.invalid"], "No matching tab.");
check(["switch", "settings"], "No matching tab.");
first.activeTab = () => ({url: () => "file:///tmp/a"});
check(["show"], "The selected tab has no shareable web address.");
first.activeTab = () => null;
check(["show"], "The selected tab has no shareable web address.");
app.windows = () => [hidden, unknown];
check(["show"], "Open a regular OpenArc window first.");
check(["open", url], "Open a regular OpenArc window first.");
check(["switch", "private"], "No matching tab.");
app.windows = () => { throw Error(secret); };
check(["show"], "Could not reach the OpenArc window or tab. Check Automation access and try again.");
app.windows = () => { throw {errorNumber: -1743}; };
check(["open", url], "Allow Raycast to control OpenArc in macOS Automation settings.");
app.running = () => false;
check(["show"], "Start OpenArc first.");
checks + " Raycast checks passed";
