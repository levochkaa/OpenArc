// JavaScript for Automation. Only the three Raycast entry points call run.
ObjC.import("Foundation");

function webAddress(value) {
    if (typeof value !== "string" || !/^https?:\/\//i.test(value) || /[\s\x00-\x1f\x7f\\]/.test(value)) return false;
    const parts = $.NSURLComponents.componentsWithString(value);
    if (parts.isNil() || parts.URL.isNil() || !parts.user.isNil() || !parts.password.isNil()) return false;
    const host = ObjC.unwrap(parts.host);
    const port = ObjC.unwrap(parts.port);
    return !!host && !/[\s\x00-\x1f\x7f@/?#\\]/.test(host) && (port == null || port <= 65535);
}

function reveal(app, window) {
    if (window.minimized()) window.minimized = false;
    window.index = 1;
    app.activate();
}

function run(argv) {
    const [action, input] = argv;
    const text = (input || "").trim();
    if (action === "open" && argv.length === 2) {
        if (!webAddress(text)) return "Enter an HTTP or HTTPS URL without credentials.";
    } else if (action === "switch" && argv.length === 2) {
        if (!text) return "Enter part of a title or URL.";
    } else if (action !== "show" || argv.length !== 1) {
        return "Check the command arguments.";
    }

    try {
        const app = Application("com.levochkaa.OpenArc");
        if (!app.running()) return "Start OpenArc first.";
        const query = text.toLowerCase();
        // Cocoa returns window and tab references by unique ID. Never re-target by position.
        for (const window of app.windows()) {
            // Older versions report "normal" for private windows. Require an explicit privacy flag.
            if (window.incognito() !== false) continue;
            if (action === "open") {
                window.tabs.push(app.Tab({url: text}));
                reveal(app, window);
                return "Sent to OpenArc.";
            }
            if (action === "show") {
                const tab = window.activeTab();
                const url = tab && tab.url();
                return webAddress(url) ? url : "The selected tab has no shareable web address.";
            }
            for (const tab of window.tabs()) {
                const url = tab.url();
                if (!webAddress(url)) continue;
                if (url.toLowerCase().includes(query) || tab.title().toLowerCase().includes(query)) {
                    const id = tab.id();
                    tab.select();
                    const selected = window.activeTab();
                    if (!id || !selected || selected.id() !== id) return "Could not select that tab.";
                    reveal(app, window);
                    return "Switched tabs.";
                }
            }
        }
        return action === "switch" ? "No matching tab." : "Open a regular OpenArc window first.";
    } catch (error) {
        // Apple event errors can contain page data. Do not echo them to the launcher.
        if (error.errorNumber === -1743) return "Allow Raycast to control OpenArc in macOS Automation settings.";
        return "Could not reach the OpenArc window or tab. Check Automation access and try again.";
    }
}
