// BrowserDefaultBrowserPrompter.swift

import AppKit

// MARK: - BrowserDefaultBrowserPrompter

/// Asks again, at most twice, to be the default browser after the welcome's
/// step was passed over: a day later, to try it for a week; after the week,
/// whether to keep it. The core decides when (`core_default_browser_prompt_check`);
/// this asks at launch, as the app comes forward and hourly, over a browser window.
@MainActor final class BrowserDefaultBrowserPrompter {
    // MARK: Private

    private let preferences: BrowserUserPreferencesStore
    private let service: BrowserDefaultBrowserService
    private let window: @MainActor () -> NSWindow?
    private var timer: Timer?
    private var isAsking = false

    init(
        preferences: BrowserUserPreferencesStore,
        service: BrowserDefaultBrowserService,
        window: @escaping @MainActor () -> NSWindow?,
    ) {
        self.preferences = preferences
        self.service = service
        self.window = window
    }

    // MARK: Internal

    /// The welcome closed: a person who did not make OpenArc the default is asked again later.
    func welcomeFinished() {
        preferences.defaultBrowserPromptState = coreDefaultBrowserPromptAfterWelcome(
            state: preferences.defaultBrowserPromptState,
            isDefault: service.isDefaultBrowser,
            now: Date().timeIntervalSince1970,
        )
    }

    /// Checks now and then every hour.
    func start() {
        timer?.invalidate()
        timer = Timer.scheduledTimer(withTimeInterval: 60 * 60, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.checkNow() }
        }
        checkNow()
    }

    /// Asks if a question is due, over the frontmost browser window of the app in front.
    func checkNow() {
        let now = Date().timeIntervalSince1970
        let state = preferences.defaultBrowserPromptState
        let enabled = preferences.defaultBrowserPromptsEnabled
        guard !isAsking, BrowserWindowPresentation.mayChangeSystemHandlers(),
              coreDefaultBrowserPromptDue(state: state, enabled: enabled, now: now),
              NSApp.isActive, let window = window(), window.isKeyWindow, window.isVisible, window.attachedSheet == nil
        else { return }
        let check = coreDefaultBrowserPromptCheck(
            state: state,
            isDefault: service.isDefaultBrowser,
            enabled: enabled,
            now: now,
        )
        preferences.defaultBrowserPromptState = check.state
        let previous = preferences.defaultBrowserPromptPrevious
        preferences.defaultBrowserPromptPrevious = nil
        guard let ask = check.ask else { return }
        present(ask, previous: previous, in: window)
    }

    private func present(_ ask: CoreDefaultBrowserAsk, previous: String?, in window: NSWindow) {
        let alert = BrowserAlert()
        alert.alertStyle = .informational
        switch ask {
        case .tryForAWeek:
            alert.messageText = BrowserStrings.defaultBrowserTryTitle
            alert.informativeText = BrowserStrings.defaultBrowserTryMessage
            alert.addButton(withTitle: BrowserStrings.defaultBrowserTryAction)
            alert.addButton(withTitle: BrowserStrings.defaultBrowserNotNow, role: .cancel)
        case .keepAsDefault:
            alert.messageText = BrowserStrings.defaultBrowserKeepTitle
            alert.informativeText = BrowserStrings.defaultBrowserKeepMessage
            alert.addButton(withTitle: BrowserStrings.defaultBrowserKeepAction, role: .cancel)
            if previous != nil {
                alert.addButton(withTitle: BrowserStrings.defaultBrowserSwitchBack)
            }
        }
        alert.buttons.first?.setAccessibilityIdentifier("browser.default-browser-prompt.accept")
        alert.buttons.dropFirst().first?.setAccessibilityIdentifier("browser.default-browser-prompt.decline")
        isAsking = true
        alert.beginSheetModal(for: window) { [weak self] response in
            MainActor.assumeIsolated {
                self?.answer(ask, response: response, previous: previous)
            }
        }
    }

    private func answer(_ ask: CoreDefaultBrowserAsk, response: NSApplication.ModalResponse, previous: String?) {
        isAsking = false
        let button: UInt32? =
            switch response {
            case .alertFirstButtonReturn: 0
            case .alertSecondButtonReturn: 1
            default: nil
            }
        let answer = coreDefaultBrowserPromptAnswered(
            ask: ask,
            button: button,
            now: Date().timeIntervalSince1970,
        )
        switch answer.change {
        case .startTrial:
            guard !service.isDefaultBrowser else { return }
            preferences.defaultBrowserPromptPrevious = service.currentDefaultBrowser
            service.setDefaultBrowser(service.bundleIdentifier)
        case .switchBack:
            if let previous, service.isDefaultBrowser {
                service.setDefaultBrowser(previous)
            }
        case .unchanged:
            break
        }
        preferences.defaultBrowserPromptState = answer.state
    }
}
