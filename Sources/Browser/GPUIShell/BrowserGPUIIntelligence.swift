// BrowserGPUIIntelligence.swift

import Foundation

// MARK: - BrowserGPUIIntelligence

/// Apple Intelligence for the GPUI shell. The shell runs in this process
/// (`BrowserGPUIShellMain.mm`) but is built without Swift, so its macOS layer
/// (`Desktop/openarc-native/shim/openarc_native_intelligence_mac.m`) finds
/// this class by its Objective-C name. Every task is the AppKit interface's
/// own prompt and check on the model on this Mac; requests and answers are
/// JSON, and callbacks come on the main thread.
@objc(OpenArcIntelligence) final class BrowserGPUIIntelligence: NSObject {
    /// "available", "notEnabled", "notReady" or "notEligible".
    @objc static func availability() -> String {
        switch BrowserIntelligence.currentAvailability() {
        case .available: "available"
        case .notEnabled: "notEnabled"
        case .notReady: "notReady"
        case .notEligible: "notEligible"
        }
    }

    /// What Settings and the sheets say while the model cannot run, or nil.
    @objc static func unavailableMessage() -> String? {
        BrowserIntelligence.currentAvailability().message
    }

    /// Called on the main thread.
    @MainActor @objc static func openSystemSettings() {
        BrowserIntelligence.openSystemSettings()
    }

    /// A script a task reads the page with: "boostOutline", the page's
    /// outline New Boost from Description writes from.
    @objc static func script(_ name: String) -> String? {
        name == "boostOutline" ? BrowserBoostWriter.pageOutlineScript : nil
    }

    /// Runs `task` on `request`; `completion` gets the answer or why there is
    /// none, once.
    @objc(runTask:request:completion:) static func run(
        _ task: String,
        request: String,
        completion: @escaping @Sendable (String?, String?) -> Void,
    ) {
        Task.detached {
            let result: (String?, String?)
            do {
                result = try await (answer(task: task, request: Data(request.utf8)), nil)
            } catch let error as BrowserGPUIIntelligenceFailure {
                result = (nil, error.message)
            } catch {
                result = (nil, BrowserCommandBarAnswer.message(for: error))
            }
            DispatchQueue.main.async { completion(result.0, result.1) }
        }
    }

    /// Streams the text `task` writes for `request`: `partial` gets all of it
    /// so far, `completion` nil at the end or why it stopped. Cancelling the
    /// returned task stops it, and neither is called after.
    @objc(streamTask:request:partial:completion:) static func stream(
        _ task: String,
        request: String,
        partial: @escaping @Sendable (String) -> Void,
        completion: @escaping @Sendable (String?) -> Void,
    ) -> BrowserGPUIIntelligenceTask {
        let handle = BrowserGPUIIntelligenceTask()
        let data = Data(request.utf8)
        handle.task = Task.detached {
            do {
                let (instructions, prompt, clean) = try streamPrompt(task: task, request: data)
                var last = Date.distantPast
                var text = ""
                for try await written in BrowserIntelligence.stream(instructions: instructions, prompt: prompt) {
                    try Task.checkCancellation()
                    text = clean(written)
                    // As often as the AppKit interface redraws its summary.
                    if Date().timeIntervalSince(last) > 0.25 {
                        last = Date()
                        let shown = text
                        DispatchQueue.main.async { if !handle.isCancelled { partial(shown) } }
                    }
                }
                try Task.checkCancellation()
                let shown = text
                DispatchQueue.main.async {
                    guard !handle.isCancelled else { return }
                    partial(shown)
                    completion(nil)
                }
            } catch is CancellationError {
            } catch {
                let message = (error as? BrowserGPUIIntelligenceFailure)?.message
                    ?? BrowserCommandBarAnswer.message(for: error)
                DispatchQueue.main.async { if !handle.isCancelled { completion(message) } }
            }
        }
        return handle
    }

    // MARK: Private

    private static func answer(task: String, request: Data) async throws -> String {
        let decoder = JSONDecoder()
        switch task {
        case "pageWatchVerdict":
            let input = try decoder.decode(PageWatchVerdictRequest.self, from: request)
            let message = await BrowserPageWatchChecker.verdict(
                condition: input.condition,
                previous: input.previous,
                current: input.current,
            )
            return try encoded(["message": message])
        case "boost":
            let input = try decoder.decode(BoostRequest.self, from: request)
            let boost = try await BrowserBoostWriter.boost(for: input.request, host: input.host, outline: input.outline)
            guard !boost.css.isEmpty || !boost.javaScript.isEmpty else {
                throw BrowserGPUIIntelligenceFailure(message: BrowserStrings.boostDescriptionEmpty)
            }
            return try encoded(["name": boost.name, "css": boost.css, "javaScript": boost.javaScript])
        case "tidyTabs":
            let input = try decoder.decode(TidyTabsRequest.self, from: request)
            let groups = try await BrowserMaxTasks.tidyTabs(input.tabs.map {
                BrowserMaxTasks.TabEntry(title: $0.title, host: $0.host)
            })
            return try encoded(TidyTabsAnswer(groups: groups.map { .init(name: $0.name, tabs: $0.tabs) }))
        case "tidyTitle":
            let input = try decoder.decode(TidyTitleRequest.self, from: request)
            let title = try await BrowserMaxTasks.tidyTitle(title: input.title, url: input.url.flatMap(URL.init))
            return try encoded(["title": title])
        case "tidyDownloadName":
            let input = try decoder.decode(TidyDownloadRequest.self, from: request)
            let name = try await BrowserMaxTasks.tidyDownloadName(
                fileName: input.fileName,
                sourceURL: input.sourceURL.flatMap(URL.init),
                pageTitle: input.pageTitle,
            )
            return try encoded(["name": name])
        case "linkSummary":
            let input = try decoder.decode(LinkSummaryRequest.self, from: request)
            guard let url = URL(string: input.url) else { throw BrowserGPUIIntelligenceFailure(message: nil) }
            let page = BrowserMaxText.pageContent(fromHTML: input.html, baseURL: url)
            let summary = try await BrowserMaxTasks.linkSummary(
                page,
                url: url,
                language: summaryLanguage(input.languageCode),
            )
            return try encoded(LinkSummaryAnswer(title: page.title, headline: summary.headline, points: summary.points))
        case "instantLinks":
            let input = try decoder.decode(InstantLinksRequest.self, from: request)
            let plan = try await BrowserMaxTasks.instantLinksPlan(for: input.query)
            let layout =
                switch plan.layout {
                case .tabs: "tabs"
                case .split: "split"
                case .folder: "folder"
                }
            return try encoded(InstantLinksAnswer(
                searches: plan.searches,
                resultsPerSearch: plan.resultsPerSearch,
                layout: layout,
                folderName: plan.folderName,
            ))
        default:
            throw BrowserGPUIIntelligenceFailure(message: nil)
        }
    }

    /// The instructions, prompt and cleanup of a streamed task.
    private static func streamPrompt(
        task: String,
        request: Data,
    ) throws -> (String, String, @Sendable (String) -> String) {
        let input = try JSONDecoder().decode(PageTextRequest.self, from: request)
        guard !input.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            throw BrowserGPUIIntelligenceFailure(message: BrowserStrings.maxAskOnPageNoText)
        }
        switch task {
        case "summary":
            return (
                BrowserPageSummary.instructions(language: summaryLanguage(input.languageCode)),
                BrowserPageSummary.prompt(title: input.title, text: input.text),
                { BrowserPageSummary.cleaned($0) },
            )
        case "askOnPage":
            return (
                BrowserMaxTasks.askOnPageInstructions,
                BrowserMaxTasks.askOnPagePrompt(question: input.question ?? "", title: input.title, text: input.text),
                { $0 },
            )
        default:
            throw BrowserGPUIIntelligenceFailure(message: nil)
        }
    }

    /// The app's language as a summary's prompt names it, or nil when Apple's model does not write it.
    private static func summaryLanguage(_ code: String?) -> String? {
        guard #available(macOS 26, *), let code else { return nil }
        return BrowserAppLanguage.onDeviceName(code)
    }

    private static func encoded(_ value: some Encodable) throws -> String {
        try String(decoding: JSONEncoder().encode(value), as: UTF8.self)
    }
}

// MARK: - BrowserGPUIIntelligenceTask

/// A streamed answer the shell can stop.
@objc(OpenArcIntelligenceTask) final class BrowserGPUIIntelligenceTask: NSObject, @unchecked Sendable {
    // MARK: Internal

    /// Read and written on the main thread.
    nonisolated(unsafe) var isCancelled = false

    // MARK: Private

    private let lock = NSLock()
    private var stored: Task<Void, Never>?

    var task: Task<Void, Never>? {
        get { lock.withLock { stored } }
        set { lock.withLock { stored = newValue } }
    }

    /// Called on the main thread.
    @objc func cancel() {
        isCancelled = true
        task?.cancel()
    }
}

// MARK: - BrowserGPUIIntelligenceFailure

/// Why a task gave no answer, in the words the AppKit interface uses; nil
/// for a request the shell made wrong.
private struct BrowserGPUIIntelligenceFailure: Error {
    var message: String?
}

// MARK: - PageWatchVerdictRequest

private struct PageWatchVerdictRequest: Decodable {
    var condition: String
    var previous: String
    var current: String
}

// MARK: - BoostRequest

private struct BoostRequest: Decodable {
    var request: String
    var host: String
    var outline: String?
}

// MARK: - TidyTabsRequest

private struct TidyTabsRequest: Decodable {
    struct Tab: Decodable {
        var title: String
        var host: String
    }

    var tabs: [Tab]
}

// MARK: - TidyTabsAnswer

private struct TidyTabsAnswer: Encodable {
    struct Group: Encodable {
        var name: String
        var tabs: [Int]
    }

    var groups: [Group]
}

// MARK: - TidyTitleRequest

private struct TidyTitleRequest: Decodable {
    var title: String
    var url: String?
}

// MARK: - TidyDownloadRequest

private struct TidyDownloadRequest: Decodable {
    var fileName: String
    var sourceURL: String?
    var pageTitle: String?
}

// MARK: - LinkSummaryRequest

private struct LinkSummaryRequest: Decodable {
    var url: String
    var html: String
    var languageCode: String?
}

// MARK: - LinkSummaryAnswer

private struct LinkSummaryAnswer: Encodable {
    var title: String?
    var headline: String
    var points: [String]
}

// MARK: - InstantLinksRequest

private struct InstantLinksRequest: Decodable {
    var query: String
}

// MARK: - InstantLinksAnswer

private struct InstantLinksAnswer: Encodable {
    var searches: [String]
    var resultsPerSearch: Int
    var layout: String
    var folderName: String
}

// MARK: - PageTextRequest

private struct PageTextRequest: Decodable {
    var title: String?
    var text: String
    var question: String?
    var languageCode: String?
}
