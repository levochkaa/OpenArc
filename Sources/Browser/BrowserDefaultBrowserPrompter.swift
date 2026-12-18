// BrowserDefaultBrowserPrompter.swift

import AppKit
import UserNotifications

// MARK: - BrowserDefaultBrowserPrompter

/// Asks again, at most twice, to be the default browser after the welcome's
/// step was passed over: a day later, to try it for a week; after the week,
/// whether to keep it. The core decides when (`core_default_browser_prompt_check`);
/// this asks at launch, as the app comes forward and hourly, over a browser window.
///
/// The same checks notice another browser taking OpenArc's place as the default
/// (`core_default_browser_hold_check`) and tell the person, who can take it back
/// or decline: a notification with both buttons where macOS shows OpenArc's,
/// else a question over a browser window.
@MainActor final class BrowserDefaultBrowserPrompter {
    // MARK: Private

    /// The app coming forward asks the system about the default no more often.
    private static let holdCheckInterval: TimeInterval = 5 * 60

    private let preferences: BrowserUserPreferencesStore
    private let service: BrowserDefaultBrowserService
    private let window: @MainActor () -> NSWindow?
    private var timer: Timer?
    private var isAsking = false
    private var lastHoldCheck: Date?
    /// The notice could not go out as a notification: it waits for a browser window to ask over.
    private var lostNoticeAwaitsWindow = false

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
        BrowserDefaultBrowserNotice.onAnswer { [weak self] action in
            self?.lostNoticeClicked(action)
        }
        timer?.invalidate()
        timer = Timer.scheduledTimer(withTimeInterval: 60 * 60, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.checkNow() }
        }
        checkNow()
    }

    /// Asks if a question is due, over the frontmost browser window of the app in front.
    func checkNow() {
        checkLostDefault()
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

    /// Tells the person once when another browser took OpenArc's place since the last check.
    private func checkLostDefault() {
        guard BrowserWindowPresentation.mayChangeSystemHandlers() else { return }
        let now = Date()
        if lastHoldCheck.map({ now.timeIntervalSince($0) >= Self.holdCheckInterval }) ?? true {
            lastHoldCheck = now
            let stored = preferences.defaultBrowserHoldState
            let check = coreDefaultBrowserHoldCheck(
                state: stored,
                isDefault: service.isDefaultBrowser,
                enabled: preferences.defaultBrowserPromptsEnabled,
                now: now.timeIntervalSince1970,
            )
            if check.state != stored {
                preferences.defaultBrowserHoldState = check.state
            }
            if check.tell {
                BrowserDefaultBrowserNotice.post(
                    title: BrowserStrings.defaultBrowserLostTitle,
                    body: BrowserStrings.defaultBrowserLostMessage,
                    makeDefault: BrowserStrings.settingsDefaultBrowserAction,
                    decline: BrowserStrings.defaultBrowserLostDecline,
                ) { [weak self] posted in
                    guard let self, !posted else { return }
                    lostNoticeAwaitsWindow = true
                    askToReturnIfWaiting()
                }
            }
        }
        askToReturnIfWaiting()
    }

    /// The notification's click: a button answers; the notice itself brings the app forward, where the question
    /// shows over the window.
    private func lostNoticeClicked(_ action: String) {
        switch action {
        case BrowserDefaultBrowserNotice.makeDefaultAction:
            lostNoticeAnswered(accepted: true)
        case BrowserDefaultBrowserNotice.declineAction:
            lostNoticeAnswered(accepted: false)
        default:
            lostNoticeAwaitsWindow = true
            askToReturnIfWaiting()
        }
    }

    /// The notice as a question, over the frontmost browser window of the app in front.
    private func askToReturnIfWaiting() {
        guard lostNoticeAwaitsWindow, !isAsking, NSApp.isActive, let window = window(), window.isKeyWindow,
              window.isVisible, window.attachedSheet == nil
        else { return }
        lostNoticeAwaitsWindow = false
        // The person may have made OpenArc the default again while the notice waited.
        guard !service.isDefaultBrowser else { return }
        let alert = BrowserAlert()
        alert.alertStyle = .informational
        alert.messageText = BrowserStrings.defaultBrowserLostTitle
        alert.informativeText = BrowserStrings.defaultBrowserLostMessage
        alert.addButton(withTitle: BrowserStrings.settingsDefaultBrowserAction)
        alert.addButton(withTitle: BrowserStrings.defaultBrowserLostDecline, role: .cancel)
        alert.buttons.first?.setAccessibilityIdentifier("browser.default-browser-lost.accept")
        alert.buttons.dropFirst().first?.setAccessibilityIdentifier("browser.default-browser-lost.decline")
        isAsking = true
        alert.beginSheetModal(for: window) { [weak self] response in
            MainActor.assumeIsolated {
                self?.isAsking = false
                self?.lostNoticeAnswered(accepted: response == .alertFirstButtonReturn)
            }
        }
    }

    /// Nothing more is told after an answer, and a yes makes OpenArc the default as Settings does.
    private func lostNoticeAnswered(accepted: Bool) {
        preferences.defaultBrowserHoldState = coreDefaultBrowserHoldAnswered(
            state: preferences.defaultBrowserHoldState,
            now: Date().timeIntervalSince1970,
        )
        if accepted, !service.isDefaultBrowser {
            service.setAsDefaultBrowser()
        }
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
                // The person's own choice: the browser that takes the links next is no news to them.
                preferences.defaultBrowserHoldState = coreDefaultBrowserHoldLeaving(now: Date().timeIntervalSince1970)
                service.setDefaultBrowser(previous)
            }
        case .unchanged:
            break
        }
        preferences.defaultBrowserPromptState = answer.state
    }
}

// MARK: - BrowserDefaultBrowserNotice

/// The notification that another browser is the default now, with a button to
/// make OpenArc the default again and one to decline.
enum BrowserDefaultBrowserNotice {
    // MARK: Internal

    static let category = "browser.default-browser-lost"
    static let makeDefaultAction = "browser.default-browser-lost.make-default"
    static let declineAction = "browser.default-browser-lost.decline"

    // MARK: Private

    @MainActor private static var handler: (@MainActor (String) -> Void)?
    @MainActor private static var unheard: String?

    /// Posts the notice where macOS already lets OpenArc show notifications; `completion` hears whether it went
    /// out. It never asks for that permission: the caller asks over a window instead.
    static func post(
        title: String,
        body: String,
        makeDefault: String,
        decline: String,
        completion: @escaping @MainActor @Sendable (Bool) -> Void,
    ) {
        Task {
            let center = UNUserNotificationCenter.current()
            let status = await center.notificationSettings().authorizationStatus
            guard status == .authorized || status == .provisional else {
                await completion(false)
                return
            }
            center.setNotificationCategories([
                UNNotificationCategory(
                    identifier: category,
                    actions: [
                        UNNotificationAction(identifier: makeDefaultAction, title: makeDefault, options: [.foreground]),
                        UNNotificationAction(identifier: declineAction, title: decline, options: []),
                    ],
                    intentIdentifiers: [],
                    options: [],
                ),
            ])
            let content = UNMutableNotificationContent()
            content.title = title
            content.body = body
            content.categoryIdentifier = category
            do {
                try await center.add(UNNotificationRequest(identifier: category, content: content, trigger: nil))
                await completion(true)
            } catch {
                await completion(false)
            }
        }
    }

    /// Hears the notice's clicks: the pressed button's identifier, or the system's own for the notice itself. A
    /// click that came before anyone listened, as one that launched the app, is handed over now.
    @MainActor static func onAnswer(_ handler: @escaping @MainActor (String) -> Void) {
        self.handler = handler
        if let unheard {
            self.unheard = nil
            handler(unheard)
        }
    }

    /// The notification center's delegate reports a click on the notice.
    @MainActor static func clicked(_ action: String) {
        if let handler {
            handler(action)
        } else {
            unheard = action
        }
    }
}
