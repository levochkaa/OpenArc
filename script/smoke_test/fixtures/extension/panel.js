const tabId = Number(new URLSearchParams(location.search).get("tabId"));
document.getElementById("status").textContent = "Connected to tab " + tabId;
chrome.tabs.sendMessage(tabId, "smoke-panel-ready");
