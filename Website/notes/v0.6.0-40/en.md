OpenArc 0.6.0 brings the stable desktop browser to Windows and Linux. The Mac app now shares its Rust and GPUI interface with both.

## Across the desktop

- Collapse a Space without losing sight of your current tab, even inside a folder. Drag a pinned tab under New Tab to unpin it, even when the list is empty.
- Pick a theme during setup. Adjust the colors in the same editor you use later in your Space.
- Hover to preview Chat. You can write, start a conversation or reopen one in the preview. Use Cmd+B on Mac or Ctrl+B on Windows and Linux to keep Chat open.
- Tabs opened by an agent appear together in the sidebar. The optional assistant uses pi 1.11.0.
- Find Report a Bug in the command bar. You choose whether to attach a diagnostic log of the current session. The log excludes web addresses.
- We reduced work during tab switches, sidebar animations and idle time. The extension store now names OpenArc on install and removal buttons.

## Mac

- The new interface keeps your profile, Spaces and tabs. The Universal download runs on Apple silicon and Intel.
- Choose how to play protected video in Settings. The experimental FairPlay option keeps supported pages in Chromium with your extensions. WebKit is available as a fallback.
- Extension prompts now keep their headings visible, and the confirmation stays on screen.
- Ladybird editions include Ladybird 2026.51.1.

## Windows

- There are separate installers for x64 and Arm64.

## Linux

- OpenArc for x86_64 comes as an AppImage, a Debian package and an RPM. It supports X11 and native Wayland.
- Use `openarc serve` to run the browser without a display. The command line can sign in, open pages and download files.

## Tabs, search and sync

- With sync off, new profiles keep tabs until you close them. Existing automatic archive intervals stay as you set them.
- Custom site searches sync between devices on the same account. The catalog adds arXiv, Apple Developer and Yelp.
- Signing in keeps your existing Space. Folder expansion state follows you across devices.

