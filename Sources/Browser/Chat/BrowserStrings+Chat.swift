// BrowserStrings+Chat.swift

import Foundation

// MARK: - BrowserStrings + Chat

extension BrowserStrings {
    static let chatFast = NSLocalizedString(
        "browser.chat.fast",
        comment: "Toggle under the chat's message field: the model's faster tier.",
    )
    static let chatFastHelp = NSLocalizedString(
        "browser.chat.fast_help",
        comment: "Tooltip of the chat's Fast toggle.",
    )
    static let chatEffort = NSLocalizedString(
        "browser.chat.effort",
        comment: "Heading of the menu that sets how hard the model thinks.",
    )
    static let chatEffortOff = NSLocalizedString(
        "browser.chat.effort.off",
        comment: "Reasoning level: none.",
    )
    static let chatEffortMinimal = NSLocalizedString(
        "browser.chat.effort.minimal",
        comment: "Reasoning level.",
    )
    static let chatEffortLow = NSLocalizedString(
        "browser.chat.effort.low",
        comment: "Reasoning level.",
    )
    static let chatEffortMedium = NSLocalizedString(
        "browser.chat.effort.medium",
        comment: "Reasoning level.",
    )
    static let chatEffortHigh = NSLocalizedString(
        "browser.chat.effort.high",
        comment: "Reasoning level.",
    )
    static let chatEffortExtraHigh = NSLocalizedString(
        "browser.chat.effort.xhigh",
        comment: "Reasoning level.",
    )
    static let chatEffortMax = NSLocalizedString(
        "browser.chat.effort.max",
        comment: "Reasoning level: the most.",
    )
    static let chatToolHere = NSLocalizedString(
        "browser.chat.tool.here",
        comment: "Assistant step: took the page the person has open.",
    )
    static let chatInstallTitle = NSLocalizedString(
        "browser.chat.install_title",
        comment: "Title of the chat before its assistant is installed.",
    )
    static let chatInstallMessage = NSLocalizedString(
        "browser.chat.install_message",
        comment: "Explains the chat before its assistant is installed.",
    )
    static let chatInstallInstalling = NSLocalizedString(
        "browser.chat.install_installing",
        comment: "Shown while the downloaded assistant is unpacked.",
    )
    static let chatInstallChecksum = NSLocalizedString(
        "browser.chat.install_checksum",
        comment: "Shown when the assistant's download fails its checksum.",
    )
    static let chatInstallUnpackFailed = NSLocalizedString(
        "browser.chat.install_unpack_failed",
        comment: "Shown when the assistant's archive is broken.",
    )
    static let settingsChatAgentNotInstalled = NSLocalizedString(
        "browser.settings.chat.agent_not_installed",
        comment: "Settings: the chat's assistant is not on this Mac.",
    )
    static let settingsChatAgentDetail = NSLocalizedString(
        "browser.settings.chat.agent_detail",
        comment: "Settings: what the chat's assistant is.",
    )
    static let settingsChatAgentRemove = NSLocalizedString(
        "browser.settings.chat.agent_remove",
        comment: "Settings: button that deletes the chat's assistant from this Mac.",
    )
    static func chatInstallButton(_ size: String) -> String {
        String(
            format: NSLocalizedString(
                "browser.chat.install_button",
                comment: "Button that downloads the chat's assistant; the download size follows.",
            ),
            size,
        )
    }

    static func chatInstallDownloading(_ percent: Int) -> String {
        String(
            format: NSLocalizedString(
                "browser.chat.install_downloading",
                comment: "Progress of the assistant's download.",
            ),
            percent,
        )
    }

    static func chatInstallDownloadFailed(_ status: Int) -> String {
        String(
            format: NSLocalizedString(
                "browser.chat.install_download_failed",
                comment: "Shown when the assistant's download fails; the HTTP status follows.",
            ),
            status,
        )
    }

    static func settingsChatAgentInstalled(_ version: String) -> String {
        String(
            format: NSLocalizedString(
                "browser.settings.chat.agent_installed",
                comment: "Settings: the chat's assistant and its version.",
            ),
            version,
        )
    }

    static let chatDictate = NSLocalizedString(
        "browser.chat.dictate",
        comment: "Button under the chat's message field that starts dictation.",
    )
    static let chatDictationCancel = NSLocalizedString(
        "browser.chat.dictation_cancel",
        comment: "Button that throws away the dictation being recorded.",
    )
    static let chatDictationDone = NSLocalizedString(
        "browser.chat.dictation_done",
        comment: "Button that ends dictation and puts its text in the message field.",
    )
    static let chatDictationTranscribing = NSLocalizedString(
        "browser.chat.dictation_transcribing",
        comment: "Shown while a dictation turns into text.",
    )
    static let chatDictationMissingKey = NSLocalizedString(
        "browser.chat.dictation_missing_key",
        comment: "Dictation with Whisper has no OpenAI key.",
    )
    static let chatDictationMicrophoneDenied = NSLocalizedString(
        "browser.chat.dictation_microphone_denied",
        comment: "Dictation may not use the microphone.",
    )
    static let chatDictationNoInput = NSLocalizedString(
        "browser.chat.dictation_no_input",
        comment: "Dictation finds no microphone.",
    )
    static let chatDictationNothingHeard = NSLocalizedString(
        "browser.chat.dictation_nothing_heard",
        comment: "Dictation ended without any words.",
    )
    static func chatDictationUnsupportedLanguage(_ language: String) -> String {
        String(
            format: NSLocalizedString(
                "browser.chat.dictation_unsupported_language",
                comment: "macOS dictation does not know the language set for it; the argument is its name.",
            ),
            language,
        )
    }

    static func chatDictationServiceFailed(_ status: Int, _ message: String) -> String {
        String(
            format: NSLocalizedString(
                "browser.chat.dictation_service_failed",
                comment: "OpenAI refused a transcription: its HTTP status and its message.",
            ),
            status,
            message,
        )
    }

    static let settingsDictationEngine = NSLocalizedString(
        "browser.settings.chat.dictation_engine",
        comment: "Settings picker: what turns the chat's dictation into text.",
    )
    static let settingsDictationEngineDetail = NSLocalizedString(
        "browser.settings.chat.dictation_engine_detail",
        comment: "Under the dictation picker in Settings.",
    )
    static let settingsDictationSystem = NSLocalizedString(
        "browser.settings.chat.dictation_system",
        comment: "Dictation choice: macOS's own, on the Mac.",
    )
    static let settingsDictationWhisper = NSLocalizedString(
        "browser.settings.chat.dictation_whisper",
        comment: "Dictation choice: OpenAI's Whisper with the person's API key.",
    )
    static let settingsDictationLanguage = NSLocalizedString(
        "browser.settings.chat.dictation_language",
        comment: "Settings picker: the language dictation listens for.",
    )
    static let settingsDictationLanguageAutomatic = NSLocalizedString(
        "browser.settings.chat.dictation_language_automatic",
        comment: "Dictation language choice: the system's for macOS, any for Whisper.",
    )
    static let settingsDictationKey = NSLocalizedString(
        "browser.settings.chat.dictation_key",
        comment: "Settings field for the OpenAI API key dictation uses.",
    )
    static let settingsDictationKeyDetail = NSLocalizedString(
        "browser.settings.chat.dictation_key_detail",
        comment: "Under the OpenAI key field in Settings.",
    )

    static let menuToggleChat = NSLocalizedString(
        "browser.menu.show_chat",
        comment: "Menu and command that shows the window's chat panel.",
    )
    static let menuHideChat = NSLocalizedString(
        "browser.menu.hide_chat",
        comment: "Menu item that hides the window's chat panel.",
    )
    static let chatHistory = NSLocalizedString(
        "browser.chat.history",
        comment: "Button in the chat panel that lists earlier chats.",
    )
    static let settingsChatButton = NSLocalizedString(
        "browser.settings.chat.button",
        comment: "Settings switch that shows a Chat button next to the site controls.",
    )
    static let settingsChatButtonDetail = NSLocalizedString(
        "browser.settings.chat.button_detail",
        comment: "Under the Chat button switch in Settings.",
    )
    static let chatHTMLOpenInTab = NSLocalizedString(
        "browser.chat.html_open_in_tab",
        comment: "Button over a page the assistant showed in the chat: opens it in a tab.",
    )
    static let chatHTMLSave = NSLocalizedString(
        "browser.chat.html_save",
        comment: "Button over a page the assistant showed in the chat: saves it as an HTML file.",
    )
    static let chatHTMLUntitled = NSLocalizedString(
        "browser.chat.html_untitled",
        comment: "Title over a page the assistant showed in the chat without a title of its own.",
    )
    static let chatModels = NSLocalizedString(
        "browser.chat.models",
        comment: "Button in the chat panel that chooses which models the model menu lists.",
    )
    static let chatModelsTitle = NSLocalizedString(
        "browser.chat.models_title",
        comment: "Heading of the list that chooses which models the chat's model menu lists.",
    )
    static let chatModelsReset = NSLocalizedString(
        "browser.chat.models_reset",
        comment: "Button that lists only the default models in the chat's model menu again.",
    )
    static let chatModelsEmpty = NSLocalizedString(
        "browser.chat.models_empty",
        comment: "Shown in place of the model list before the chat's assistant has started.",
    )
    static let chatHistoryEmpty = NSLocalizedString(
        "browser.chat.history_empty",
        comment: "Shown in the chat panel's list before any chat.",
    )
    static let chatDelete = NSLocalizedString(
        "browser.chat.delete",
        comment: "Removes the shown chat and its conversation.",
    )
    static let chatClosePanel = NSLocalizedString(
        "browser.chat.close_panel",
        comment: "Button that hides the chat panel.",
    )
    static let menuNewChat = NSLocalizedString(
        "browser.menu.new_chat",
        comment: "Menu and command that opens a new chat with the browser's assistant.",
    )
    static let commandBarAskChat = NSLocalizedString(
        "browser.command_bar.ask_chat",
        comment: "Command bar row that starts a chat with the typed text.",
    )
    static let chatCallerName = NSLocalizedString(
        "browser.chat.caller",
        comment: "Name of the app's own assistant in the pill shown while it uses the browser.",
    )
    static let chatUntitled = NSLocalizedString(
        "browser.chat.untitled",
        comment: "Title of a chat before its first message.",
    )
    static let chatEmpty = NSLocalizedString(
        "browser.chat.empty",
        comment: "Shown in an empty chat above the message field.",
    )
    static let chatPlaceholder = NSLocalizedString(
        "browser.chat.placeholder",
        comment: "Placeholder of a chat's message field.",
    )
    static let chatStarting = NSLocalizedString(
        "browser.chat.starting",
        comment: "Placeholder of a chat's message field while its assistant starts.",
    )
    static let chatSend = NSLocalizedString(
        "browser.chat.send",
        comment: "Button that sends a chat message.",
    )
    static let chatStop = NSLocalizedString(
        "browser.chat.stop",
        comment: "Button that stops the assistant's answer.",
    )
    static let chatStopped = NSLocalizedString(
        "browser.chat.stopped",
        comment: "Shown in a chat where the person stopped the answer.",
    )
    static let chatThinking = NSLocalizedString(
        "browser.chat.thinking",
        comment: "Shown while the assistant thinks before answering.",
    )
    static let chatAllow = NSLocalizedString(
        "browser.chat.allow",
        comment: "Button that lets the assistant do what it asked.",
    )
    static let chatDeny = NSLocalizedString(
        "browser.chat.deny",
        comment: "Button that refuses what the assistant asked to do.",
    )
    static let chatQuestionExpired = NSLocalizedString(
        "browser.chat.question_expired",
        comment: "Shown on a question the assistant stopped waiting for.",
    )
    static let chatAgentStopped = NSLocalizedString(
        "browser.chat.agent_stopped",
        comment: "Shown when the chat's assistant process ended.",
    )
    static let chatAgentFailed = NSLocalizedString(
        "browser.chat.agent_failed",
        comment: "Shown when the model returned an error without a message.",
    )
    static let chatAgentMissing = NSLocalizedString(
        "browser.chat.agent_missing",
        comment: "Shown when the app bundle lacks the chat's agent.",
    )
    static let chatSignInNeeded = NSLocalizedString(
        "browser.chat.sign_in_needed",
        comment: "Shown when a chat starts without a ChatGPT sign-in.",
    )
    static let chatSignInTitle = NSLocalizedString(
        "browser.chat.sign_in_title",
        comment: "Title of a chat before the person signs in.",
    )
    static let chatSignInMessage = NSLocalizedString(
        "browser.chat.sign_in_message",
        comment: "Explains the chat before the person signs in.",
    )
    static let chatSignInButton = NSLocalizedString(
        "browser.chat.sign_in_button",
        comment: "Button that starts Sign in with ChatGPT.",
    )
    static let chatSignInCancel = NSLocalizedString(
        "browser.chat.sign_in_cancel",
        comment: "Button that cancels a ChatGPT sign-in in progress.",
    )
    static let chatSigningIn = NSLocalizedString(
        "browser.chat.signing_in",
        comment: "Shown while the ChatGPT sign-in page is open.",
    )
    static let chatSignInPortInUse = NSLocalizedString(
        "browser.chat.sign_in_port_in_use",
        comment: "Shown when the sign-in's local port is taken.",
    )
    static let chatSignInCallbackPage = NSLocalizedString(
        "browser.chat.sign_in_callback_page",
        comment: "Page shown in the tab after Sign in with ChatGPT succeeds.",
    )
    static let chatToolOpen = NSLocalizedString(
        "browser.chat.tool.open",
        comment: "Assistant step: opened a page. A page address may follow.",
    )
    static let chatToolRead = NSLocalizedString(
        "browser.chat.tool.read",
        comment: "Assistant step: read a page. A page address may follow.",
    )
    static let chatToolReadPage = NSLocalizedString(
        "browser.chat.tool.read_page",
        comment: "Assistant step: read the page it has open.",
    )
    static let chatToolScript = NSLocalizedString(
        "browser.chat.tool.script",
        comment: "Assistant step: ran a script on a page.",
    )
    static let chatToolReadFile = NSLocalizedString(
        "browser.chat.tool.read_file",
        comment: "Assistant step: read a file. A path may follow.",
    )
    static let chatToolSnapshot = NSLocalizedString(
        "browser.chat.tool.snapshot",
        comment: "Assistant step: listed what a page offers.",
    )
    static let chatToolScreenshot = NSLocalizedString(
        "browser.chat.tool.screenshot",
        comment: "Assistant step: took a screenshot.",
    )
    static let chatToolClick = NSLocalizedString(
        "browser.chat.tool.click",
        comment: "Assistant step: clicked. The target may follow.",
    )
    static let chatToolType = NSLocalizedString(
        "browser.chat.tool.type",
        comment: "Assistant step: typed. The text may follow.",
    )
    static let chatToolPress = NSLocalizedString(
        "browser.chat.tool.press",
        comment: "Assistant step: pressed keys. The keys may follow.",
    )
    static let chatToolHistory = NSLocalizedString(
        "browser.chat.tool.history",
        comment: "Assistant step: searched the browsing history.",
    )
    static let chatToolNotes = NSLocalizedString(
        "browser.chat.tool.notes",
        comment: "Assistant step: read the person's notes.",
    )
    static let chatToolTabs = NSLocalizedString(
        "browser.chat.tool.tabs",
        comment: "Assistant step: listed the open tabs.",
    )
    static let chatToolCommand = NSLocalizedString(
        "browser.chat.tool.command",
        comment: "Assistant step: ran a command. The command follows.",
    )
    static let chatToolWrite = NSLocalizedString(
        "browser.chat.tool.write",
        comment: "Assistant step: wrote a file. The path follows.",
    )
    static let settingsChatSection = NSLocalizedString(
        "browser.settings.chat.section",
        comment: "Settings section for the chat with the browser's assistant.",
    )
    static let settingsChatSignedOut = NSLocalizedString(
        "browser.settings.chat.signed_out",
        comment: "Settings: the chat has no ChatGPT sign-in.",
    )
    static let settingsChatDetail = NSLocalizedString(
        "browser.settings.chat.detail",
        comment: "Settings: how the chat is paid for.",
    )
    static let settingsChatSignOut = NSLocalizedString(
        "browser.settings.chat.sign_out",
        comment: "Settings: button that removes the ChatGPT sign-in.",
    )
    static let settingsChatShowFiles = NSLocalizedString(
        "browser.settings.chat.show_files",
        comment: "Settings: button that shows the chat's files folder in Finder.",
    )
    static func chatSignInDenied(_ reason: String) -> String {
        String(
            format: NSLocalizedString(
                "browser.chat.sign_in_denied",
                comment: "Shown when the person or OpenAI declined the sign-in. The reason follows.",
            ),
            reason,
        )
    }

    static func settingsChatSignedIn(_ email: String) -> String {
        String(
            format: NSLocalizedString(
                "browser.settings.chat.signed_in",
                comment: "Settings: the ChatGPT account the chat uses.",
            ),
            email,
        )
    }
}
