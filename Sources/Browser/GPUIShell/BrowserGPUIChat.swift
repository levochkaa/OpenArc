// BrowserGPUIChat.swift

import AppKit
import Combine
import Foundation

// MARK: - BrowserGPUIChat

/// Chat for the GPUI shell (docs/chat.md). The shell runs in this process
/// (`BrowserGPUIShellMain.mm`) but is built without Swift, so its macOS layer
/// (`Desktop/openarc-native/shim/openarc_native_chat_mac.m`) finds this class
/// by its Objective-C name. The chats, the agent, its sign-in and the panel are
/// the AppKit interface's own: one `BrowserChatStore` for the app, and a
/// `BrowserChatPanelView` for each window, which the shell places beside its
/// page. The shell serves the chat's browser socket and opens its pages.
@MainActor @objc(OpenArcChat) final class BrowserGPUIChat: NSObject {
    private static var startSocket: (() -> String?)?
    private static var openPage: ((String) -> UInt64)?
    private static var closePage: ((UInt64) -> Void)?
    private static var changed: (() -> Void)?
    private static var observation: AnyCancellable?
    private static let preferences = BrowserUserPreferencesStore()
    private static let shortcuts = BrowserShortcutStore()

    /// The app's chats, made on first use, as the AppKit interface's `chatStore`.
    private static let store: BrowserChatStore = {
        let store = BrowserChatStore()
        store.startAgentSocket = { startSocket?() }
        // Once the person is back from the sign-in page, its tab closes and the tab shown before shows again.
        store.openPage = { url in
            guard let token = openPage?(url.absoluteString) else { return nil }
            return { closePage?(token) }
        }
        store.dictationConfiguration = {
            BrowserDictationConfiguration(
                engine: preferences.dictationEngine,
                language: preferences.dictationLanguage,
                openAIKey: BrowserDictationKey.read(),
            )
        }
        observation = Publishers.Merge(store.objectWillChange, store.installer.objectWillChange)
            .receive(on: DispatchQueue.main)
            .sink { _ in MainActor.assumeIsolated { changed?() } }
        return store
    }()

    @objc static var isSignedIn: Bool {
        store.isSignedIn
    }

    /// Settings › Chat's account row, as the AppKit pane words it: its title, then each button as its
    /// title and what it does ("showFiles", "signOut", "cancelSignIn", "signIn"), one a line.
    @objc static var accountRow: [String] {
        switch store.account {
        case .signedIn(let email):
            [
                email.map(BrowserStrings.settingsChatSignedIn) ?? BrowserStrings.settingsChatSignedIn("ChatGPT"),
                BrowserStrings.settingsChatShowFiles, "showFiles",
                BrowserStrings.settingsChatSignOut, "signOut",
            ]
        case .signingIn: [BrowserStrings.chatSigningIn, BrowserStrings.chatSignInCancel, "cancelSignIn"]
        case .signedOut: [BrowserStrings.settingsChatSignedOut, BrowserStrings.chatSignInButton, "signIn"]
        }
    }

    /// The agent's row: its title, then its button's title and action ("removeAgent", "cancelInstall",
    /// "installAgent"), none while it installs.
    @objc static var agentRow: [String] {
        let installer = store.installer
        switch installer.state {
        case .installed:
            return [
                BrowserStrings.settingsChatAgentInstalled(installer.release.version),
                BrowserStrings.settingsChatAgentRemove, "removeAgent",
            ]
        case .downloading(let fraction):
            return [
                BrowserStrings.chatInstallDownloading(Int((fraction * 100).rounded())),
                BrowserStrings.chatSignInCancel, "cancelInstall",
            ]
        case .installing:
            return [BrowserStrings.chatInstallInstalling]
        case .failed, .notInstalled:
            let title =
                if case .failed(let reason) = installer.state {
                    reason
                } else {
                    BrowserStrings.settingsChatAgentNotInstalled
                }
            let size = ByteCountFormatter.string(fromByteCount: installer.release.size, countStyle: .file)
            return [title, BrowserStrings.chatInstallButton(size), "installAgent"]
        }
    }

    /// The rows' details.
    @objc static var agentDetail: String { BrowserStrings.settingsChatAgentDetail }
    @objc static var accountDetail: String { BrowserStrings.settingsChatDetail }

    /// Dictation Language's choices, as Settings lists them: Automatic, then the languages the person reads and the one
    /// chosen before, each as its identifier and its title, one after the other.
    @objc static var dictationLanguages: [String] {
        var identifiers = [""]
        for identifier in Locale.preferredLanguages + [preferences.dictationLanguage] where !identifier.isEmpty {
            if !identifiers.contains(identifier) {
                identifiers.append(identifier)
            }
        }
        return identifiers.flatMap { identifier in
            [
                identifier,
                identifier.isEmpty
                    ? BrowserStrings.settingsDictationLanguageAutomatic
                    : Locale.current.localizedString(forIdentifier: identifier)?.capitalized ?? identifier,
            ]
        }
    }

    /// The OpenAI key Whisper transcribes with, in the login keychain (this copy's own).
    @objc static var dictationKey: String {
        get { BrowserDictationKey.read() ?? "" }
        set { BrowserDictationKey.write(newValue) }
    }

    /// The shell's side: `startSocket` opens the chats' browser socket and answers its path, `openPage` opens the
    /// sign-in page in a tab of the front window and answers a token `closePage` closes it by, and `changed` hears
    /// of the chats, the account and the agent's installation changing.
    @objc(configureWithStartSocket:openPage:closePage:changed:) static func configure(
        startSocket: @escaping () -> String?,
        openPage: @escaping (String) -> UInt64,
        closePage: @escaping (UInt64) -> Void,
        changed: @escaping () -> Void,
    ) {
        self.startSocket = startSocket
        self.openPage = openPage
        self.closePage = closePage
        self.changed = changed
        _ = store
    }

    /// A new panel; `event` gets "close", "new", "select" or "delete" with a chat, or "link" with an address.
    @objc(makePanelWithEvent:) static func makePanel(event: @escaping (String, String) -> Void) -> NSView {
        let panel = BrowserChatPanelView(store: store)
        panel.onToggle = { event("close", "") }
        panel.onNewChat = { event("new", "") }
        panel.onSelectChat = { event("select", $0) }
        panel.onDeleteChat = { event("delete", $0) }
        panel.onOpenLink = { event("link", $0.absoluteString) }
        panel.setShortcuts(newChat: shortcuts.shortcut(for: .newChat), hide: shortcuts.shortcut(for: .toggleChat))
        return panel
    }

    /// Shows `chatID` in the panel under its title.
    @objc(showChat:inPanel:) static func show(chatID: String, panel: NSView) {
        (panel as? BrowserChatPanelView)?.show(
            chatID: chatID,
            title: store.chat(id: chatID)?.title
                ?? BrowserStrings.menuNewChat,
        )
    }

    @objc(setPanel:theme:blurred:floating:backdrop:verticalPadding:) static func setPanel(
        _ panel: NSView, theme: String, blurred: Bool, floating: Bool, backdrop: NSRect, verticalPadding: CGFloat,
    ) {
        guard let panel = panel as? BrowserChatPanelView else { return }
        panel.verticalPadding = verticalPadding
        panel.setChrome(
            theme: BrowserSpaceTheme(stored: theme),
            mode: blurred ? .blurred : .black,
            floating: floating,
            windowBackdrop: floating ? nil : backdrop,
        )
    }

    /// Gives the panel's message field the keyboard.
    @objc(focusPanel:) static func focus(panel: NSView) -> Bool {
        (panel as? BrowserChatPanelView)?.focus() ?? false
    }

    /// A new chat's ID; it is listed once the person writes in it.
    @objc static func newChat() -> String {
        store.create()
    }

    /// Whether the chat has a message yet.
    @objc(isWritten:) static func isWritten(chatID: String) -> Bool {
        store.chat(id: chatID) != nil
    }

    @objc(sendPrompt:toChat:) static func send(prompt: String, chatID: String) {
        let session = store.session(id: chatID)
        Task { await session.send(prompt) }
    }

    @objc(deleteChat:) static func delete(chatID: String) {
        store.delete(id: chatID)
    }

    @objc static func signIn() { store.signIn() }
    @objc static func cancelSignIn() { store.cancelSignIn() }
    @objc static func signOut() { store.signOut() }
    @objc static func installAgent() { store.installer.install() }
    @objc static func cancelInstall() { store.installer.cancel() }

    @objc static func removeAgent() {
        store.shutDownAgents()
        store.installer.remove()
    }

    @objc static func showFiles() {
        store.files.makeDirectories()
        NSWorkspace.shared.activateFileViewerSelecting([store.files.workDirectory])
    }
}
