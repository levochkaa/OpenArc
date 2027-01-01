#!/usr/bin/env python3
"""The GPUI shell's symbols off the Mac (docs/gpui-shell.md, Symbols): every SF Symbol name the shell draws, mapped
to a Tabler Icons glyph (MIT). macOS draws the system's SF Symbols; their license keeps them off other systems.

  script/gpui_shell/symbols.py              write Desktop/openarc-shell/assets/symbols/symbols.txt from Tabler Icons
  script/gpui_shell/symbols.py --check      only check that every mapped glyph exists in the pinned release

The file has a line per symbol: its name, `o` (an outline glyph, drawn with the symbol's weight as its stroke) or `f`
(a filled glyph), the Tabler name, and the glyph's SVG elements on Tabler's 24-unit grid. The release comes from npm
(`npm pack`), pinned below.
"""

from __future__ import annotations

import re
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path

TABLER = "@tabler/icons@3.57.0"
ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "Desktop/openarc-shell/assets/symbols"

# SF Symbol name -> Tabler glyph; a trailing `!` takes Tabler's filled glyph.
MAP = """
airplane plane
app.badge app-window
app.badge.fill app-window
apple.terminal terminal
apps.iphone layout-grid
archivebox archive
archivebox.fill archive!
arrow.backward arrow-left
arrow.clockwise reload
arrow.clockwise.circle rotate-clockwise
arrow.counterclockwise arrow-back-up
arrow.down arrow-down
arrow.down.circle circle-arrow-down
arrow.down.circle.fill circle-arrow-down!
arrow.down.doc file-download
arrow.down.square square-arrow-down
arrow.down.to.line arrow-bar-to-down
arrow.forward arrow-right
arrow.left arrow-left
arrow.left.and.right arrows-horizontal
arrow.left.arrow.right arrows-left-right
arrow.left.square square-arrow-left
arrow.right arrow-right
arrow.right.square square-arrow-right
arrow.right.to.line arrow-bar-to-right
arrow.triangle.2.circlepath refresh
arrow.up arrow-up
arrow.up.and.down arrows-vertical
arrow.up.and.down.and.arrow.left.and.right arrows-move
arrow.up.circle.fill circle-arrow-up!
arrow.up.forward arrow-up-right
arrow.up.forward.app.fill external-link
arrow.up.forward.square.fill external-link
arrow.up.left arrow-up-left
arrow.up.left.and.arrow.down.right arrows-diagonal
arrow.up.right arrow-up-right
arrow.up.square square-arrow-up
arrow.uturn.backward arrow-back-up
arrow.uturn.backward.circle arrow-back-up
arrow.uturn.forward arrow-forward-up
asterisk asterisk
at at
backward.end.fill player-skip-back!
bag shopping-bag
bag.fill shopping-bag
bandage.fill bandage!
baseball.fill ball-baseball
basket.fill basket!
battery.75percent battery-3
bed.double.fill bed!
bell bell
bell.badge bell-ringing
bell.fill bell!
bicycle bike
bold bold
bolt bolt
bolt.fill bolt!
book book
book.closed book-2
book.fill book!
bookmark bookmark
bookmark.fill bookmark!
books.vertical books
box.truck truck-delivery
briefcase briefcase
briefcase.fill briefcase!
bubble.left.and.bubble.right.fill messages
bubble.left.and.text.bubble.right messages
bubble.left.and.text.bubble.right.fill messages!
bubble.left.fill message!
calendar calendar
camera camera
camera.fill camera!
camera.filters filters
camera.viewfinder capture
car car
car.fill car!
cart shopping-cart
cart.fill shopping-cart!
character letter-a
character.book.closed language
character.bubble.fill language
character.cursor.ibeam cursor-text
checkmark check
checkmark.circle circle-check
checkmark.circle.fill circle-check!
checkmark.shield shield-check
checkmark.shield.fill shield-check!
checkmark.square.fill square-check!
chevron.down chevron-down
chevron.forward chevron-right
chevron.left chevron-left
chevron.left.forwardslash.chevron.right code
chevron.right chevron-right
chevron.right.2 chevrons-right
chevron.up chevron-up
chevron.up.chevron.down selector
circle circle
circle.dotted circle-dotted
circle.fill circle!
circle.grid.3x3.fill grid-dots
circle.lefthalf.filled contrast!
clear square-x
clipboard clipboard
clock clock
clock.arrow.circlepath history
cloud cloud
cloud.bolt.rain.fill cloud-storm
cloud.drizzle.fill cloud-rain
cloud.fill cloud!
cloud.fog.fill cloud-fog
cloud.moon.fill moon-stars
cloud.rain.fill cloud-rain
cloud.snow.fill cloud-snow
cloud.sun.fill sun-wind
command command
cpu.fill cpu
creditcard credit-card
crop crop
cross.case.fill first-aid-kit
crown crown
crown.fill crown!
cup.and.saucer cup
curlybraces braces
cursorarrow pointer
cursorarrow.rays hand-click
cylinder.split.1x2.fill database
desktopcomputer device-desktop
doc file
doc.badge.plus file-plus
doc.fill file!
doc.on.clipboard clipboard-copy
doc.on.doc copy
doc.on.doc.fill copy!
doc.plaintext file-text
doc.plaintext.fill file-description!
doc.richtext file-text
doc.richtext.fill file-text!
doc.text file-text
doc.text.fill file-text!
doc.text.magnifyingglass file-search
doc.zipper file-zip
dollarsign.arrow.circlepath currency-dollar
dollarsign.circle.fill coin!
dot.radiowaves.up.forward rss
drop.fill droplet!
dumbbell.fill barbell
ellipsis dots
ellipsis.bubble.fill message-dots!
ellipsis.circle dots-circle-horizontal
ellipsis.rectangle.fill dots-circle-horizontal
envelope.fill mail!
equal equal
eraser.fill eraser
exclamationmark.circle alert-circle
exclamationmark.triangle alert-triangle
exclamationmark.triangle.fill alert-triangle!
externaldrive device-floppy
eye eye
eye.fill eye!
eye.slash eye-off
eye.slash.fill eye-off
eyeglasses eyeglass
eyes eye
eyes.inverse eye
face.smiling mood-smile
figure.walk.motion walk
film.fill movie
flag flag
flag.fill flag!
flame.fill flame!
folder folder
folder.badge.plus folder-plus
folder.fill folder!
fork.knife tools-kitchen-2
forward player-track-next
forward.end.fill player-skip-forward!
forward.fill player-track-next!
gamecontroller.fill device-gamepad-2!
gear settings
gearshape settings
gearshape.2 settings-cog
gearshape.fill settings!
gift gift
gift.fill gift!
globe world
globe.americas.fill world
gobackward.10 rewind-backward-10
goforward.10 rewind-forward-10
hammer hammer
hammer.fill hammer
hand.raised hand-stop
hand.raised.fill hand-stop
hand.tap.fill hand-finger
hand.thumbsup.fill thumb-up!
hand.wave hand-move
hand.wave.fill hand-stop
heart heart
heart.fill heart!
highlighter highlight
hourglass hourglass
house home
house.fill home!
info.circle info-circle
iphone device-mobile
iphone.gen3 device-mobile
italic italic
key key
key.fill key!
keyboard keyboard
keyboard.fill keyboard
lasso lasso
leaf.fill leaf
lightbulb bulb
lightbulb.fill bulb!
line.3.horizontal menu-2
line.3.horizontal.decrease.circle filter-2
link link
list.bullet list
list.bullet.rectangle.fill list-details
list.number list-numbers
location location
location.fill location!
lock.fill lock!
lock.open lock-open
lock.shield.fill shield-lock!
lock.slash.fill lock-off
macwindow app-window
macwindow.badge.plus app-window
macwindow.on.rectangle app-window
magnifyingglass search
magnifyingglass.circle zoom-scan
map.fill map
medal medal
menubar.rectangle layout-navbar
message.fill message!
mic microphone
mic.fill microphone!
mic.slash.fill microphone-off
microphone microphone
minus minus
minus.circle circle-minus
minus.magnifyingglass zoom-out
moon moon
moon.fill moon!
moon.stars.fill moon-stars
moon.zzz zzz
music.note music
network network
newspaper news
newspaper.fill news
nosign ban
note note
note.text notes
oval.portrait.fill oval-vertical
paintbrush.pointed brush
paintbrush.pointed.fill brush
paintpalette palette
paintpalette.fill palette!
paperclip paperclip
paperplane send
paragraph pilcrow
pause player-pause
pause.fill player-pause!
pawprint.fill paw!
pencil pencil
pencil.circle pencil
person.2 users
person.2.fill users
person.crop.circle user-circle
person.crop.circle.badge.plus user-plus
person.crop.circle.fill user-circle
person.crop.circle.fill.badge.checkmark user-check
person.crop.rectangle id
person.fill user!
phone phone
phone.down.fill phone-end
photo photo
photo.artframe photo
photo.fill photo!
photo.on.rectangle photo
pianokeys piano
pin pin
pin.fill pin!
pin.slash pinned-off
pip picture-in-picture
pip.enter picture-in-picture-on
pip.fill picture-in-picture!
play player-play
play.fill player-play!
play.rectangle player-play
play.rectangle.fill device-tv-old
play.tv.fill device-tv
plus plus
plus.circle circle-plus
plus.magnifyingglass zoom-in
plus.rectangle.on.rectangle copy-plus
plus.square square-plus
plus.square.on.square copy-plus
power power
printer printer
puzzlepiece puzzle
puzzlepiece.extension puzzle
puzzlepiece.extension.fill puzzle!
questionmark.circle help-circle
quote.opening quote
radio radio
rays loader
receipt.fill receipt!
rectangle rectangle
rectangle.bottomthird.inset.filled layout-bottombar!
rectangle.dashed.and.paperclip paperclip
rectangle.on.rectangle box-multiple
rectangle.split.1x2 layout-rows
rectangle.split.2x1 layout-columns
rectangle.stack.badge.plus library-plus
rectangle.stack.fill stack-2!
rectangle.topthird.inset.filled layout-navbar!
safari compass
safari.fill compass!
scope focus-2
scribble scribble
scribble.variable scribble
scroll script
scroll.fill script
server.rack server!
shield.lefthalf.filled shield-half
shippingbox.fill package
sidebar.left layout-sidebar
sidebar.right layout-sidebar-right
slider.horizontal.2.square adjustments-horizontal
slider.horizontal.3 adjustments-horizontal
slider.horizontal.below.rectangle adjustments-alt
smartphone device-mobile
sparkle sparkle
sparkle.magnifyingglass sparkles
sparkles sparkles
sparkles.rectangle.stack sparkles
speaker.slash volume-off
speaker.slash.fill volume-off
speaker.wave.1.fill volume-2
speaker.wave.2 volume
speaker.wave.2.fill volume
square square
square.3.layers.3d stack-3
square.and.arrow.down download
square.and.arrow.down.fill download
square.and.arrow.down.on.square download
square.and.arrow.up share-2
square.and.pencil edit
square.badge.plus square-plus
square.fill square!
square.grid.2x2 layout-grid
square.grid.2x2.fill layout-grid!
square.grid.3x3.fill apps!
square.on.circle.fill circle-square
square.on.square box-multiple
square.on.square.fill box-multiple!
square.stack stack-2
square.stack.3d.up.fill stack-3!
star star
star.fill star!
stop player-stop
stop.circle.fill player-stop!
strikethrough strikethrough
sun.max sun
sun.max.fill sun!
sunset sunset
tag tag
takeoutbag.and.cup.and.straw.fill paper-bag
terminal terminal
terminal.fill terminal-2
text.badge.plus text-plus
text.bubble message
text.bubble.fill message!
text.cursor cursor-text
text.magnifyingglass text-scan-2
text.quote blockquote
textformat typography
textformat.abc abc
textformat.size text-size
theatermasks.fill masks-theater
timer stopwatch
touchid fingerprint
tram.fill train
translate language
trash trash
tray.2.fill inbox
tray.fill inbox!
tray.full.fill inbox!
tree.fill tree
triangle.fill triangle!
underline underline
video video
video.fill video!
video.slash.fill video-off
wand.and.sparkles wand
wand.and.stars wand
waveform wave-sine
wrench.and.screwdriver.fill tools
xmark x
xmark.circle circle-x
xmark.circle.fill circle-x!
xmark.rectangle square-x
"""


def mapping() -> list[tuple[str, str, bool]]:
    entries = []
    for line in MAP.strip().splitlines():
        name, glyph = line.split()
        entries.append((name, glyph.rstrip("!"), glyph.endswith("!")))
    return entries


def fetch(work: Path) -> Path:
    subprocess.run(["npm", "pack", TABLER, "--silent"], cwd=work, check=True, capture_output=True)
    archive = next(work.glob("tabler-icons-*.tgz"))
    with tarfile.open(archive) as tar:
        tar.extractall(work, filter="data")
    return work / "package"


def elements(svg: str) -> str:
    """The glyph's elements without the `<svg>` around them and Tabler's invisible bounding square."""
    inner = re.sub(r"(?s)^.*?<svg[^>]*>", "", svg).rsplit("</svg>", 1)[0]
    inner = inner.replace('<path stroke="none" d="M0 0h24v24H0z" fill="none" />', "")
    return " ".join(inner.split())


def main() -> int:
    check = "--check" in sys.argv[1:]
    with tempfile.TemporaryDirectory() as work:
        package = fetch(Path(work))
        lines, missing = [], []
        for name, glyph, filled in mapping():
            path = package / "icons" / ("filled" if filled else "outline") / f"{glyph}.svg"
            if not path.exists():
                missing.append(f"{name} -> {glyph}{'!' if filled else ''}")
                continue
            lines.append(f"{name}\t{'f' if filled else 'o'}\t{glyph}\t{elements(path.read_text())}")
        if missing:
            print("missing in " + TABLER + ":\n  " + "\n  ".join(missing), file=sys.stderr)
            return 1
        if not check:
            OUT.mkdir(parents=True, exist_ok=True)
            (OUT / "symbols.txt").write_text("\n".join(lines) + "\n")
            (OUT / "LICENSE").write_text((package / "LICENSE").read_text())
            print(f"{len(lines)} symbols from {TABLER}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
