# Session write recovery

What the desktop app does when it cannot save a window's session. The window is the GPUI shell's
(`Desktop/openarc-shell`); the store and the sync service are the core's (`Core/openarc-core/src/store`,
`src/sync/service.rs`).

## A save

A window saves the session it shows as one write (`BrowserWindow::save_now`, `ProfileStorage::save_moved`, the core's
`write_session_batch`). One SQLite transaction holds the session, the sync baseline and tombstones, and the outbox rows
the change queues; a failure anywhere rolls all of it back.

The save names the tabs and folders the person moved (`Session::sync_moves`), so a drag goes up as a move of that tab and
wins or loses against another device's move of the same tab. The names are given only when nothing else changed place
since the last save: with them the core tells the server only the named moves, so a save that also carries other
changes of order is written without them and compared as a whole.

## A save that fails

- The window keeps what it shows and writes it again every 5 seconds (`SAVE_RETRY_DELAY`) and at the next edit. Nothing
  is kept per action: the next save that succeeds writes the session as it is then, in one request to the account.
- Sync stops for the profile (`SaveWatch`, `SyncCommand::PersistenceBlocked`): the core's service is told that local
  writes fail (`set_local_persistence_blocked`), pending pulls, pushes, retries and polling are cancelled, and a step
  that already runs is refused when it resumes. The account's session is therefore never shown over one that is not
  stored. Settings ▸ Accounts shows the issue.
- The first save that succeeds lets sync go on with a pull, so the unsent changes meet what other devices did meanwhile.
- A profile that binds to an account while its saves fail is refused (`LocalPersistenceBlocked`) and stays local.
- Closing a tab writes its Archive entry in the same transaction as the session without it
  (`Session::archive_closed`). When that write fails the tab returns to its row and no Undo step is recorded: a tab
  never leaves the window while neither the session nor the Archive has it.
- Undo of a removed tab that was not archived gives the tab a new identity (`Session::reopen_closed`): the account
  keeps the old identity deleted, and the core drops a deleted identity from a saved session.

Settings ▸ Advanced ▸ Save a Copy writes the session of the window as JSON (`session_recovery_json`). It holds Spaces,
folders and tabs, not cookies, credentials or a profile backup, and nothing imports it.

## Closing with a session that is not stored

A closure that would lose a session asks first (`windows/unsaved_close.rs`, `BrowserWindow::stored_or_asks`):
closing the last window of a profile, and Quit, which ends every window's session. The window saves, and when the
save fails shows "Close Without Saving Your Changes?" with Cancel, Retry and Close Without Saving.

- Cancel keeps the window; the save goes on being tried every 5 seconds.
- Retry saves again and closes when the save takes; while it fails the question shows again.
- Close Without Saving closes or quits. The changes made since the last save that succeeded are lost; they never
  reached the account, so other devices keep the session as it was. The answer covers that one closure.
- A second close or Quit while the question shows waits for its answer. Quit asks after its own warnings (open tabs,
  downloads).
- A window that is not the last of its profile closes without the question: its session lives on in the others, and
  the next one saves it. An incognito or Blank Window has no stored session.
- An update that installs while the computer is idle waits while a session is not stored: nobody is there to answer.
- The next window that saves lets sync go on (`SaveWatch::note`), also when the one that could not save is gone.

## Not in the shell

The AppKit interface kept a queue of unsaved actions and showed a banner with Retry and Save a Copy. The shell keeps
no queue (the next save that succeeds writes the session as it is then) and has no banner: Settings ▸ Accounts shows
that sync waits, and Settings ▸ Advanced has Save a Copy.

## Restore points

At launch the core keeps a copy of the profile's database once a day, the ten newest, in `Restore Points` beside it
(`store/snapshots.rs`). Help ▸ Restore Data schedules one; the next launch puts it in place once, before the database
opens, and first keeps a copy of what it replaces. If the restore choice cannot be saved, the Mac shows the error
and leaves the picker open without restarting. A join to an account keeps a restore point of the session as it was
(`store/join_tests.rs`).

## iOS

The iPhone and iPad apps run the same core service through the Swift kit (`BrowserSyncService`,
`BrowserSQLiteSessionStore`), which stops sync the same way while the app's writes fail
(`BrowserSyncPersistenceGuardTests`).

## Verification

- `script/test_shell_sync.sh`, scenario `persistence-retry`: a window drags, renames and deletes while SQLite refuses
  its writes; nothing is queued and nothing reaches the server; the first save that succeeds sends the changes, the
  acknowledgement is lost and the identical request is sent again; another device's stale edit of the deleted tab does
  not bring it back. `desktop-local-auto-archive` covers a profile that cannot bind while its saves fail,
  `desktop-persistent-close` a pinned tab's reset that cannot be saved, `desktop-confirmed-close` and
  `desktop-archive-restore` a close and a restoration whose write fails, and `desktop-persistent-removal` Undo of a
  removal.
- The shell's unit tests cover `SaveWatch`, the move names of a save, a refused Archive write, Undo of a removal and
  the closing question's decisions (`sync.rs`, `session.rs`, `session/undo.rs`, `windows/unsaved_close.rs`).
- The Windows and Linux scenario's `unsaved-*` steps (`script/gpui_shell/checks.py`) make saves fail through the
  control file's `save-failure on`, close the window and quit, and check that the question shows, that Cancel keeps
  the window, that Retry asks again while saves fail, and that the session is stored again after `save-failure off`.
- The core's tests cover the store's transaction, the restore points and the join's restore point.
