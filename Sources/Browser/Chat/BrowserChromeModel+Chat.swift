// BrowserChromeModel+Chat.swift

import AppKit
import Foundation

// MARK: - BrowserChromeModel + Chat

/// The window's chat panel sits on the side across from the sidebar and stays whichever tab is shown, so the
/// assistant can work in the pages while the person watches. The chats belong to the app: every window lists the same
/// ones, and each shows one of them.
extension BrowserChromeModel {
    // MARK: Internal

    /// Incognito and web-app windows have no chat.
    var supportsChats: Bool {
        chatStore != nil && !isIncognito && !isWebApp
    }

    /// The command bar's Ask row goes to the chat once the person signed in to it.
    var canAskChat: Bool {
        supportsChats && chatStore?.isSignedIn == true
    }

    /// The panel's chat's title: its first message, or "New Chat" before one.
    var chatPanelTitle: String {
        chatPanelChatID.flatMap { chatStore?.chat(id: $0)?.title } ?? BrowserStrings.menuNewChat
    }

    /// Preview the same conversation without moving the page or taking keyboard focus.
    func previewChatPanel() {
        guard supportsChats, let chatStore, !isChatPanelPresented else { return }
        if chatPanelChatID == nil { chatPanelChatID = chatStore.create() }
        chatPanelPresentation = .preview
    }

    /// A preview becomes pinned: Show Chat (its button, ⌘B) is what keeps it, a press inside it does not. Only a
    /// pinned panel closes on toggle.
    @discardableResult func toggleChatPanel() -> Bool {
        guard supportsChats else { return false }
        if chatPanelPresentation == .pinned {
            chatPanelPresentation = .hidden
            focusSelectedPage()
            return true
        }
        return showChatPanel(newChat: false)
    }

    /// New Chat and the command bar's Ask row: the panel with a new chat, which starts with `prompt` when given.
    @discardableResult func showChatPanel(startingNewChatWith prompt: String?) -> Bool {
        showChatPanel(newChat: true, prompt: prompt)
    }

    /// Shows the panel and gives its message field the keyboard. A new chat replaces the panel's chat unless nobody
    /// wrote in that one yet.
    @discardableResult func showChatPanel(newChat: Bool, prompt: String? = nil) -> Bool {
        guard supportsChats, let chatStore else { return false }
        dismissCommandBar()
        let isUnwritten = chatPanelChatID.map { chatStore.chat(id: $0) == nil } ?? false
        if chatPanelChatID == nil || newChat && !isUnwritten {
            chatPanelChatID = chatStore.create()
        }
        chatPanelPresentation = .pinned
        if let prompt, !prompt.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty, let id = chatPanelChatID {
            let session = chatStore.session(id: id)
            Task { await session.send(prompt) }
        }
        DispatchQueue.main.async { [weak self] in _ = self?.onFocusChatPanel?() }
        return true
    }

    /// The panel's own New Chat button. A preview stays a preview with the new chat, as the floating sidebar stays
    /// one while its rows are pressed: only Show Chat keeps it beside the page.
    func startNewChatInPanel() {
        guard chatPanelPresentation == .preview, let chatStore else {
            showChatPanel(startingNewChatWith: nil)
            return
        }
        let isUnwritten = chatPanelChatID.map { chatStore.chat(id: $0) == nil } ?? false
        if chatPanelChatID == nil || !isUnwritten {
            chatPanelChatID = chatStore.create()
        }
    }

    /// Shows an earlier chat in the panel, which stays a preview if it is one.
    func showChatInPanel(id: String) {
        guard supportsChats else { return }
        chatPanelChatID = id
        if chatPanelPresentation != .preview {
            chatPanelPresentation = .pinned
        }
    }

    /// Deletes a chat and its conversation; a panel showing it moves to a new chat.
    func deleteChat(id: String) {
        chatStore?.delete(id: id)
        if chatPanelChatID == id {
            chatPanelChatID = chatStore?.create()
        }
    }

    func setChatPanelWidth(_ width: CGFloat) {
        let clamped = min(max(width, Self.minChatPanelWidth), Self.maxChatPanelWidth)
        if chatPanelWidth != clamped {
            chatPanelWidth = clamped
        }
    }
}
