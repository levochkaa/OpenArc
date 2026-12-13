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

    // MARK: Private

    private let preferences: BrowserUserPreferencesStore
    private let ask: @MainActor (BrowserAgentCaller) -> Answer
    private var allowedProcesses = Set<pid_t>()
    private var deniedProcesses = Set<pid_t>()
    private var pending = [String: Task<Bool, Never>]()

    init(preferences: BrowserUserPreferencesStore, ask: @escaping @MainActor (BrowserAgentCaller) -> Answer) {
        self.preferences = preferences
        self.ask = ask
    }

    /// Return and Escape both refuse access. Only an explicit choice can grant it.
    static func approvalAlert(allow: String, once: String? = nil, deny: String) -> BrowserAlert {
        let alert = BrowserAlert()
        alert.addButton(withTitle: deny, role: .cancel)
        if let once { alert.addButton(withTitle: once) }
        alert.addButton(withTitle: allow)
        return alert
    }

    /// The question as an alert in front of every app, since the person is usually in their terminal or editor.
    static func askWithAlert(_ caller: BrowserAgentCaller) -> Answer {
        // A copy an automated check runs stays behind the person's apps.
        if BrowserWindowPresentation.current.activatesApplication {
            NSApp.activate(ignoringOtherApps: true)
        }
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
        let timeout = Timer(timeInterval: answerTimeout, repeats: false) { _ in
            MainActor.assumeIsolated { NSApp.abortModal() }
        }
        RunLoop.main.add(timeout, forMode: .modalPanel)
        defer { timeout.invalidate() }
        switch alert.runModal() {
        case .alertThirdButtonReturn: return .always
        case .alertSecondButtonReturn: return .once
        case .abort: return .unanswered
        default: return .deny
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
            return answer(caller, pid: pid)
        }
        pending[caller.key] = question
        return await question.value
    }

    private func answer(_ caller: BrowserAgentCaller, pid: pid_t) -> Bool {
        switch ask(caller) {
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
