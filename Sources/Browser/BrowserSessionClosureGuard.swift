// BrowserSessionClosureGuard.swift

import Foundation

// MARK: - BrowserSessionClosureGuard

/// Runs before teardown. Modal confirmation can deliver new model callbacks,
/// so every profile is checked again after the user responds.
@MainActor enum BrowserSessionClosureGuard {
    enum Decision {
        case cancel
        case retry
        case discardUnsaved
    }

    static func prepare(
        models: () -> [BrowserChromeModel],
        confirmation: ([BrowserChromeModel]) -> Decision,
    ) -> Bool {
        while true {
            let failed = models().filter { !$0.prepareSessionForClosure() }
            guard !failed.isEmpty else { return true }
            switch confirmation(failed) {
            case .cancel:
                return false
            case .retry:
                continue
            case .discardUnsaved:
                // Discard is the final choice for this closure. Do not disable
                // one profile and then let a later prompt cancel the whole quit.
                for model in models() where !model.prepareSessionForClosure() {
                    model.discardUnsavedSessionForClosure()
                }
                return true
            }
        }
    }
}

// MARK: - BrowserPrivateDownloadClose

/// A sheet defers the entire close, including Peek teardown. Its answer applies to one synchronous
/// performClose only, and only to downloads that were running when the sheet opened.
@MainActor final class BrowserPrivateDownloadClose {
    private var asking = false
    private var confirmed = Set<String>()

    func shouldClose(
        downloads: BrowserDownloadsModel,
        isLast: Bool,
        prepare: () -> Bool,
        ask: (@escaping @MainActor (Bool) -> Void) -> Void,
        retry: @escaping @MainActor () -> Void,
    ) -> Bool {
        guard !asking else { return false }
        guard isLast, downloads.hasActiveDownloads else { return prepare() }
        let running = downloads.items.filter { !$0.state.isFinished }
        if running.allSatisfy({ confirmed.contains($0.id) }) {
            guard prepare() else { return false }
            for item in running {
                downloads.cancel(item)
            }
            return true
        }
        asking = true
        let ids = Set(running.map(\.id))
        ask { [weak self] accepted in
            guard let self else { return }
            asking = false
            guard accepted else { return }
            confirmed = ids
            defer { confirmed.removeAll() }
            retry()
        }
        return false
    }
}
