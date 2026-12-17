// BrowserAgentGate.swift

import AppKit

// MARK: - BrowserAgentApproval

/// An agent the person let drive the browser for good.
struct BrowserAgentApproval: Codable, Equatable {
    let key: String
    let title: String
    let appPath: String?
    let date: Date
}

// MARK: - BrowserAgentGate

/// Asks the person the first time a program drives the browser, and remembers the answer: for good by the agent
/// and its app (`BrowserAgentCaller.key`), or for as long as that one process runs. Requests wait for the answer;
/// a second request while the question is up waits for the same one.
@MainActor final class BrowserAgentGate {
    // MARK: Internal

    enum Answer {
        case always
        case once
        case deny
        /// Nobody answered in time: refused for now, asked again next time.
        case unanswered
    }

    /// How long a question stays up before the request is refused, so an agent isn't left waiting.
    static let answerTimeout: TimeInterval = 120

    private static var asking = false

    // MARK: Private

    private let preferences: BrowserUserPreferencesStore
    private let ask: @MainActor (BrowserAgentCaller) async -> Answer
    private var allowedProcesses = Set<pid_t>()
    private var deniedProcesses = Set<pid_t>()
    private var pending = [String: Task<Bool, Never>]()

    init(preferences: BrowserUserPreferencesStore, ask: @escaping @MainActor (BrowserAgentCaller) async -> Answer) {
        self.preferences = preferences
        self.ask = ask
    }

    /// Return and Escape both refuse access. Only an explicit choice can grant it.
    static func approvalAlert(allow: String, once: String? = nil, deny: String) -> BrowserAlert {
        let alert = BrowserAlert(nonactivating: true)
        alert.addButton(withTitle: deny, role: .cancel)
        if let once { alert.addButton(withTitle: once) }
        alert.addButton(withTitle: allow)
        return alert
    }

    static func prompt(_ alert: BrowserAlert, over window: NSWindow?) async -> NSApplication.ModalResponse {
        guard !asking, let window, window.isVisible, !window.isMiniaturized else { return .abort }
        asking = true
        defer { asking = false }
        return await alert.askWithoutFocus(over: window, timeout: answerTimeout)
    }

    static func askWithAlert(_ caller: BrowserAgentCaller, over window: NSWindow?) async -> Answer {
        let alert = approvalAlert(
            allow: BrowserStrings.agentConsentAllow,
            once: BrowserStrings.agentConsentAllowOnce,
            deny: BrowserStrings.agentConsentDeny,
        )
        alert.messageText = BrowserStrings.agentConsentTitle(caller.title)
        alert.informativeText = BrowserStrings.agentConsentDetail
        if let icon = caller.icon {
            alert.icon = icon
        }
        switch await prompt(alert, over: window) {
        case .alertThirdButtonReturn: return .always
        case .alertSecondButtonReturn: return .once
        case .abort: return .unanswered
        default: return .deny
        }
    }

    func cancelPendingApprovals() {
        for question in pending.values {
            question.cancel()
        }
    }

    /// Whether `caller`, running as process `pid`, may drive the browser now.
    func admits(_ caller: BrowserAgentCaller, pid: pid_t) async -> Bool {
        if preferences.agentAutoApprove || allowedProcesses.contains(pid)
            || preferences.agentApprovals.contains(where: { $0.key == caller.key })
        {
            return true
        }
        if deniedProcesses.contains(pid) {
            return false
        }
        let question = pending[caller.key] ?? Task { @MainActor in
            defer { pending[caller.key] = nil }
            return await answer(caller, pid: pid)
        }
        pending[caller.key] = question
        // One prompt can have waiters from different processes of the same app.
        guard await question.value else { return false }
        return allowedProcesses.contains(pid) || preferences.agentApprovals.contains { $0.key == caller.key }
    }

    private func answer(_ caller: BrowserAgentCaller, pid: pid_t) async -> Bool {
        guard !Task.isCancelled else { return false }
        let choice = await ask(caller)
        guard !Task.isCancelled else { return false }
        switch choice {
        case .always:
            preferences.agentApprovals.removeAll { $0.key == caller.key }
            preferences.agentApprovals.append(BrowserAgentApproval(
                key: caller.key,
                title: caller.title,
                appPath: caller.appPath,
                date: Date(),
            ))
            return true
        case .once:
            allowedProcesses.insert(pid)
            return true
        case .deny:
            deniedProcesses.insert(pid)
            return false
        case .unanswered:
            return false
        }
    }
}
