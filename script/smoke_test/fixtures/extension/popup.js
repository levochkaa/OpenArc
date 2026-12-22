// Closing the WebContents must also dismiss the owning native window.
chrome.runtime.onMessage.addListener((message, _sender, reply) => {
  if (message === "smoke-self-close") {
    reply(true);
    window.close();
  }
});

// Shows the active tab's title and reports it to the service worker, so the
// smoke test can read it back through a page.
chrome.tabs.query({ active: true, currentWindow: true }).then(
  (tabs) => {
    const tab = tabs[0];
    const report = { title: tab ? tab.title : null, url: tab ? tab.url : null, count: tabs.length, at: Date.now() };
    document.getElementById("status").textContent =
      "Smoke popup active tab: " + (report.title || "none") + " (" + tabs.length + ")";
    // The shell starts at a provisional size and then fits the popup to its document.
    // Keep the timestamp tied to the action, even when more resize events arrive.
    const measure = () => {
      const root = document.documentElement;
      const viewport = [root.clientWidth, root.clientHeight];
      const content = [root.scrollWidth, root.scrollHeight];
      chrome.runtime.sendMessage({ popup: { ...report, viewport, content } });
    };
    window.addEventListener("resize", measure);
    measure();
  },
  (error) => {
    document.getElementById("status").textContent = "Smoke popup error: " + error;
    chrome.runtime.sendMessage({ popup: { error: String(error), at: Date.now() } });
  },
);
