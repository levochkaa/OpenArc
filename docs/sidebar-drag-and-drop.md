# Sidebar drag and drop

The contract the GPUI shell's sidebar follows. A drag works on a shared tab tree: a drop destination names a container and the next sibling's stable ID. It never passes a visible-row index into an unrelated flat tab array.

## Interaction contract

- Dragging between temporary, pinned and app tabs changes placement using the existing model rules. App capacity remains enforced; app-grid drops accept one tab. Command-click toggles selection across pinned and temporary rows, and Shift-click selects a range in visible tree order. Hidden collapsed children are not added by a range selection. Groups preserve their relative order when moving between pinned folders, temporary sections and spaces.
- The pointer chooses the destination. A list shows one insertion cue in the real gap; list items do not reorder during hover.
- Starting to drag a single tab activates it. The tab stays active after a cancelled or no-op drop. An explicit multi-selection or a folder keeps the current tab. A tab from another Space is not activated, so starting a drag never switches Spaces.
- Dropping on a space header inserts at the start of its pinned section. Dropping on a folder body inserts at the start of that folder. Both use a stronger row highlight, not an insertion line.
- The Space icons in the sidebar footer accept drags. Resting on another Space's icon for 0.1 s switches to that Space, so the drop can land anywhere in its list. A drop on an icon moves the items to the top of their section there, like Move to: temporary tabs above its temporary tabs, pinned tabs and folders above its pinned items. Favorites and items already in that Space stay put. The icon under the pointer shows its hover background.
- Expanded folder children support insertion between siblings. An outside insertion follows the entire visible subtree, not the folder header. A collapsed folder's visible gap has one destination even when hidden children lie between the visible siblings.
- The app grid previews the actual planned order. Preview dimensions match the future cell, including stretched partial rows. An empty app target uses existing chrome spacing instead of moving the list when the gesture begins.
- After the app grid expands, leaving it holds the actual allocated height until release. A neutral empty cell marks the available space. The list therefore does not move away from the pointer when the projected app item is removed.
- The preview keeps the normalized grab point captured on mouse-down. This remains true if the source row moves before the drag threshold or the preview changes between a row and a tile.
- On release, the preview travels to the final row/cell. The real moved rows remain hidden until it arrives; they do not fly independently from their old positions. Hidden destinations merge into the visible folder/space header. The settling preview can be picked up immediately for another drag.
- An insertion cue has a small hollow ring in the row margin. The line starts at the ring's edge and avoids the floating preview, so the destination remains visible without drawing a line through preview text. The ring stays in the margin because the opaque preview usually covers the gap.
- Edge autoscroll updates both the viewport and drop geometry. Offscreen rows and other cached space pages cannot advertise a drop in the active page.
- Escape, release outside a valid destination, loss of window/application activity, closure and removal of the source clean up the session. Cancelled gestures do not change tab order. No system copy/plus badge is involved.
- Links dragged from a page or another app use the same insertion line and highlights. Each link opens as a background tab at the line: pinned in a pinned section, folder or on the Space header, temporary in Today; the selection stays. Web addresses, files and dragged text that is a web address count as links; Favorites take none.

## Owners

| Component | Responsibility |
| --- | --- |
| The core's `sidebar` (`Core/openarc-core/src/sidebar.rs`) | The arrangement as one tree: ordered siblings and folder subtrees, shared by the rows and by move planning; a drop plan moves tabs or a folder to a container before a sibling |
| `Session` (`Desktop/openarc-shell/src/session`, `session/pick.rs`) | Commits a drop: revalidates the identities, keeps placement and selection, and names the moved tabs to sync |
| `ui/window/sidebar_drop.rs` | Where a drag lands, from the rows the list laid out: hit frames, the insertion line and the folder and Space highlights |
| `ui/window/sidebar_drag.rs` | What a drag does besides landing: edge scrolling, switching Spaces from the margin, the Split View offer, Option to copy, links and files dragged in |
| `ui/window/favorites_drag.rs` | The Favorites while a tab is over them: the planned order, the grid's height held until the drag ends |

Pointer motion updates the preview and the feedback, not every sidebar row. The list's own layout supplies every row frame: there are no estimated row positions. List order stays fixed during a drag; viewport changes rebase the geometry. An anchor that disappeared is rejected rather than silently becoming an append.

## Verification

The core's tests cover the tree and its drop plans (`sidebar.rs`, `sidebar/pinned_rows_tests.rs`); the shell's cover where a drag lands and what a drop commits (`ui/window/sidebar_drop.rs`, `session/pick.rs`, `session.rs`). The scenario's drag steps play real pointer drags and run only while nobody uses the Mac (`script/gpui_shell/parity.py --pointer`); [gpui-parity.md](gpui-parity.md) lists them under **Drag and drop**.
