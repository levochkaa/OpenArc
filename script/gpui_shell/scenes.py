"""How the Mac scenario (parity.py) divides, for runs of a few steps and for lanes playing side by side.

A scene is a run of steps that starts from the fixture as it opens, once the steps it needs have played, and goes on to
the next scene in the table. Named steps bring the steps of their scene before them and what the scene needs, so
`parity.py run find-next` plays in a fresh copy. `--area` plays an area's scenes whole.

A chain is what a lane plays without a break: the scenario from one step that starts over from the fixture
(`seeded_profile`) to the next. Later steps of a chain see what earlier ones left (a tab renamed, a page in the
history), as the reference pictures show them, so a full run splits only between chains.
"""

from __future__ import annotations

import journeys

# Area, the scene's first step, and the steps it needs from before it.
TABLE = """
windows window
menus app-menus
menus webkit-menu-older
menus webkit-menu-supported
tabs favorite-hover
tabs favorite-select
tabs favorite-menu
tabs select-pinned
tabs pinned-close-hover
tabs select-temporary
tabs tab-menu
tabs icon-picker
tabs pinned-tab-menu
tabs folder-menu
tabs folder-rename
spaces space-menu
spaces space-dock-menu
spaces space-rename
tabs duplicate-tab
tabs row-tooltip
sidebar reload-tooltip
sidebar library-tooltip
spaces space-tooltip
tabs clear-shown
sidebar edge-hover
tabs rename-select
command-bar command-bar
command-bar command-bar-completed-open
command-bar command-bar-pages-open
command-bar command-bar-search-tooltip
command-bar command-bar-search-menu
command-bar command-bar-named-open
command-bar command-bar-named-settings-open
command-bar command-bar-split-open
command-bar command-bar-go-to-space-open
command-bar answer-open
command-bar answer-conversion-open
pages notify-me
boosts describe-boost
web-apps install-page-open
tabs pinned-away
archive archive-window
drags drag-to-pinned
drags drag-into-folder
tabs pinned-collapse
pages select-article
pages reload select-article
pages slow-open select-article
pages find-open select-article
pages zoom-in select-article
sidebar sidebar-hide
sidebar hover-sidebar
sidebar sidebar-show sidebar-hide
sidebar reveal-hidden
spaces next-space
spaces swipe-next
tabs next-tab
tabs tab-switcher select-pinned select-temporary
tabs close-tab select-temporary
pages audio-open
drags folder-into-space
library library-open
library manage-spaces
library library-space-menu
library library-card-drag
library archive-space
archive archive-select
tabs page-aside
split split-open
split split-add
tabs new-folder
tabs today-folder
spaces create-menu
spaces new-space
spaces address-slide-out new-space-created
spaces new-space-cancel-open
spaces theme-editor
spaces theme-swatch
capture portrait
notes new-note
notes note-fixture
command-bar command-bar-commands-open
command-bar command-bar-internal-open
notes note-switcher new-note
easels new-easel
easels easel-list-typed easel-title-typing
easels easel-tool easel-typing-done
easels easel-library
easels easel-switcher new-easel
easels easel-fixture
easels easel-page-open easel-fixture
easels easel-fixture-zoomed easel-fixture
boosts boost-space
boosts boost-library boost-new
boosts boost-two-open
downloads download-picture-open
downloads download-archive-open
downloads direct-new
downloads tray-remove download-picture
pages blocked-page-open
site site-controls-page-open
site site-controls site-controls-page
site site-controls-reader-open site-controls-page
site site-controls-dark-open site-controls-page
windows new-window
windows small-window
windows small-window-spaces
windows small-window-space-picker small-window-spaces
windows incognito-window
windows lone-incognito-window
windows first-window-frame-restored
windows window-blurred
pages sad-tab-open
pages http-sign-in-open
updates update-toast
updates update-toast-failed
updates update-toast-gone update-toast
updates whats-new-card
pages crash-peek-page-open
windows crash-small-window
devtools devtools-right
devtools devtools-right-computed devtools-right
devtools devtools-right-styles devtools-right
devtools devtools-right-close-button devtools-right
devtools devtools-bottom-ready
devtools devtools-left-ready
devtools devtools-window-ready
devtools devtools-docked-again devtools-window-ready
extensions side-panel-ready
chat chat-show
chat chat-new
sidebar space-header-hidden
tabs tab-switcher-grave select-pinned select-temporary
pages json-viewer-open
chat chat-button
windows tab-move-window
windows tabs-move-window
windows tab-move-out
windows blank-window
archive note-archived-select
site nav-click-page-open
command-bar paste-url-new-tab
command-bar suggestion-remove-visit-open
archive small-window-archive
menus shortcut-kept-page-open
notes note-moved
drags sidebar-text-drop
site copy-panel-location
windows copy-small-open
web-apps webapp-window
web-apps webapp-zoomed webapp-window
web-apps webapp-find webapp-window
web-apps webapp-link webapp-window
web-apps webapp-extensions webapp-window
web-apps webapp-dark webapp-window
web-apps webapp-capture webapp-window
web-apps webapp-new-boost webapp-window
web-apps webapp-closed webapp-window
peek peek-page-open
peek peek-zoomed peek-open
peek peek-find peek-open
peek peek-reopened peek-page
peek peek-origin-page-open
bookmarks site-toolbar
bookmarks bookmarks-bar site-toolbar
windows window-move-header
drags drag-split
drags drag-margin-space
drags drag-copy
drags link-page-open
drags pick-command
drags drag-to-favorites
drags drag-favorites-leave
drags landing-folder-closed
drags drop-url-sidebar
drags drop-url-page
drags favorites-empty-red
drags drag-page-split
menus page-menu
menus page-menu-image-open
menus page-menu-capture
menus page-menu-link-open
menus page-menu-split
windows window-zoom-fill
video pip-video-open
sidebar sidebar-right
address address-left-click
address address-move-right
address address-show-toolbar
address address-hide-sidebar
address address-edit
address address-split
menus shortcut-old-key
pages userscript
themes interface-theme
settings export-data-pane
settings export-data
settings export-data-sheet
themes interface-theme-layout
themes interface-theme-icons
plugins plugin-consent
tabs long-title-open
command-bar text-open
command-bar answer-arrow-open
command-bar answer-copy-open
command-bar answers-off
command-bar answers-on answers-off
downloads quit-download-setup
site hover-preview-site-open
settings profile-second
windows close-button-press
command-bar answer-mouse-open
updates whats-new-menu
updates whats-new-command
devtools devtools-inspect
devtools devtools-real-bottom-ready
settings settings-accounts
settings settings-general
settings settings-profiles
settings settings-passwords
settings settings-password-edit
settings settings-max
settings settings-chat
settings settings-links
settings settings-shortcuts
settings settings-icon
settings settings-advanced
settings about
settings task-manager
onboarding onboarding-welcome
accounts accounts-signed-in
accounts sync
accounts share
accounts share-frames
capture capture-area-page-open
tabs today-headings
max max-setup
max max-ask-row max-setup
max max-preview-loading max-setup
max max-download max-setup
max max-instant-blank max-setup
agent agent-consent
agent agent-presence
agent agent-heading
agent agent-bookmarks
agent agent-commandbar
agent agent-commands
agent agent-command
agent agent-split
agent agent-upload-page
devtools devtools-split
agent list-commands
agent list-mute-all
agent list-mobile-tabs
agent list-left-split
agent list-translate-page
pages translate-offer
calendar calendar-row
extensions webkit-addon-page
archive auto-archive-ready
peek pinned-peek-ready
peek webkit-peek-ready
extensions webkit-addon-update
pages highlight-page
pages back-to-search-page
pages hide-items
windows link-small-window
windows link-new-tab
windows link-starts-app
settings settings-page-open
"""

Scenes = dict[str, tuple[str, tuple[str, ...]]]


def parse(table: str) -> Scenes:
    """A table's scenes by their first step: the area, and the steps they need."""
    return {row[1]: (row[0], tuple(row[2:])) for row in (line.split() for line in table.strip().splitlines())}


SCENES = parse(TABLE) | {name: ("journeys", ()) for name in journeys.names()}
AREAS = sorted({area for area, _ in SCENES.values()})
# What keeps a step out of a full run: it changes the fixture for every step (an Easel, a theme), or it repeats a
# check for a change to one feature. It runs when named.
OPTIONAL = ("easel_fixture", "note_fixture", "bookmarks_fixture", "drag_extras", "shortcut_overrides", "userscript",
            "interface_theme", "plugin", "plugin_fixture", "by_name", "ladybird")


def optional(step: dict) -> frozenset:
    kinds = {key for key in OPTIONAL if step.get(key)}
    # The plugin's steps go together: some run its commands, others show them in the shell.
    return frozenset({"plugin"} if kinds & {"plugin", "plugin_fixture"} else kinds)


def moves_pointer(step: dict) -> bool:
    return bool(step.get("pointer") or step.get("activate") or step.get("front"))


def scene_of(scenario: list[dict], table: Scenes = SCENES) -> dict[str, str]:
    """Each step's scene, by the scene's first step."""
    scenes, current = {}, scenario[0]["name"] if scenario else ""
    for step in scenario:
        if step["name"] in table:
            current = step["name"]
        scenes[step["name"]] = current
    return scenes


def before(name: str, scenario: list[dict], pointer: bool = False, table: Scenes = SCENES) -> set[str]:
    """The steps that play before `name`, itself included: its scene's up to it, and what the scene needs. Steps that
    move the real pointer come along only in a run that may move it, and a scene's optional steps only for one of
    their own kind."""
    scenes = scene_of(scenario, table)
    order = {step["name"]: index for index, step in enumerate(scenario)}
    found: set[str] = set()
    waiting = [name]
    while waiting:
        wanted = waiting.pop()
        if wanted in found:
            continue
        kind = optional(scenario[order[wanted]])
        scene = scenes[wanted]
        for step in scenario[order[scene]:order[wanted]]:
            if (not optional(step) or optional(step) == kind) and (pointer or not moves_pointer(step)):
                found.add(step["name"])
        found.add(wanted)
        waiting += [need for need in table.get(scene, ("", ()))[1] if need not in found and need in order]
        # A step that only checks what another's drag left plays after that drag.
        drag = scenario[order[wanted]].get("requires_drag")
        if drag and pointer and drag not in found:
            waiting.append(drag)
    return found


def select(scenario: list[dict], names: list[str], areas: list[str], pointer: bool = False,
           table: Scenes = SCENES) -> list[dict]:
    """The steps of a run, in the scenario's order: every default one, or the named ones and the areas' with what each
    needs. `window` always comes first, as the run's check that the copy shows its window."""
    if not names and not areas:
        return [step for step in scenario if not optional(step)]
    known = {step["name"] for step in scenario}
    if unknown := [name for name in names if name not in known]:
        raise SystemExit(f"no such step: {', '.join(unknown)}")
    known_areas = sorted({area for area, _ in table.values()})
    if unknown := [area for area in areas if area not in known_areas]:
        raise SystemExit(f"no such area: {', '.join(unknown)} (areas: {', '.join(known_areas)})")
    scenes = scene_of(scenario, table)
    wanted = set(names) | {step["name"] for step in scenario
                           if table.get(scenes[step["name"]], ("", ()))[0] in areas and not optional(step)}
    playing = {scenario[0]["name"]}
    for name in wanted:
        playing |= before(name, scenario, pointer, table)
    return [step for step in scenario if step["name"] in playing]


def chains(steps: list[dict]) -> list[list[dict]]:
    """The steps between two that start over from the fixture, in order."""
    split: list[list[dict]] = [[]]
    for step in steps:
        if step.get("seeded_profile") and split[-1]:
            split.append([])
        split[-1].append(step)
    return split


def cost(step: dict, seconds: dict[str, float]) -> float:
    """What the step took in the last full run, or a guess from its pauses."""
    if step["name"] in seconds:
        return seconds[step["name"]]
    return 2.5 + step.get("settle", 1.0) + 2 * step.get("record", 0) + (90 if step.get("sync") else 0)


def by_length(split: list[list[dict]], seconds: dict[str, float], restart: float = 12) -> list[list[dict]]:
    """The chains, the longest first: lanes that each take the next one whenever they are free end together."""
    return sorted(split, key=lambda chain: -(restart + sum(cost(step, seconds) for step in chain)))
