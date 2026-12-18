// BrowserStrings+Chat.swift

import Foundation

// MARK: - BrowserStrings + Chat

extension BrowserStrings {
    static var chatFast: String { BrowserAppLanguage.localized(
        "browser.chat.fast",
        comment: "Toggle under the chat's message field: the model's faster tier.",
    ) }
    static var chatFastHelp: String { BrowserAppLanguage.localized(
        "browser.chat.fast_help",
        comment: "Tooltip of the chat's Fast toggle.",
    ) }
    static var chatEffort: String { BrowserAppLanguage.localized(
        "browser.chat.effort",
        comment: "Heading of the menu that sets how hard the model thinks.",
    ) }
    static var chatEffortOff: String { BrowserAppLanguage.localized(
        "browser.chat.effort.off",
        comment: "Reasoning level: none.",
    ) }
    static var chatEffortMinimal: String { BrowserAppLanguage.localized(
        "browser.chat.effort.minimal",
        comment: "Reasoning level.",
    ) }
    static var chatEffortLow: String { BrowserAppLanguage.localized(
        "browser.chat.effort.low",
        comment: "Reasoning level.",
    ) }
    static var chatEffortMedium: String { BrowserAppLanguage.localized(
        "browser.chat.effort.medium",
        comment: "Reasoning level.",
    ) }
    static var chatEffortHigh: String { BrowserAppLanguage.localized(
        "browser.chat.effort.high",
        comment: "Reasoning level.",
    ) }
    static var chatEffortExtraHigh: String { BrowserAppLanguage.localized(
        "browser.chat.effort.xhigh",
        comment: "Reasoning level.",
    ) }
    static var chatEffortMax: String { BrowserAppLanguage.localized(
        "browser.chat.effort.max",
        comment: "Reasoning level: the most.",
    ) }
    static var chatToolHere: String { BrowserAppLanguage.localized(
        "browser.chat.tool.here",
        comment: "Assistant step: took the page the person has open.",
    ) }
    static var chatInstallTitle: String { BrowserAppLanguage.localized(
        "browser.chat.install_title",
        comment: "Title of the chat before its assistant is installed.",
    ) }
    static var chatInstallMessage: String { BrowserAppLanguage.localized(
        "browser.chat.install_message",
        comment: "Explains the chat before its assistant is installed.",
    ) }
    static var chatInstallInstalling: String { BrowserAppLanguage.localized(
        "browser.chat.install_installing",
        comment: "Shown while the downloaded assistant is unpacked.",
    ) }
    static var chatInstallChecksum: String { BrowserAppLanguage.localized(
        "browser.chat.install_checksum",
        comment: "Shown when the assistant's download fails its checksum.",
    ) }
    static var chatInstallUnpackFailed: String { BrowserAppLanguage.localized(
        "browser.chat.install_unpack_failed",
        comment: "Shown when the assistant's archive is broken.",
    ) }
    static var settingsChatAgentNotInstalled: String { BrowserAppLanguage.localized(
        "browser.settings.chat.agent_not_installed",
        comment: "Settings: the chat's assistant is not on this Mac.",
    ) }
    static var settingsChatAgentDetail: String { BrowserAppLanguage.localized(
        "browser.settings.chat.agent_detail",
        comment: "Settings: what the chat's assistant is.",
    ) }
    static var settingsChatAgentRemove: String { BrowserAppLanguage.localized(
        "browser.settings.chat.agent_remove",
        comment: "Settings: button that deletes the chat's assistant from this Mac.",
    ) }
    static func chatInstallButton(_ size: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.chat.install_button",
                comment: "Button that downloads the chat's assistant; the download size follows.",
            ),
            size,
        )
    }

    static func chatInstallDownloading(_ percent: Int) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.chat.install_downloading",
                comment: "Progress of the assistant's download.",
            ),
            percent,
        )
    }

    static func chatInstallDownloadFailed(_ status: Int) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.chat.install_download_failed",
                comment: "Shown when the assistant's download fails; the HTTP status follows.",
            ),
            status,
        )
    }

    static func settingsChatAgentInstalled(_ version: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.settings.chat.agent_installed",
                comment: "Settings: the chat's assistant and its version.",
            ),
            version,
        )
    }

    static var chatDictate: String { BrowserAppLanguage.localized(
        "browser.chat.dictate",
        comment: "Button under the chat's message field that starts dictation.",
    ) }
    static var chatDictationCancel: String { BrowserAppLanguage.localized(
        "browser.chat.dictation_cancel",
        comment: "Button that throws away the dictation being recorded.",
    ) }
    static var chatDictationDone: String { BrowserAppLanguage.localized(
        "browser.chat.dictation_done",
        comment: "Button that ends dictation and puts its text in the message field.",
    ) }
    static var chatDictationTranscribing: String { BrowserAppLanguage.localized(
        "browser.chat.dictation_transcribing",
        comment: "Shown while a dictation turns into text.",
    ) }
    static var chatDictationMissingKey: String { BrowserAppLanguage.localized(
        "browser.chat.dictation_missing_key",
        comment: "Dictation with Whisper has no OpenAI key.",
    ) }
    static var chatDictationMicrophoneDenied: String { BrowserAppLanguage.localized(
        "browser.chat.dictation_microphone_denied",
        comment: "Dictation may not use the microphone.",
    ) }
    static var chatDictationNoInput: String { BrowserAppLanguage.localized(
        "browser.chat.dictation_no_input",
        comment: "Dictation finds no microphone.",
    ) }
    static var chatDictationNothingHeard: String { BrowserAppLanguage.localized(
        "browser.chat.dictation_nothing_heard",
        comment: "Dictation ended without any words.",
    ) }
    static func chatDictationUnsupportedLanguage(_ language: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.chat.dictation_unsupported_language",
                comment: "macOS dictation does not know the language set for it; the argument is its name.",
            ),
            language,
        )
    }

    static func chatDictationServiceFailed(_ status: Int, _ message: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.chat.dictation_service_failed",
                comment: "OpenAI refused a transcription: its HTTP status and its message.",
            ),
            status,
            message,
        )
    }

    static var settingsDictationEngine: String { BrowserAppLanguage.localized(
        "browser.settings.chat.dictation_engine",
        comment: "Settings picker: what turns the chat's dictation into text.",
    ) }
    static var settingsDictationEngineDetail: String { BrowserAppLanguage.localized(
        "browser.settings.chat.dictation_engine_detail",
        comment: "Under the dictation picker in Settings.",
    ) }
    static var settingsDictationSystem: String { BrowserAppLanguage.localized(
        "browser.settings.chat.dictation_system",
        comment: "Dictation choice: macOS's own, on the Mac.",
    ) }
    static var settingsDictationWhisper: String { BrowserAppLanguage.localized(
        "browser.settings.chat.dictation_whisper",
        comment: "Dictation choice: OpenAI's Whisper with the person's API key.",
    ) }
    static var settingsDictationLanguage: String { BrowserAppLanguage.localized(
        "browser.settings.chat.dictation_language",
        comment: "Settings picker: the language dictation listens for.",
    ) }
    static var settingsDictationLanguageAutomatic: String { BrowserAppLanguage.localized(
        "browser.settings.chat.dictation_language_automatic",
        comment: "Dictation language choice: the system's for macOS, any for Whisper.",
    ) }
    static var settingsDictationKey: String { BrowserAppLanguage.localized(
        "browser.settings.chat.dictation_key",
        comment: "Settings field for the OpenAI API key dictation uses.",
    ) }
    static var settingsCreateDictationKey: String { BrowserAppLanguage.localized(
        "browser.settings.chat.create_key", comment: "Link to the OpenAI API keys page",
    ) }
    static var settingsDictationKeyDetail: String { BrowserAppLanguage.localized(
        "browser.settings.chat.dictation_key_detail",
        comment: "Under the OpenAI key field in Settings.",
    ) }

    static var menuToggleChat: String { BrowserAppLanguage.localized(
        "browser.menu.show_chat",
        comment: "Menu and command that shows the window's chat panel.",
    ) }
    static var menuHideChat: String { BrowserAppLanguage.localized(
        "browser.menu.hide_chat",
        comment: "Menu item that hides the window's chat panel.",
    ) }
    static var chatHistory: String { BrowserAppLanguage.localized(
        "browser.chat.history",
        comment: "Button in the chat panel that lists earlier chats.",
    ) }
    static var settingsChatButton: String { BrowserAppLanguage.localized(
        "browser.settings.chat.button",
        comment: "Settings switch that shows a Chat button next to the site controls.",
    ) }
    static var settingsChatButtonDetail: String { BrowserAppLanguage.localized(
        "browser.settings.chat.button_detail",
        comment: "Under the Chat button switch in Settings.",
    ) }
    static var chatHTMLOpenInTab: String { BrowserAppLanguage.localized(
        "browser.chat.html_open_in_tab",
        comment: "Button over a page the assistant showed in the chat: opens it in a tab.",
    ) }
    static var chatHTMLSave: String { BrowserAppLanguage.localized(
        "browser.chat.html_save",
        comment: "Button over a page the assistant showed in the chat: saves it as an HTML file.",
    ) }
    static var chatHTMLUntitled: String { BrowserAppLanguage.localized(
        "browser.chat.html_untitled",
        comment: "Title over a page the assistant showed in the chat without a title of its own.",
    ) }
    static var chatModels: String { BrowserAppLanguage.localized(
        "browser.chat.models",
        comment: "Button in the chat panel that chooses which models the model menu lists.",
    ) }
    static var chatModelsTitle: String { BrowserAppLanguage.localized(
        "browser.chat.models_title",
        comment: "Heading of the list that chooses which models the chat's model menu lists.",
    ) }
    static var chatModelsReset: String { BrowserAppLanguage.localized(
        "browser.chat.models_reset",
        comment: "Button that lists only the default models in the chat's model menu again.",
    ) }
    static var chatModelsEmpty: String { BrowserAppLanguage.localized(
        "browser.chat.models_empty",
        comment: "Shown in place of the model list before the chat's assistant has started.",
    ) }
    static var chatHistoryEmpty: String { BrowserAppLanguage.localized(
        "browser.chat.history_empty",
        comment: "Shown in the chat panel's list before any chat.",
    ) }
    static var chatDelete: String { BrowserAppLanguage.localized(
        "browser.chat.delete",
        comment: "Removes the shown chat and its conversation.",
    ) }
    static var chatClosePanel: String { BrowserAppLanguage.localized(
        "browser.chat.close_panel",
        comment: "Button that hides the chat panel.",
    ) }
    static var menuNewChat: String { BrowserAppLanguage.localized(
        "browser.menu.new_chat",
        comment: "Menu and command that opens a new chat with the browser's assistant.",
    ) }
    static var commandBarAskChat: String { BrowserAppLanguage.localized(
        "browser.command_bar.ask_chat",
        comment: "Command bar row that starts a chat with the typed text.",
    ) }
    static var chatCallerName: String { BrowserAppLanguage.localized(
        "browser.chat.caller",
        comment: "Name of the app's own assistant in the pill shown while it uses the browser.",
    ) }
    static var chatUntitled: String { BrowserAppLanguage.localized(
        "browser.chat.untitled",
        comment: "Title of a chat before its first message.",
    ) }
    static var chatEmpty: String { BrowserAppLanguage.localized(
        "browser.chat.empty",
        comment: "Shown in an empty chat above the message field.",
    ) }
    static var chatPlaceholder: String { BrowserAppLanguage.localized(
        "browser.chat.placeholder",
        comment: "Placeholder of a chat's message field.",
    ) }
    static var chatStarting: String { BrowserAppLanguage.localized(
        "browser.chat.starting",
        comment: "Placeholder of a chat's message field while its assistant starts.",
    ) }
    static var chatSend: String { BrowserAppLanguage.localized(
        "browser.chat.send",
        comment: "Button that sends a chat message.",
    ) }
    static var chatStop: String { BrowserAppLanguage.localized(
        "browser.chat.stop",
        comment: "Button that stops the assistant's answer.",
    ) }
    static var chatStopped: String { BrowserAppLanguage.localized(
        "browser.chat.stopped",
        comment: "Shown in a chat where the person stopped the answer.",
    ) }
    static var chatThinking: String { BrowserAppLanguage.localized(
        "browser.chat.thinking",
        comment: "Shown while the assistant thinks before answering.",
    ) }
    static var chatAllow: String { BrowserAppLanguage.localized(
        "browser.chat.allow",
        comment: "Button that lets the assistant do what it asked.",
    ) }
    static var chatDeny: String { BrowserAppLanguage.localized(
        "browser.chat.deny",
        comment: "Button that refuses what the assistant asked to do.",
    ) }
    static var chatQuestionExpired: String { BrowserAppLanguage.localized(
        "browser.chat.question_expired",
        comment: "Shown on a question the assistant stopped waiting for.",
    ) }
    static var chatAgentStopped: String { BrowserAppLanguage.localized(
        "browser.chat.agent_stopped",
        comment: "Shown when the chat's assistant process ended.",
    ) }
    static var chatAgentFailed: String { BrowserAppLanguage.localized(
        "browser.chat.agent_failed",
        comment: "Shown when the model returned an error without a message.",
    ) }
    static var chatAgentMissing: String { BrowserAppLanguage.localized(
        "browser.chat.agent_missing",
        comment: "Shown when the app bundle lacks the chat's agent.",
    ) }
    static var chatSignInNeeded: String { BrowserAppLanguage.localized(
        "browser.chat.sign_in_needed",
        comment: "Shown when a chat starts without a ChatGPT sign-in.",
    ) }
    static var chatSignInTitle: String { BrowserAppLanguage.localized(
        "browser.chat.sign_in_title",
        comment: "Title of a chat before the person signs in.",
    ) }
    static var chatSignInMessage: String { BrowserAppLanguage.localized(
        "browser.chat.sign_in_message",
        comment: "Explains the chat before the person signs in.",
    ) }
    static var chatSignInButton: String { BrowserAppLanguage.localized(
        "browser.chat.sign_in_button",
        comment: "Button that starts Sign in with ChatGPT.",
    ) }
    static var chatSignInCancel: String { BrowserAppLanguage.localized(
        "browser.chat.sign_in_cancel",
        comment: "Button that cancels a ChatGPT sign-in in progress.",
    ) }
    static var chatSigningIn: String { BrowserAppLanguage.localized(
        "browser.chat.signing_in",
        comment: "Shown while the ChatGPT sign-in page is open.",
    ) }
    static var chatSignInPortInUse: String { BrowserAppLanguage.localized(
        "browser.chat.sign_in_port_in_use",
        comment: "Shown when the sign-in's local port is taken.",
    ) }
    static var chatSignInCallbackPage: String { BrowserAppLanguage.localized(
        "browser.chat.sign_in_callback_page",
        comment: "Page shown in the tab after Sign in with ChatGPT succeeds.",
    ) }
    static var chatToolOpen: String { BrowserAppLanguage.localized(
        "browser.chat.tool.open",
        comment: "Assistant step: opened a page. A page address may follow.",
    ) }
    static var chatToolRead: String { BrowserAppLanguage.localized(
        "browser.chat.tool.read",
        comment: "Assistant step: read a page. A page address may follow.",
    ) }
    static var chatToolReadPage: String { BrowserAppLanguage.localized(
        "browser.chat.tool.read_page",
        comment: "Assistant step: read the page it has open.",
    ) }
    static var chatToolScript: String { BrowserAppLanguage.localized(
        "browser.chat.tool.script",
        comment: "Assistant step: ran a script on a page.",
    ) }
    static var chatToolReadFile: String { BrowserAppLanguage.localized(
        "browser.chat.tool.read_file",
        comment: "Assistant step: read a file. A path may follow.",
    ) }
    static var chatToolSnapshot: String { BrowserAppLanguage.localized(
        "browser.chat.tool.snapshot",
        comment: "Assistant step: listed what a page offers.",
    ) }
    static var chatToolScreenshot: String { BrowserAppLanguage.localized(
        "browser.chat.tool.screenshot",
        comment: "Assistant step: took a screenshot.",
    ) }
    static var chatToolClick: String { BrowserAppLanguage.localized(
        "browser.chat.tool.click",
        comment: "Assistant step: clicked. The target may follow.",
    ) }
    static var chatToolType: String { BrowserAppLanguage.localized(
        "browser.chat.tool.type",
        comment: "Assistant step: typed. The text may follow.",
    ) }
    static var chatToolPress: String { BrowserAppLanguage.localized(
        "browser.chat.tool.press",
        comment: "Assistant step: pressed keys. The keys may follow.",
    ) }
    static var chatToolHistory: String { BrowserAppLanguage.localized(
        "browser.chat.tool.history",
        comment: "Assistant step: searched the browsing history.",
    ) }
    static var chatToolNotes: String { BrowserAppLanguage.localized(
        "browser.chat.tool.notes",
        comment: "Assistant step: read the person's notes.",
    ) }
    static var chatToolTabs: String { BrowserAppLanguage.localized(
        "browser.chat.tool.tabs",
        comment: "Assistant step: listed the open tabs.",
    ) }
    static var chatToolCommand: String { BrowserAppLanguage.localized(
        "browser.chat.tool.command",
        comment: "Assistant step: ran a command. The command follows.",
    ) }
    static var chatToolWrite: String { BrowserAppLanguage.localized(
        "browser.chat.tool.write",
        comment: "Assistant step: wrote a file. The path follows.",
    ) }
    static var chatToolApps: String { BrowserAppLanguage.localized(
        "browser.chat.tool.apps",
        comment: "Assistant step: looked at the apps and windows open on the computer.",
    ) }
    static var chatToolApp: String { BrowserAppLanguage.localized(
        "browser.chat.tool.app",
        comment: "Assistant step: did something in an app on the computer, such as dragging or choosing a menu item.",
    ) }
    static var chatToolAppsReady: String { BrowserAppLanguage.localized(
        "browser.chat.tool.apps_ready",
        comment: "Assistant step: loaded what it needs to see and control the computer's apps.",
    ) }
    static var settingsChatSection: String { BrowserAppLanguage.localized(
        "browser.settings.chat.section",
        comment: "Settings section for the chat with the browser's assistant.",
    ) }
    static var settingsChatSignedOut: String { BrowserAppLanguage.localized(
        "browser.settings.chat.signed_out",
        comment: "Settings: the chat has no ChatGPT sign-in.",
    ) }
    static var settingsChatDetail: String { BrowserAppLanguage.localized(
        "browser.settings.chat.detail",
        comment: "Settings: how the chat is paid for.",
    ) }
    static var settingsChatSignOut: String { BrowserAppLanguage.localized(
        "browser.settings.chat.sign_out",
        comment: "Settings: button that removes the ChatGPT sign-in.",
    ) }
    static var settingsChatShowFiles: String { BrowserAppLanguage.localized(
        "browser.settings.chat.show_files",
        comment: "Settings: button that shows the chat's files folder in Finder.",
    ) }
    static func chatSignInDenied(_ reason: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.chat.sign_in_denied",
                comment: "Shown when the person or OpenAI declined the sign-in. The reason follows.",
            ),
            reason,
        )
    }

    static func settingsChatSignedIn(_ email: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.settings.chat.signed_in",
                comment: "Settings: the ChatGPT account the chat uses.",
            ),
            email,
        )
    }
}
