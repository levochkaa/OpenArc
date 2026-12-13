# OpenArc tabs in Raycast

On macOS, add this directory to Raycast with **Add Script Directory**. Keep the three executable
scripts and `lib/tabs.js` together. Start OpenArc and open a regular window. The first command may
ask for permission to control OpenArc. You can review it in System Settings → Privacy & Security →
Automation.

- **Open URL in OpenArc** opens an HTTP or HTTPS address in a new tab in the frontmost regular window.
- **Switch to OpenArc Tab** searches regular windows from front to back. It brings forward the first
  tab whose title or URL contains your text, ignoring case. Use a longer query to narrow the match.
- **Show OpenArc Tab URL** displays the selected tab’s full address in the frontmost regular window.
  It leaves focus and the clipboard alone. If that tab has no web address, it stops there.

All three skip private windows, even when one is in front. They exclude internal pages, files and
URLs with embedded credentials. A URL can still include sensitive query parameters or fragments.
Raycast sees the arguments you enter and the address you ask it to show.

The scripts use macOS JavaScript for Automation and OpenArc’s Apple Events dictionary in both Mac
interfaces. They need neither agent access nor permission to run JavaScript in pages. They make no
network requests, read no browsing history, save no tab list and leave the default browser alone.
OpenArc loads a page normally when you open it or select an unloaded tab.

To remove the commands, remove this script directory from Raycast. To test the scripts offline, run
`/usr/bin/osascript -l JavaScript script/test_raycast.js` from the repository root. It substitutes a
test application before running the commands.
