// BrowserAgentService+Sessions.swift

import Foundation

// MARK: - BrowserAgentSession

/// The tabs of one agent conversation (`session` in a request, from the agent's environment): the ones it opened,
/// which it may close and which close by themselves when it goes quiet, and the one its commands go to.
struct BrowserAgentSession {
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
        if let session = session(params) {
            sessions[session, default: BrowserAgentSession()].lastUsed = now
        }
        for (name, session) in sessions where now.timeIntervalSince(session.lastUsed) > Self.idleTabLifetime {
            for id in session.owned {
                guard let (model, _) = tab(id), model.selectedTabID != id else { continue }
                model.closeTab(id: id)
            }
            sessions[name] = nil
        }
        refreshAgentTabs()
    }

    /// Tells each window which of its pages agents drive: the sessions' own tabs and those an action runs in.
    func refreshAgentTabs() {
        let driven = Set(sessions.values.flatMap(\.owned)).union(actingTabs)
        for model in models() {
            model.setAgentTabs(driven)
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
