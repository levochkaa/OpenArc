// BrowserAgentService+Changes.swift

import Foundation

// MARK: - Settling and reporting changes

/// An action waits for the page to settle, then answers with what it changed: the controls it added, changed and
/// removed, a new page's controls when it loaded one, and tabs it opened. The agent goes on from that answer
/// instead of taking another snapshot.
extension BrowserAgentService {
    /// How long the page must go without a DOM change or a finished request to count as settled; the longest
    /// wait for that, and the longest while requests the action sent are still out (a long poll never ends).
    static let quietSpanMs: UInt32 = 30
    static let idleSpanMs: UInt32 = 15
    static let localQuietSpanMs: UInt32 = 20
    static let localIdleSpanMs: UInt32 = 10
    static let quietLimit = 1.5
    static let pendingLimit = 5.0
    /// How long a click waits for a disabled control to turn on.
    static let enabledLimit = 1.5

    /// Runs an action, waits for the page to settle and adds `changes` to its result unless `params["changes"]`
    /// is false.
    func reportingChanges(
        _ params: [String: Any],
        fastLocal: Bool = false,
        _ action: @MainActor ([String: Any]) async throws -> [String: Any],
    ) async throws -> [String: Any] {
        let (model, tab) = try await loadedTarget(params)
        guard actingTabs.insert(tab.id).inserted else {
            throw BrowserAgentError("An action is already running on this tab. Wait for its result.")
        }
        // The person sees who is acting in the window, and can stop it there.
        let caller = Self.caller
        if let caller { model.onAgentActivity?(caller) }
        defer { if let caller { model.onAgentActivity?(caller) } }
        let reports = params["changes"] as? Bool ?? true
        let startURL = tab.urlString
        let initialOwner = owner(of: tab.id)
        let tabsBefore = Set(model.tabs.map(\.id))
        let before: String? =
            if reports {
                if let cached = cachedInteractiveOutline[tab.id], cached.url == startURL {
                    cached.outline
                } else {
                    await controls(model, tab)
                }
            } else {
                nil
            }
        // The page is drawn while the agent acts, so its input goes through the engine.
        refreshAgentTabs()
        defer {
            actingTabs.remove(tab.id)
            refreshAgentTabs()
        }
        if !focusEmulatedTabs.contains(tab.id),
           await (try? devTools(model, tab.id, "Emulation.setFocusEmulationEnabled", ["enabled": true])) != nil
        {
            focusEmulatedTabs.insert(tab.id)
        }
        // Watching starts before the action, so the requests it sends count, and so do its dialogs.
        // Ladybird evaluates a single expression. A statement list takes its console fallback after a timeout.
        let watchScript = coreAgentQuietWatchScript(key: quietKey, captureLinks: false)
        let dialogScript = coreAgentDialogShimScript(key: dialogKey)
        _ = try? await run(model, tab.id, script: "(\(watchScript), \(dialogScript), 0)")
        var result: [String: Any]
        do {
            var pinned = params
            pinned["tab"] = tab.id
            try Task.checkCancellation()
            result = try await action(pinned)
        } catch {
            _ = try? await run(model, tab.id, script: coreAgentQuietPollScript(key: quietKey, stop: true))
            if !model.agentOwnedTabIDs.contains(tab.id) { await restorePage(model, tab.id) }
            throw error
        }
        await settle(model, tab.id, from: startURL, fastLocal: fastLocal)
        // The person's own tab gets its dialogs back; an agent's tab keeps answering them. This is the last thing
        // the action asks the page: a print() it held opens the print dialog now, and Chromium's print preview
        // holds the page until it closes, so the controls are read before.
        let agentTab = sessions.values.contains { $0.owned.contains(tab.id) }
        if !agentTab, focusEmulatedTabs.remove(tab.id) != nil {
            _ = try? await devTools(model, tab.id, "Emulation.setFocusEmulationEnabled", ["enabled": false])
        }
        func takeDialogs() async -> [String] {
            guard let dialogs = try? await run(
                model,
                tab.id,
                script: coreAgentDialogTakeScript(key: dialogKey, restore: !agentTab),
            ) as? [[String: Any]], !dialogs.isEmpty,
                  let json = try? JSONSerialization.data(withJSONObject: dialogs)
            else { return [] }
            return [coreAgentDialogReport(dialogsJson: String(decoding: json, as: UTF8.self))]
        }
        guard reports else {
            cachedInteractiveOutline[tab.id] = nil
            _ = await takeDialogs()
            return result
        }
        var report = [String]()
        for opened in model.tabs where !tabsBefore.contains(opened.id) {
            guard owner(of: opened.id) == initialOwner else { continue }
            report.append("opened tab \(opened.id): \(opened.urlString)")
        }
        guard let current = model.tabs.first(where: { $0.id == tab.id }) else {
            report.append("the tab closed")
            result["changes"] = report.joined(separator: "\n")
            return result
        }
        result.merge(pageSummary(model, tab.id)) { _, summary in summary }
        if current.urlString != startURL {
            report.append("url: \(startURL) → \(current.urlString)")
            if let after = await controls(model, current) {
                report.append(after.isEmpty
                    ? "(the page has no controls; `read` prints its text)"
                    : coreAgentBudget(text: after, limit: coreAgentPageChangeBudget()))
            }
        } else if let before, let after = await controls(model, current) {
            report.append(coreAgentChanges(before: before, after: after, limit: coreAgentChangesBudget()))
        }
        await report.insert(contentsOf: takeDialogs(), at: 0)
        result["changes"] = report.joined(separator: "\n")
        return result
    }

    /// The page's `-i` outline, whole.
    private func controls(_ model: BrowserChromeModel, _ tab: BrowserChromeModel.Tab) async -> String? {
        try? await outline(["tab": tab.id, "interactive": true], model, tab).outline
    }

    /// Waits for a navigation the action started, then for the requests it sent to finish and the DOM to stay
    /// unchanged for a brief quiet window: at most `quietLimit`, or `pendingLimit` while requests are out. The wait
    /// is polled from here, as a hidden tab runs the page's own timers late.
    func settle(_ model: BrowserChromeModel, _ tabID: String, from url: String, fastLocal: Bool = false) async {
        let initialSleepMs = fastLocal ? 10 : 15
        let quietMs = fastLocal ? Self.localQuietSpanMs : Self.quietSpanMs
        let idleMs = fastLocal ? Self.localIdleSpanMs : Self.idleSpanMs
        let pollMs = fastLocal ? 10 : 15
        try? await Task.sleep(for: .milliseconds(initialSleepMs))
        let tab = model.tabs.first { $0.id == tabID }
        if tab?.isLoading == true || tab?.urlString != url {
            // A new document has no watcher: its load is the wait.
            await waitForLoad(model, tabID)
            return
        }
        let start = Date()
        let script = coreAgentQuietSettleScript(key: quietKey, quietMs: quietMs, idleMs: idleMs)
        var stopped = false
        while true {
            let elapsed = Date().timeIntervalSince(start)
            guard let state = try? await run(model, tabID, script: script) as? [String: Any],
                  let quiet = state["quiet"] as? Double
            else { return }
            if state["done"] as? Bool == true {
                stopped = true
                break
            }
            let pending = state["pending"] as? Int ?? 0
            let mutated = state["mutated"] as? Int ?? 1
            if pending == 0, quiet >= Double(quietMs) || (mutated == 0 && quiet >= Double(idleMs)) {
                break
            }
            if elapsed >= (pending > 0 ? Self.pendingLimit : Self.quietLimit) { break }
            // A request the action sent may load another page.
            if model.tabs.first(where: { $0.id == tabID })?.urlString != url {
                await waitForLoad(model, tabID)
                return
            }
            try? await Task.sleep(for: .milliseconds(pollMs))
        }
        if !stopped {
            _ = try? await run(model, tabID, script: coreAgentQuietPollScript(key: quietKey, stop: true))
        }
    }

    private var quietKey: String {
        scriptRefsKey + "Quiet"
    }

    var dialogKey: String {
        scriptRefsKey + "Dialogs"
    }

    /// Arms the answer to the page's next `confirm` or `prompt`, which the agent's next action meets.
    func dialog(_ params: [String: Any]) async throws -> [String: Any] {
        let (model, tab) = try await loadedTarget(params)
        let accept = params["accept"] as? Bool ?? false
        _ = try await run(model, tab.id, script: coreAgentDialogShimScript(key: dialogKey))
        let script = coreAgentDialogArmScript(key: dialogKey, accept: accept, text: params["text"] as? String)
        guard try await run(model, tab.id, script: script) as? Bool == true else {
            throw BrowserAgentError("This page can't take an answer for its dialogs.")
        }
        var result = pageSummary(model, tab.id)
        result["armed"] = accept ? "accept" : "dismiss"
        return result
    }

    /// Where a click on `target` lands: its centre, once the element is enabled and nothing covers that point. A
    /// covered element is scrolled to the middle once, as a sticky bar may sit over it, before the click is refused.
    func clickPoint(
        of target: [String: Any],
        _ params: [String: Any],
        _ model: BrowserChromeModel,
        _ tabID: String,
        count: Int,
    ) async throws -> (x: Double, y: Double) {
        var point = try await center(of: target, model, tabID)
        let start = Date()
        var scrolled = false
        while true {
            let check = try await call(
                coreAgentClickCheckFunction(),
                arguments: [point.x, point.y, quietKey, count],
                on: target,
                model,
                tabID,
            ) as? [String: Any]
            if check?["disabled"] as? Bool == true {
                guard Date().timeIntervalSince(start) < Self.enabledLimit else {
                    throw BrowserAgentError("That control is disabled. Fill what the form still needs first.")
                }
                try? await Task.sleep(for: .milliseconds(35))
                continue
            }
            guard let covered = check?["covered"] as? String else { return point }
            guard !scrolled else {
                let name = params["ref"] as? String ?? params["selector"] as? String ?? "That element"
                var buttons = ""
                if let names = check?["buttons"] as? [String], !names.isEmpty,
                   let tab = model.tabs.first(where: { $0.id == tabID }), let text = await controls(model, tab)
                {
                    buttons = coreAgentCoverButtons(outline: text, buttons: names)
                }
                throw BrowserAgentError(
                    "\(name) is covered by \(covered). Close or answer that first (`snapshot -i` lists its "
                        + "controls), or scroll the page." + buttons,
                )
            }
            scrolled = true
            _ = try await call(
                "function() { this.scrollIntoView({block: 'center', inline: 'center', behavior: 'instant'}); }",
                on: target,
                model,
                tabID,
            )
            point = try await center(of: target, model, tabID)
        }
    }

    /// Waits up to `enabledLimit` for a disabled control to turn on, as a form often enables its button a moment
    /// after the last field is filled.
    func waitUntilEnabled(_ target: [String: Any], _ model: BrowserChromeModel, _ tabID: String) async throws {
        let start = Date()
        while true {
            let check = try await call(
                coreAgentClickCheckFunction(),
                arguments: [-1, -1],
                on: target,
                model,
                tabID,
            ) as? [String: Any]
            guard check?["disabled"] as? Bool == true else { return }
            guard Date().timeIntervalSince(start) < Self.enabledLimit else {
                throw BrowserAgentError("That control is disabled. Fill what the form still needs first.")
            }
            try? await Task.sleep(for: .milliseconds(35))
        }
    }

    /// Runs `params["steps"]` (`{method, params, line}`) in order on one connection, stopping at the first that fails
    /// unless `keepGoing`; each answers with its own result or error.
    func batch(_ params: [String: Any]) async throws -> [[String: Any]] {
        guard let steps = params["steps"] as? [[String: Any]], !steps.isEmpty else {
            throw BrowserAgentError("Missing steps.")
        }
        let keepGoing = params["keepGoing"] as? Bool ?? false
        var answers = [[String: Any]]()
        var failed = false
        for step in steps {
            let method = step["method"] as? String ?? ""
            var stepParams = step["params"] as? [String: Any] ?? [:]
            for key in ["profile", "session"] where stepParams[key] == nil {
                stepParams[key] = params[key]
            }
            var answer: [String: Any] = ["method": method, "line": step["line"] as? String ?? method]
            if stepParams["showDiff"] as? Bool == true {
                answer["showDiff"] = true
            }
            if failed {
                answer["skipped"] = true
            } else if method == "batch" {
                answer["error"] = "A batch can't hold another batch."
                failed = !keepGoing
            } else {
                do {
                    answer["result"] = try await handle(method: method, params: stepParams)
                } catch {
                    answer["error"] = (error as? BrowserAgentError)?.message ?? error.localizedDescription
                    failed = !keepGoing
                }
            }
            answers.append(answer)
        }
        return answers
    }
}
