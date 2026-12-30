// Like extensions that only decide the panel URL when the user presses the action.
// There is intentionally no side_panel.default_path in the manifest.
chrome.action.onClicked.addListener(({ id: tabId }) => {
  chrome.sidePanel.setOptions({ tabId, path: "panel.html?tabId=" + tabId, enabled: true });
  chrome.sidePanel.open({ tabId });
});

// Answers the content script: "smoke-tabs" with every tab chrome.tabs can see,
// "smoke-popup" with what the popup last reported.
chrome.runtime.onMessage.addListener((message, _sender, sendResponse) => {
  if (message === "smoke-panel-mode" || message === "smoke-popup-mode") {
    const popup = message === "smoke-panel-mode" ? "" : "popup.html";
    chrome.action.setPopup({ popup }).then(() => sendResponse(true));
    return true;
  }
  if (message === "smoke-panel-close") {
    chrome.sidePanel.close({ tabId: _sender.tab.id }).then(() => sendResponse(true));
    return true;
  }
  // The extension's own page, whose address agents may not open.
  if (message === "smoke-dialogs") {
    chrome.tabs.create({ url: "dialogs.html" }).then(() => sendResponse(true));
    return true;
  }
  if (message === "smoke-open-popup") {
    chrome.action.openPopup().then(
      () => sendResponse({ opened: true }),
      (error) => sendResponse({ opened: false, error: error.message }),
    );
    return true;
  }
  if (message === "smoke-tabs") {
    chrome.tabs.query({}).then(
      (tabs) => sendResponse({ count: tabs.length, urls: tabs.map((tab) => tab.url || tab.pendingUrl || "") }),
      (error) => sendResponse({ error: String(error) }),
    );
    return true;
  }
  if (message === "smoke-popup") {
    chrome.storage.session.get("popup").then((stored) => sendResponse(stored.popup || null));
    return true;
  }
  if (message && message.popup) {
    chrome.storage.session.set({ popup: message.popup }).then(() => sendResponse(true));
    return true;
  }
  return false;
});
