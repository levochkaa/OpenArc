"""How the Windows and Linux scenarios (checks.py) divide into scenes, for runs of a few steps (scenes.py says what a
scene is). A scene starts from the fixture as it opens; what it needs from before it is named after its first step."""

from __future__ import annotations

import journeys
from scenes import parse

# The journeys Windows or Linux has.
PLAYED = sorted({*journeys.names_on("windows"), *journeys.names_on("linux")})
SCENARIO = parse("""
windows window
tabs favorite-select
tabs select-pinned
tabs select-temporary
tabs rename-select
command-bar command-bar
tabs pinned-away
tabs folder-collapse
tabs pinned-collapse
pages select-article
pages page-shortcut
pages slow-loading
find find-typed
sidebar sidebar-hide
windows whats-new-card
spaces next-space
tabs next-tab
tabs close-tab
media audio-playing
library downloads
gestures gesture-ready
sidebar floating-dark-page
sidebar floating-light-page
sidebar floating-theme-space
sidebar split-ring
person person-page
session unsaved-refused
tabs paste-url-new-tab
tabs nav-click-page
engine hidden-browser
extensions extension-listed
permissions devices-page
permissions files-page
find find-page
pages opener-page
permissions permission-page
permissions notify-page
passwords password-page
keys keys-red
downloads download
menus page-menu-page
menus page-menu-link-page
menus page-menu-video-page
menus page-menu-image-page
menus row-menu
session restore-choices
permissions display-share-page
dialogs dialog-page
dialogs app-dialog
pages link-status-page
tabs switcher-page
extensions side-panel
engine blocker
engine handover-page
pages fullscreen-page
media media-page
engine renderer-names
dialogs beforeunload-page
dialogs http-auth-page
dialogs print-page
dialogs cast-page
devtools devtools-page
engine sandbox
input ime-page
capture capture-page
media pip-manual-playing-ready
media pip-controls-page
agent agent-off
import import-chrome
import import-sealed
web-apps webapp-page
profiles profile-space-tab
easels easel-new
ladybird ladybird-switch
ladybird ladybird-page ladybird-switch
ladybird ladybird-direct-download ladybird-switch
ladybird ladybird-internal-page ladybird-switch
ladybird ladybird-find-page ladybird-switch
ladybird ladybird-password-fill-asked password-saved ladybird-switch
ladybird ladybird-dialog-page ladybird-switch
ladybird ladybird-permission-page ladybird-switch
ladybird ladybird-download ladybird-switch
ladybird ladybird-blocker ladybird-switch
ladybird ladybird-handover-page ladybird-switch
ladybird ladybird-fullscreen-page ladybird-switch
ladybird ladybird-input-page ladybird-switch
ladybird ladybird-controls-page ladybird-switch
ladybird ladybird-back ladybird-switch
settings max-settings-signed-out
settings settings-accounts
chat chat-show
max max-signed-in chat-signed-in
max notify-me-page chat-signed-in
max describe-boost-sheet chat-signed-in
""") | {journeys.STEP + name: ("journeys", ()) for name in PLAYED} | {
    journeys.POINTER_STEP + name: ("person-journeys", ()) for name in PLAYED}

# The system's web view (`--engine=webkit`).
WEB_VIEW = parse("""
windows window
engine webview-active
pages webview-page
find find-matches webview-page
extensions webview-extension
pages opener-page
permissions location-page
downloads download
engine blocker
boosts boost-page
pages shortcut-from-page webview-page
history history-source
pages view-source
pages zoom-page
devtools devtools-evaluate zoom-page
media media-page
media pip-video
dialogs print webview-page
devtools devtools webview-page
engine certificate-page
dialogs dialog-page
engine switch-to-chromium
""")
