// BrowserAgentService+Sessions.swift

import Foundation

// MARK: - BrowserAgentSession

/// The tabs of one agent conversation (`session` in a request, from the agent's environment): the ones it opened,
/// which it may close and which close by themselves when it goes quiet, and the one its commands go to.
struct BrowserAgentSession {
    var repl: BrowserAgentREPL?
    var owned = [String]()
    var current: String?
    var lastUsed = Date()
}

// MARK: - Sessions

extension BrowserAgentService {
    /// An agent's tabs close after this long without a command from it, unless the person is looking at one.
    static let idleTabLifetime: TimeInterval = 15 * 60

    func session(_ params: [String: Any]) -> String? {
        (params["session"] as? String).flatMap { $0.isEmpty ? nil : $0 }
    }

    /// Notes that `params`' session is active, and closes the tabs of sessions that went quiet.
    func touchSession(_ params: [String: Any]) {
        let now = Date()
        for (name, state) in sessions where now.timeIntervalSince(state.lastUsed) >= Self.idleTabLifetime {
            state.repl?.stop()
            sessions[name] = nil
            for id in state.owned {
                guard let (model, tab) = tab(id) else { continue }
                let visible = model.selectedTabID == id || model.selectedTabID.map {
                    model.splitPaneTabIDs(forTabID: $0).contains(id)
                } == true
                if visible || tab.placement != .temporary {
                    model.setTabMuted(false, id: id)
                    Task { await restorePage(model, id) }
                } else {
                    model.closeTab(id: id)
                }
            }
        }
        if let session = session(params) {
            sessions[session, default: BrowserAgentSession()].lastUsed = now
        }
        if idleCleanup == nil, let oldest = sessions.values.map(\.lastUsed).min() {
            let delay = max(1, Self.idleTabLifetime - now.timeIntervalSince(oldest))
            idleCleanup = Task { [weak self] in
                try? await Task.sleep(for: .seconds(delay))
                self?.idleCleanup = nil
                self?.touchSession([:])
            }
        }
        refreshAgentTabs()
    }

    func owner(of tabID: String) -> String? {
        sessions.first { $0.value.owned.contains(tabID) }?.key
    }

    /// Tells each window which of its pages agents drive: the sessions' own tabs and those an action runs in.
    func refreshAgentTabs() {
        let owned = Set(sessions.values.flatMap(\.owned))
        for model in models() {
            model.onAgentChildTab = { [weak self, weak model] child, opener in
                guard let self, let owner = owner(of: opener)
                else { return }
                sessions[owner]?.owned.append(child)
                model?.setTabMuted(true, id: child)
                refreshAgentTabs()
            }
            model.setAgentTabs(owned.union(actingTabs), owned: owned)
        }
    }

    /// Makes `id` the session's tab; one it `opened` is also its to close.
    func adopt(_ id: String, by session: String, opened: Bool) {
        var state = sessions[session, default: BrowserAgentSession()]
        if opened, !state.owned.contains(id) {
            state.owned.append(id)
        }
        state.current = id
        sessions[session] = state
        refreshAgentTabs()
    }

    /// Forgets a tab the session closed; its latest other tab becomes its current one.
    func release(_ id: String, from session: String) {
        guard var state = sessions[session] else { return }
        state.owned.removeAll { $0 == id }
        if state.current == id {
            state.current = state.owned.last { tab($0) != nil }
        }
        sessions[session] = state
        refreshAgentTabs()
    }

    func use(_ params: [String: Any]) throws -> [String: Any] {
        guard let session = session(params), params["tab"] is String else {
            throw BrowserAgentError("use needs an agent session and a tab id.")
        }
        let (model, tab) = try target(params)
        adopt(tab.id, by: session, opened: false)
        return pageSummary(model, tab.id)
    }

    func handoff(_ params: [String: Any]) async throws -> [String: Any] {
        let (model, tab) = try target(params)
        guard let session = session(params), sessions[session]?.owned.contains(tab.id) == true else {
            throw BrowserAgentError("Only the agent that opened this tab can hand it off.")
        }
        release(tab.id, from: session)
        model.setTabMuted(false, id: tab.id)
        await restorePage(model, tab.id)
        return pageSummary(model, tab.id)
    }

    func restorePage(_ model: BrowserChromeModel, _ id: String) async {
        if focusEmulatedTabs.remove(id) != nil {
            _ = try? await devTools(model, id, "Emulation.setFocusEmulationEnabled", ["enabled": false])
        }
        _ = try? await run(model, id, script: coreAgentDialogTakeScript(key: dialogKey, restore: true))
    }

    /// Takes the page the person is looking at as the session's tab, and answers with what can be acted on there.
    func here(_ params: [String: Any]) async throws -> [String: Any] {
        let model = try window(params)
        guard let tab = model.currentTab else { throw BrowserAgentError("The person has no tab open.") }
        if let session = session(params) {
            adopt(tab.id, by: session, opened: false)
        }
        return try await snapshot(["tab": tab.id, "interactive": true])
    }
}
