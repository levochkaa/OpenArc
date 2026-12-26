# Confirmed desktop tab close and Archive

In the GPUI shell, `close_tab_asking` (`Desktop/openarc-shell/src/ui/window/asked_close.rs`) starts such a close: the tab keeps its row until the engine reports the page closed, and stays when the engine reports `CloseKept`. The rest of this document describes the rules as the earlier Mac interface had them, by its type names.

Manual Close for a Today tab waits for the engine outcome. `BrowserChromeModel` installs a request nonce before `requestCloseTab`, including when an engine-less tab can finish immediately. Admission leaves the logical tab intact. Repeated requests for the same pending tab are ignored.

Manually closing a Chrome engine page runs `beforeunload` (showing Chrome's own dialog over the page), pagehide, and unload before closing (`runsUnloadHandlersOnClose`). Stay on Page keeps the tab and reports `.cancelled` (`chromePageDidCancelClose:`). Browser identity and a request nonce reject stale replies. Leaving the page does not count as completion; only the page's close (`webKitPageDidRequestClose:`) reports `.closed`. Pages without unload handlers close immediately.

Cancellation clears the request without deleting the tab or registering a close action. Independent URL, metadata, readiness and selection changes remain current. Navigation accepted before the request resumes after cancellation. Pin/Favorite promotion during a pending Today Close retains the persistent identity and makes its closed engine dormant. Remote or structural removal supersedes local confirmation without a second local action.

## Atomic recovery and persistence

On confirmed manual Today Close, the model captures current metadata, creates one fixed archive ID and writes its recovery entry, the remaining session snapshot and the ordinary sync deletion/outbox atomically. The entry preserves the source tab identity, URL, override, title, original Space and activity. A newer selection remains selected. Duplicate callbacks do not repeat the write. The Archive is profile-local; the remote client receives the deletion, not this manual recovery entry.

During an unfinished remote projection, SQLite can contain a remote URL while the live page retains its current URL. The Archive write carries a fixed pre-close projection that includes pending engine creations. SQLite checks the Archive receipt before applying this projection, then validates and archives the live row in the same transaction. This emits only the deletion and cannot replay a stale projection after an already-committed Archive action. A SQL failure rolls back projection, recovery and outbox together.

The engine is already closed when `.closed` arrives. A failed SQLite write retains the exact Archive action and snapshot in the existing FIFO and blocks sync. Later ordinary edits keep their order; Retry commits the same archive ID and payload. The session buffer remains in memory until a successful commit; it does not promise crash recovery for a write the database never accepted.

The normal Close history marker is reserved at logical confirmation, before attempting storage. Persistence failure disables executing browser history. This preserves Close→New Tab ordering when a later edit retries the earlier failed write. A committed deletion uses the existing durable v4 outbox; lost acknowledgements retain mutation IDs and bytes across retry and restart.

## Undo and Redo

`BrowserTabUndoManager` retains Foundation's history and native responder routing. A tab action is a named marker with a unique target. Undo/Redo preflight its asynchronous business action before transferring that marker through Foundation. Only successful engine/storage completion registers its inverse. Cancellation keeps the original action and the remaining branch. Pending transitions disable further Undo/Redo, while ordinary new actions remain available.

Native text actions remain Foundation actions. Tab registrations wait for an open native group to close so a marker cannot misidentify a mixed group. New edits during pending Undo clear its obsolete redo branch without losing those edits. If an outstanding Redo commits after a new edit cleared its old branch, its inverse becomes the newest Undo at actual completion. Reset epochs and request nonces reject stale or duplicate history callbacks. Native menu/keyboard delivery is unchanged; synthetic grouping/action tests do not prove physical input delivery.

Undo Close consumes the Archive entry and creates a fresh tab ID in one transaction before allocating an engine. It restores content, insertion position and applicable selection and reconnects the original creation-history reference. The old tombstone stays terminal. A failed restore keeps the chosen fresh ID and original action pending; Retry rebuilds its snapshot from the latest live edits. It does not replay a stale full snapshot over tabs or renames added during the failure. The ordinary session Retry and close/quit recovery Retry both finish this operation.

Redo Close requests engine confirmation again, creates a new archive ID for the new incarnation and transfers history only after persistence succeeds. Cancel leaves the tab and Redo branch intact. Undo Create also waits for confirmation but creates no recovery entry. A known dormant pinned/Favorite tab has no engine to confirm; Undo Create removes its logical identity directly and durably. Creation Redo preserves a folder only when it still belongs to the destination Space, otherwise restoring at that Space's pinned root.

An already-consumed or cleared Archive entry cannot be restored through stale history. The obsolete action is dropped with an Archive error. If the original Space is gone, Undo cancels and retains recovery; the native Archive surface can select a destination explicitly. Undo history itself is session-local and does not survive restart.

## Persistent tab unload

The explicit Favorite and selected pinned-tab Close actions now use the same tokenized engine confirmation. Admission marks only the pending request. It does not reset the URL, mark the engine dormant, change selection or write a session. Refusal and Cancel leave the live page and independent edits intact. Ready events that arrive while the request is pending remain valid.

After `.closed`, current placement determines the retained-tab behavior. A Favorite keeps its latest URL; a pinned tab resets to its current home URL. Stable identity, placement, folder and sibling rank survive. Only a still-selected tab changes the active selection, using a fallback that excludes dormant pinned engines. With no live fallback, selection clears. Unload registers no Archive entry or user Undo. A failed reset write remains in the ordinary ordered session buffer; Retry commits it before later edits and sync stays blocked until recovery.

If the tab became Today while confirmation was pending, unloading must not turn into a logical deletion. The model retains its latest state and stable ID, replacing only the closed runtime. This replacement makes no persistence mutation. Favorites changing to pinned tabs and pinned tabs changing to Favorites follow their final persistent placement. Remote/structural removal and shutdown supersede a pending request through their existing explicit policies.

Reopen publishes the new runtime and selection synchronously. Its later allocation callback can update the title for the matching current URL only while that title still equals the value captured at reopen. Newer title changes remain intact. It cannot restore an old placement, override a newer selection, clear a subsequent dormant state or persist a stale snapshot. Retired allocation IDs remain suppressed, and obsolete pending-reopen maps are cleared, including another unload before allocation or an unpin followed by replacement. Completing a pending reopen notifies derived Archive controls even when newer metadata makes its allocation callback obsolete. A failed replacement uses normal creation Retry.

The sidebar's existing distinction is retained: a selected pin unloads/resets; removing an unselected pin follows the logical-removal path below. Explicit force/already-closed paths bypass confirmation. Window/quit and structural removal have separate policies.

## Persistent logical removal

Manual `closeTab` on a Favorite or pinned identity captures a logical-removal intent before requesting engine confirmation. The unselected pinned sidebar row uses this path. Admission/refusal/Cancel do not remove the row, write a session or register Undo. A known dormant tab can be removed directly because no native engine remains to confirm.

Once confirmed, removal follows that same stable identity even if its Space, folder or placement changed while the request was pending. The current metadata and selection become the Undo snapshot. The session deletion and ordinary sync mutation use the existing ordered persistence path; no Archive entry is created, including after a late move to Today. Duplicate callbacks cannot repeat the action. Remote/structural removal and shutdown supersede the pending local action through their existing policies.

When a selected tab is logically removed, fallback selection skips dormant pinned engines. It selects a live sidebar neighbor or clears selection if none remains. The shared confirmed-close finalizer applies this rule to Today Archive as well; choosing an awaiting manual-close tab is still blocked by the existing interaction guard.

History explicitly distinguishes creation, Archive and logical removal. Undo logical removal commits a fresh identity before publishing a runtime, retaining applicable placement, home URL, folder, rank and selection. Redo keeps the removal intent across later placement changes and waits for confirmation again; Cancel keeps its branch. Both directions use the existing FIFO and commit hooks, and a failed Undo retains its chosen fresh ID across Retry. Neither direction inserts or consumes Archive. A nil Archive ID cannot identify this history kind: ordinary Archive with a legacy store also has no durable entry.

## Local automatic archival

A profile with no sync owner keeps the existing 30-day default and current-Space policy. A sweep captures at most 100 expired Today tabs, excluding the selected tab, Favorites and pinned tabs. It requests one engine confirmation at a time and registers no user Undo. Cancellation keeps the tab and advances to the next captured candidate; it does not retry the cancelled tab in that sweep.

Admission and final closure both read durable ownership. Bound, paused and signed-out profiles use the conditional sync scheduler; ownership-read failure cannot fall back to a local delete. Before writing Archive, the model checks the candidate's original Space and activity against current placement, selected Space/tab and lifetime. Failed session writes, remote projection, pending history and Archive operations stop local admission.

Selecting an automatic candidate remains possible and invalidates that request even if the clock cannot advance. If eligibility changes after native closing starts, final closure preserves the logical tab and replaces its engine with a new runtime ID. Its stable sync ID, current URL/metadata, order and selection stay unchanged. The replacement updates creation history and remembered selections without changing persistence. Late callbacks for the old or replacement allocation cannot duplicate the tab. Loading may restart because the original engine has already closed; preserving its page's in-memory state is not promised.

Confirmed eligible closure uses the same atomic Archive/session transaction and FIFO Retry as manual Close. First sync adoption is blocked while local persistence is failed, preventing an uncommitted local expiry from becoming an unconditional synced deletion after adoption. Existing owned profiles can resume while blocked, but network writes remain gated until recovery.

## Scope and evidence

Structural deletion, remote force-close and window/quit approval retain separate policies. This does not implement beforeunload approval for every close source. Synchronized automatic expiry continues to use the existing conditional server protocol and waits for outstanding close requests. Legacy non-Archive stores can retain confirmed local deletion behavior without durable recovery; production normal profiles use SQLite.

Model tests use real SQLite with controlled engine outcomes. They cover atomic Archive/deletion, rollback/FIFO Retry, fresh-ID consumption, multiple Undo/Redo, cancellation, new actions during pending transitions, original creation references, missing entries, dormant engines, closure Retry, cross-Space folders and live-URL projection with pending creation. Store tests cover exact Archive replay after later edits. The HTTP scenario uses two production sync clients and PostgreSQL for SQL failure, immutable lost-ACK replay, restoration, Redo, reopen and tombstone dominance.

These seams do not exercise a real page's `beforeunload` on the Chrome engine, Chrome's dialog, or the live callback sequence. The product browser remains unlaunched.
