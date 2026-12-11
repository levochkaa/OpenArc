# Tab creation and retry

Logical tab allocation and browser creation are separate events. A tab keeps its stable sync ID, runtime ID, position, metadata and selection if its browser cannot be created.

## Contract

The tab controller emits the existing logical-created notification, then a creation state. The Swift driver delivers tab events on the main queue in FIFO order after the synchronous allocation call returns.

- `creating`: the controller asked the engine for the tab's page. Independent of page loading.
- `ready`: the page joined the existing record one main-queue turn after the engine created it. Does not mean the document finished loading.
- `failed`: the engine returned no page (`pageWithURLString:…` returned nil). No timeout turns an accepted, slow request into a failure.

Only failed records allow Retry. A retry keeps the runtime ID and asks the engine for a new page; the tab's current URL loads once ready. The admission Boolean reports whether an attempt started, even if the engine refuses again. Creating, ready, closed, and unknown records reject retries. A page created for a canceled record is not attached and does not recreate a logical tab.

The engine answers page requests synchronously with a page or nil, so a refusal allocates nothing. That allows reusing the ID after a refusal.

The model ignores outcomes for removed or dormant tabs and duplicate or obsolete transitions. After termination, late readiness force-closes the engine record before the driver can acknowledge and load it. Creation state is runtime-only: state changes and retries do not write a session snapshot, create a sync mutation or alter Undo references. Restart restores the durable logical tab and starts a fresh browser attempt.

## Native behavior

The content view distinguishes initial browser startup, tab creation and a creation error. Failed creation offers Retry, including in web-app windows. Reload and Force Reload retry a failed selected tab. The content host is hidden while waiting or failed so a previous page is not shown as the new tab. All controls use the existing AppKit components and localized strings.

## Scope and verification

Swift Testing covers model transitions, repeated refusal, retry admission, identity/order/selection preservation, ignored removed identities, remote projection and durable SQLite state. Offscreen AppKit tests cover the content states and its production Retry binding to the real model. Both application roots use that binding; Build checks those call sites and the Objective-C++/Swift delegate integration. The isolated test target does not compile the full application roots or Sparkle.

These checks do not launch the Chrome engine or prove real page loading, live input, or a real engine refusal. Renderer-process failure has a separate lifecycle. The subsequent [pending-navigation repair](pending-navigation.md) keeps newer local/remote addresses before attachment and starts loading only after the model receives ready. These slices include no Chromium changes or baseline updates.

Live focus after the loading overlay disappears also needs runtime verification. The pinned Chromium macOS responder implementation does not reject a hidden ancestor explicitly, so code review alone did not establish a focus regression. No speculative focus retry was added that could steal focus from address input. Extension popup/panel delegates retain their existing presentation; this slice adds recovery controls only to normal browser and web-app content.
