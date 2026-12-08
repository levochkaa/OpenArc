// BrowserChromeModel+Chat.swift

import AppKit
import Combine
import Foundation

// MARK: - BrowserChromeModel + Chat

/// Chats open in tabs at `openarc://chat/<id>`; the window's content view draws the conversation over the tab's
/// empty page. The chats belong to the app, so every profile's windows show the same ones.
extension BrowserChromeModel {
    // MARK: Internal

    /// Incognito and web-app windows have no chats.
    var supportsChats: Bool {
        chatStore != nil && !isIncognito && !isWebApp
    }

    /// The command bar's Ask row goes to a chat once the person signed in to it.
    var canAskChat: Bool {
        supportsChats && chatStore?.isSignedIn == true && canCreateTab
    }

    var selectedChatID: String? {
        chatID(forTabID: selectedTabID)
    }

    func chatID(forTabID tabID: String?) -> String? {
        guard let tabID, let tab = tabs.first(where: { $0.id == tabID }) else { return nil }
        return BrowserChatURL.chatID(fromURLString: tab.urlString)
    }

    /// The title a tab showing a chat takes: its first message, or "New Chat" before one.
    func chatTitle(forURLString urlString: String?) -> String? {
        BrowserChatURL.chatID(fromURLString: urlString).map { chatID in
            chatStore?.chat(id: chatID)?.title ?? BrowserStrings.menuNewChat
        }
    }

    /// A chat nobody wrote in, which closes without a trace.
    func isEmptyChat(urlString: String) -> Bool {
        guard let chatID = BrowserChatURL.chatID(fromURLString: urlString) else { return false }
        return chatStore?.chat(id: chatID) == nil
    }

    /// New Chat: an empty chat in a new tab at the top of Today, or beside the page on screen in a Split View.
    /// With `prompt`, the chat starts with it.
    @discardableResult func createChat(inSplitView: Bool = false, prompt: String? = nil) -> Bool {
        guard supportsChats, canCreateTab, let chatStore else { return false }
        let id = chatStore.create()
        guard showChat(id: id, inSplitView: inSplitView) else { return false }
        if let prompt, !prompt.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            let session = chatStore.session(id: id)
            Task { await session.send(prompt) }
        }
        return true
    }

    /// Selects this window's tab showing the chat, if there is one.
    @discardableResult func selectTab(showingChatID chatID: String) -> Bool {
        let showing = tabs.filter { BrowserChatURL.chatID(fromURLString: $0.urlString) == chatID }
        guard let tab = showing.first(where: { $0.spaceID == selectedSpaceID }) ?? showing.first else { return false }
        selectTab(id: tab.id)
        return true
    }

    /// Deletes a chat and its conversation; every tab showing it closes.
    func deleteChat(id: String) {
        for tab in tabs where BrowserChatURL.chatID(fromURLString: tab.urlString) == id {
            closeTab(id: tab.id, forceClose: true, registersUndo: false)
        }
        chatStore?.delete(id: id)
    }

    /// Puts the keyboard in the selected tab's chat. False when it shows no chat.
    @discardableResult func focusSelectedChat() -> Bool {
        guard let chatID = selectedChatID else { return false }
        return onFocusChat?(chatID) ?? false
    }

    /// Follows the chats' titles into the tabs that show them.
    func observeChats() {
        chatCancellables.removeAll()
        chatStore?.$chats
            .receive(on: RunLoop.main)
            .sink { [weak self] _ in self?.refreshChatTabTitles() }
            .store(in: &chatCancellables)
    }

    // MARK: Private

    private func showChat(id: String, inSplitView: Bool) -> Bool {
        guard let url = URL(string: BrowserChatURL.urlString(forChatID: id)) else { return false }
        if inSplitView, canAddSplitView, openURLInSplitView(url) {
            refreshChatTabTitles()
            return true
        }
        openURLInNewTab(url, atTop: true)
        refreshChatTabTitles()
        return true
    }

    private func refreshChatTabTitles() {
        for tab in tabs {
            guard let title = chatTitle(forURLString: tab.urlString), tab.title != title else { continue }
            applyNoteTitle(title, toTabID: tab.id)
        }
    }
}
