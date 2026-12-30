// Each button opens one of Chrome's own dialogs about the extension; the title tells what became of it.
const say = (text) => { document.title = text; };
document.getElementById("permission").addEventListener("click", () => {
  say("Permission asked");
  chrome.permissions.request({ permissions: ["bookmarks"] }, (granted) => {
    say(granted ? "Permission granted" : "Permission refused");
  });
});
document.getElementById("remove").addEventListener("click", () => {
  say("Removal asked");
  chrome.management.uninstallSelf({ showConfirmDialog: true }, () => {
    say(chrome.runtime.lastError ? "Removal refused" : "Removed");
  });
});
