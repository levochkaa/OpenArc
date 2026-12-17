// BrowserShareFlowController.swift

import AppKit
import Foundation

// MARK: - BrowserShareFlowController

/// Share Space…, Share Folder… and adding a shared link: the questions asked
/// in the window, the server calls and what is copied.
@MainActor final class BrowserShareFlowController {
    // MARK: Private

    private let isCurrent: (BrowserChromeModel, NSWindow?) -> Bool
    private let openAccountSettings: () -> Void
    private var isBusy = false

    init(isCurrent: @escaping (BrowserChromeModel, NSWindow?) -> Bool, openAccountSettings: @escaping () -> Void) {
        self.isCurrent = isCurrent
        self.openAccountSettings = openAccountSettings
    }

    static func copiedMessage(_ kind: BrowserShareKind) -> String {
        switch kind {
        case .boost: BrowserAppLanguage.localized(
                "browser.toast.copied_boost_url",
                value: "Copied Boost URL",
                comment: "A Boost link.",
            )
        case .easel: BrowserAppLanguage.localized(
                "browser.toast.copied_easel_url",
                value: "Copied Easel URL",
                comment: "An Easel link.",
            )
        case .folder: BrowserAppLanguage.localized(
                "browser.toast.copied_folder_url",
                value: "Copied Folder URL",
                comment: "A folder link.",
            )
        case .quote, .space, .split: BrowserAppLanguage.localized(
                "browser.toast.copied_shared_url",
                value: "Copied Shared URL",
                comment: "A shared link.",
            )
        }
    }

    // MARK: Internal

    /// Publishes a Space or folder after asking, then copies its link.
    func share(
        _ kind: BrowserShareKind,
        sourceID: String,
        model: BrowserChromeModel,
        store: BrowserShareStore,
        window: NSWindow?,
    ) {
        guard model.windowMode == .normal, !isBusy else { return }
        guard store.canPublish, let owner = store.owner else {
            ask(
                BrowserStrings.shareSignInTitle,
                detail: BrowserStrings.shareSignInDetail,
                confirm: BrowserStrings.shareOpenSettings,
                in: window,
            ) { [openAccountSettings] in openAccountSettings() }
            return
        }
        if kind == .split {
            shareSplit(sourceID: sourceID, model: model, store: store, owner: owner, window: window)
            return
        }
        if kind == .easel || kind == .boost {
            shareDocument(kind, sourceID: sourceID, owner: owner, model: model, store: store, window: window)
            return
        }
        let collection = kind == .folder
            ? model.shareCollection(forFolderID: sourceID)
            : model.shareCollection(forSpaceID: sourceID)
        guard let collection else {
            tell(BrowserStrings.shareNothingTitle, detail: BrowserStrings.shareNothingDetail(kind), in: window)
            return
        }
        isBusy = true
        Task { [weak self] in
            if store.loadState == .idle {
                await store.refresh()
            }
            guard let self else { return }
            isBusy = false
            guard store.owner == owner else { return }
            let previous = store.link(forSourceID: collection.sourceID, kind: kind)
            ask(
                BrowserStrings.shareConfirmTitle(collection.title),
                detail: BrowserStrings.shareConfirmDetail(
                    kind: kind,
                    tabs: collection.tabCount,
                    sharedOn: previous?.updatedAt,
                ),
                confirm: BrowserStrings.shareConfirmAction,
                in: window,
            ) { [weak self] in
                self?.publish(
                    kind == .folder ? .folder(collection) : .space(collection),
                    owner: owner,
                    store: store,
                    model: model,
                    window: window,
                )
            }
        }
    }

    /// Reads a shared link and adds it after asking: a Space, a folder or a Boost. An Easel's link opens its page.
    @discardableResult func addShared(
        id: String, model: BrowserChromeModel, store: BrowserShareStore, window: NSWindow?,
    ) -> Task<Void, Never>? {
        guard !isBusy, model.shareStore === store, let destination = model.shareDestination else { return nil }
        isBusy = true
        return Task { [weak self] in
            let content: Result<BrowserSharedContent, Error>
            do {
                content = try await .success(store.content(id: id))
            } catch {
                content = .failure(error)
            }
            guard let self else { return }
            isBusy = false
            guard isCurrent(model, window), model.shareStore === store else { return }
            // A late answer belongs to the original Space and account, including links without a confirmation.
            if case .success(let received) = content, received.id != id { return }
            guard destination == model.shareDestination else {
                if case .success(let received) = content, received.kind == .split {
                    tell(BrowserStrings.shareSplitChanged, detail: nil, in: window)
                }
                return
            }
            switch content {
            case .success(let content) where content.kind == .split:
                guard let split = content.split else {
                    tell(BrowserStrings.shareSplitChanged, detail: nil, in: window)
                    return
                }
                askSplit(
                    split,
                    title: BrowserStrings.shareSplitFallback,
                    message: BrowserStrings.shareSplitAdd,
                    action: BrowserStrings.downloadsOpen,
                    in: window,
                ) {
                    [weak self] in
                    guard let self, isCurrent(model, window) else { return }
                    guard model.addSharedSplit(split, to: destination) else {
                        tell(BrowserStrings.shareSplitChanged, detail: nil, in: window)
                        return
                    }
                }
            case .success(let content) where content.kind == .boost:
                confirmAddingBoost(content, model: model, destination: destination, window: window)
            case .success(let content) where content.kind == .easel:
                if let url = content.pageURL,
                   BrowserShareConversion.isWebAddress(url.absoluteString) { model.openURLInNewTab(url) }
            default:
                addSharedTabs(content, model: model, destination: destination, window: window)
            }
        }
    }

    private func shareSplit(
        sourceID: String,
        model: BrowserChromeModel,
        store: BrowserShareStore,
        owner: BrowserShareStore.Owner,
        window: NSWindow?,
    ) {
        guard isCurrent(model, window), model.shareStore === store, let destination = model.shareDestination,
              let selection = model.splitShareSelection(groupID: sourceID),
              let json = coreShareSplitRequest(sourceId: sourceID, split: selection.split)
        else {
            tell(BrowserStrings.shareSplitInvalid, detail: nil, in: window)
            return
        }
        let split = selection.split
        let document = BrowserShareDocument(kind: .split, sourceID: sourceID, title: split.title, json: json)
        isBusy = true
        Task { [weak self] in
            // A second share replaces the existing link. Ask about the current version, even after a previous visit.
            guard store.owner == owner else {
                self?.isBusy = false
                return
            }
            await store.refresh()
            guard let self else { return }
            isBusy = false
            guard isCurrent(model, window) else { return }
            guard store.loadState == .loaded else {
                if case .failed(let detail) = store.loadState {
                    tell(BrowserStrings.shareFailed, detail: detail, in: window)
                }
                return
            }
            let previous = store.link(forSourceID: sourceID, kind: .split)
            let unchanged = {
                model.shareDestination == destination && model
                    .splitShareSelection(groupID: sourceID) == selection &&
                    store.link(forSourceID: sourceID, kind: .split) == previous
            }
            guard unchanged() else {
                tell(BrowserStrings.shareSplitChanged, detail: nil, in: window)
                return
            }
            askSplit(
                split, title: BrowserStrings.shareSplitTitle, message: previous == nil
                    ? BrowserStrings.shareSplitConfirm
                    : BrowserStrings.shareSplitUpdate,
                action: BrowserStrings.shareConfirmAction, in: window,
            ) { [weak self] in
                self?.publish(
                    .document(document),
                    owner: owner,
                    store: store,
                    model: model,
                    window: window,
                    unchanged: unchanged,
                )
            }
        }
    }

    private func askSplit(
        _ split: CoreSharedSplit,
        title: String,
        message: String,
        action: String,
        in window: NSWindow?,
        confirm: @escaping () -> Void,
    ) {
        let alert = BrowserAlert()
        alert.messageText = title
        alert.informativeText = message + "\n\n" + split.sharingPreview
        alert.addButton(withTitle: action)
        alert.addButton(withTitle: BrowserStrings.shareCancel, role: .cancel)
        isBusy = true
        present(alert, in: window) { [weak self] response in
            self?.isBusy = false
            if response == .alertFirstButtonReturn { confirm() }
        }
    }

    /// An Easel's view-only link or a Boost's: asks, publishes, then copies the link.
    private func shareDocument(
        _ kind: BrowserShareKind,
        sourceID: String,
        owner: BrowserShareStore.Owner,
        model: BrowserChromeModel,
        store: BrowserShareStore,
        window: NSWindow?,
    ) {
        let document = kind == .easel ? model.easelShareDocument(id: sourceID) : model.boostShareDocument(id: sourceID)
        guard let document else {
            tell(BrowserStrings.shareNothingTitle, detail: BrowserStrings.shareNothingDetail(kind), in: window)
            return
        }
        isBusy = true
        Task { [weak self] in
            if store.loadState == .idle {
                await store.refresh()
            }
            guard let self else { return }
            isBusy = false
            guard store.owner == owner else { return }
            let previous = store.link(forSourceID: document.sourceID, kind: kind)
            ask(
                BrowserStrings.shareConfirmTitle(document.title),
                detail: BrowserStrings.shareConfirmDocumentDetail(document, sharedOn: previous?.updatedAt),
                confirm: BrowserStrings.shareConfirmAction,
                in: window,
            ) { [weak self] in
                self?.publish(.document(document), owner: owner, store: store, model: model, window: window)
            }
        }
    }

    private func addSharedTabs(
        _ content: Result<BrowserSharedContent, Error>,
        model: BrowserChromeModel,
        destination: BrowserChromeModel.ShareDestination,
        window: NSWindow?,
    ) {
        guard model.canImportSidebar, model.supportsSpaces else {
            tell(BrowserStrings.shareAddUnavailable, detail: nil, in: window)
            return
        }
        switch content {
        case .failure(let error):
            let removed = (error as? BrowserShareError) == .notFound
            tell(
                removed ? BrowserStrings.shareRemovedTitle : BrowserStrings.shareAddFailed,
                detail: removed ? BrowserStrings.shareRemovedDetail : BrowserShareStore.message(for: error),
                in: window,
            )
        case .success(let content) where content.kind == .quote || content.tabCount == 0:
            tell(BrowserStrings.shareRemovedTitle, detail: BrowserStrings.shareRemovedDetail, in: window)
        case .success(let content):
            confirmAdding(content, model: model, destination: destination, window: window)
        }
    }

    /// A shared Boost: added after asking, and a Boost with JavaScript asks whether to keep it.
    private func confirmAddingBoost(
        _ content: BrowserSharedContent,
        model: BrowserChromeModel,
        destination: BrowserChromeModel.ShareDestination,
        window: NSWindow?,
    ) {
        guard let json = content.boostJSON, !model.isIncognito,
              let preview = coreBoostFromShare(boostJson: json, syncId: "", keepsJavaScript: true)
        else {
            tell(BrowserStrings.shareAddBoostUnavailable, detail: nil, in: window)
            return
        }
        let host = preview.host
        let hasJavaScript = !preview.javaScript.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        let add = { [weak self, weak model] (keepsJavaScript: Bool) in
            guard let self, let model, isCurrent(model, window), model.shareDestination == destination else { return }
            guard model.addSharedBoost(json: json, keepsJavaScript: keepsJavaScript) != nil else {
                tell(BrowserStrings.shareAddFailed, detail: nil, in: window)
                return
            }
            model.viewBoosts()
            window?.makeKeyAndOrderFront(nil)
        }
        guard hasJavaScript else {
            ask(
                BrowserStrings.shareAddTitle(content.title ?? host),
                detail: String(format: BrowserStrings.shareAddBoostFormat, host),
                confirm: BrowserStrings.shareAddBoostAction,
                in: window,
            ) { add(false) }
            return
        }
        let alert = BrowserAlert()
        alert.alertStyle = .warning
        alert.messageText = String(format: BrowserStrings.shareAddBoostScriptTitleFormat, host)
        alert.informativeText = String(format: BrowserStrings.shareAddBoostScriptDetailFormat, host)
        alert.addButton(withTitle: BrowserStrings.shareAddBoostWithoutScript)
        alert.addButton(withTitle: BrowserStrings.shareCancel, role: .cancel)
        alert.addButton(withTitle: BrowserStrings.shareAddBoostWithScript, role: .destructive)
        present(alert, in: window) { response in
            switch response {
            case .alertFirstButtonReturn: add(false)
            case .alertThirdButtonReturn: add(true)
            default: break
            }
        }
    }

    private func publish(
        _ request: BrowserShareRequest,
        owner: BrowserShareStore.Owner,
        store: BrowserShareStore,
        model: BrowserChromeModel,
        window: NSWindow?,
        unchanged: (() -> Bool)? = nil,
    ) {
        isBusy = true
        Task { [weak self, model, store, window] in
            if let unchanged {
                guard let self else { return }
                guard isCurrent(model, window), unchanged() else {
                    isBusy = false
                    if isCurrent(model, window) { tell(BrowserStrings.shareSplitChanged, detail: nil, in: window) }
                    return
                }
            }
            let result: Result<BrowserSharedLink, Error>
            do {
                result = try await .success(store.publish(request, for: owner))
            } catch {
                result = .failure(error)
            }
            guard let self else { return }
            isBusy = false
            guard store.owner == owner, request.kind != .split || isCurrent(model, window) else { return }
            switch result {
            case .failure(let error) where request.kind == .split && BrowserShareError.isUnsupportedKind(
                error,
                of: request,
            ):
                tell(BrowserStrings.shareSplitUnavailable, detail: nil, in: window)
            case .failure(let error) where BrowserShareError.isUnsupportedKind(error, of: request):
                tell(
                    request.kind == .easel
                        ? BrowserStrings.shareUnavailableEasel
                        : BrowserStrings
                            .shareUnavailableBoost,
                    detail: BrowserStrings.shareUnavailableDetail,
                    in: window,
                )
            case .failure(let error):
                tell(BrowserStrings.shareFailed, detail: BrowserShareStore.message(for: error), in: window)
            case .success(let link):
                guard isCurrent(model, window), model.shareStore === store else { return }
                let pasteboard = NSPasteboard.general
                pasteboard.clearContents()
                pasteboard.setString(link.url.absoluteString, forType: .URL)
                guard pasteboard.setString(link.url.absoluteString, forType: .string) else {
                    tell(
                        BrowserAppLanguage.localized(
                            "browser.toast.link_copy_failed",
                            comment: "Published link unavailable on clipboard.",
                        ),
                        detail: link.url.absoluteString,
                        in: window,
                    )
                    return
                }
                let open: @MainActor () -> Void = { [weak self, weak model, weak store, weak window] in
                    guard let self, let model, let store, isCurrent(model, window),
                          model.shareStore === store, store.owner == owner, store.links.contains(link) else { return }
                    model.openURLInNewTab(link.url)
                }
                if let show = model.onActionToast {
                    show(BrowserActionToast(
                        text: Self.copiedMessage(link.kind),
                        actionTitle: BrowserStrings.shareOpenLink,
                        action: open,
                    ))
                    return
                }
                ask(
                    BrowserStrings.shareCopiedTitle(link.title),
                    detail: BrowserStrings.shareCopiedDetail(link.url.absoluteString),
                    confirm: BrowserStrings.shareDone,
                    alternate: BrowserStrings.shareOpenLink,
                    in: window,
                    onAlternate: { open() },
                ) {}
            }
        }
    }

    private func confirmAdding(
        _ content: BrowserSharedContent,
        model: BrowserChromeModel,
        destination: BrowserChromeModel.ShareDestination,
        window: NSWindow?,
    ) {
        let title = content.title ?? BrowserStrings.pinnedTabFolderDefaultTitle
        let spaceTitle = model.spaces.first { $0.id == model.selectedSpaceID }?.title
        ask(
            BrowserStrings.shareAddTitle(title),
            detail: BrowserStrings.shareAddDetail(
                kind: content.kind,
                tabs: content.tabCount,
                folders: content.folderCount,
                into: spaceTitle,
            ),
            confirm: content.kind == .folder ? BrowserStrings.shareAddFolderAction : BrowserStrings.shareAddSpaceAction,
            in: window,
        ) { [weak self, weak model] in
            guard let self, let model, isCurrent(model, window), model.shareDestination == destination else { return }
            add(content, to: model, window: window)
        }
    }

    private func add(_ content: BrowserSharedContent, to model: BrowserChromeModel, window: NSWindow?) {
        switch content.kind {
        case .folder:
            guard let spaceID = model.selectedSpaceID ?? model.spaces.first?.id,
                  model.addImportedFolder(BrowserShareConversion.importedFolder(from: content), toSpaceID: spaceID)
                  != nil
            else {
                tell(BrowserStrings.shareAddFailed, detail: nil, in: window)
                return
            }
        case .quote,
             .space:
            let before = Set(model.spaces.map(\.id))
            let result = model.importSidebar(BrowserImportedSidebar(
                spaces: [BrowserShareConversion.importedSpace(from: content)],
                favorites: [],
            ))
            guard result.spaceCount > 0, let added = model.spaces.first(where: { !before.contains($0.id) }) else {
                tell(BrowserStrings.shareAlreadyAdded, detail: nil, in: window)
                return
            }
            model.selectSpace(id: added.id)
        case .boost,
             .easel,
             .split:
            return
        }
        window?.makeKeyAndOrderFront(nil)
    }

    private func tell(_ message: String, detail: String?, in window: NSWindow?) {
        let alert = BrowserAlert()
        alert.messageText = message
        alert.informativeText = detail ?? ""
        present(alert, in: window) { _ in }
    }

    private func ask(
        _ message: String,
        detail: String,
        confirm: String,
        alternate: String? = nil,
        in window: NSWindow?,
        onAlternate: @escaping () -> Void = {},
        onConfirm: @escaping () -> Void,
    ) {
        let alert = BrowserAlert()
        alert.messageText = message
        alert.informativeText = detail
        if let alternate {
            // Escape dismisses the copied-link message without opening the link.
            alert.addButton(withTitle: confirm, role: .cancel)
            alert.addButton(withTitle: alternate)
        } else {
            alert.addButton(withTitle: confirm)
            alert.addButton(withTitle: BrowserStrings.shareCancel, role: .cancel)
        }
        present(alert, in: window) { response in
            switch response {
            case .alertFirstButtonReturn: onConfirm()
            case .alertSecondButtonReturn where alternate != nil: onAlternate()
            default: break
            }
        }
    }

    private func present(
        _ alert: BrowserAlert,
        in window: NSWindow?,
        completion: @escaping (NSApplication.ModalResponse) -> Void,
    ) {
        if let window, window.attachedSheet == nil {
            window.makeKeyAndOrderFront(nil)
            alert.beginSheetModal(for: window, completionHandler: completion)
        } else {
            completion(alert.runModal())
        }
    }
}
