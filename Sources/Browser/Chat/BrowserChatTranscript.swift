// BrowserChatTranscript.swift

import Foundation

// MARK: - BrowserChatTranscript

/// What a chat shows: the person's messages, the assistant's answers, each tool it ran, and the questions it waits
/// on. It is rebuilt from the agent's stored messages when a chat opens, then follows the agent's events.
struct BrowserChatTranscript: Equatable {
    // MARK: Internal

    enum ToolState: Equatable {
        case running
        case done
        case failed
    }

    struct Tool: Equatable {
        let id: String
        let name: String
        /// "Opened example.com", in the person's terms.
        let title: String
        var state: ToolState
        /// The tool's text result, for the row's disclosure.
        var output: String
        /// What `show_html` shows inline: its document and title.
        var html: String?
        var htmlTitle = ""
    }

    struct Question: Equatable {
        let id: String
        let title: String
        let detail: String
        let options: [String]
        var answer: String?
    }

    enum Item: Equatable, Identifiable {
        case user(id: String, text: String)
        case assistant(id: String, text: String, thinking: String)
        case tool(Tool)
        case question(Question)
        case notice(id: String, text: String, isError: Bool)

        // MARK: Internal

        var id: String {
            switch self {
            case .assistant(let id, _, _), .notice(let id, _, _), .user(let id, _): id
            case .tool(let tool): "tool-\(tool.id)"
            case .question(let question): "question-\(question.id)"
            }
        }
    }

    /// The agent's tool that shows HTML in the chat (`openarc-chat.ts`).
    static let showHTMLTool = "show_html"

    private(set) var items = [Item]()
    /// The agent is answering: from its start until it settles.
    private(set) var isRunning = false

    // MARK: Private

    private var streamingAssistant: Int?
    private var counter = 0

    /// The question the agent is waiting on, if any.
    var openQuestion: Question? {
        for item in items.reversed() {
            if case .question(let question) = item, question.answer == nil {
                return question
            }
        }
        return nil
    }

    /// The transcript of messages the agent stored, as `get_messages` returns them.
    init(messages: [[String: Any]] = []) {
        for message in messages {
            switch message["role"] as? String {
            case "user":
                let text = Self.text(message["content"])
                if !text.isEmpty {
                    append(.user(id: nextID(), text: text))
                }
            case "assistant":
                appendAssistant(message, streaming: false)
            case "toolResult":
                finishTool(
                    id: message["toolCallId"] as? String ?? "",
                    output: Self.text(message["content"]),
                    failed: message["isError"] as? Bool == true,
                )
            default:
                break
            }
        }
        // A tool the agent never finished, as when the app quit during it.
        for index in items.indices {
            if case .tool(var tool) = items[index], tool.state == .running {
                tool.state = .failed
                items[index] = .tool(tool)
            }
        }
    }

    /// A tool row, with the HTML `show_html` was called with.
    static func tool(id: String, name: String, arguments: [String: Any]) -> Tool {
        let isHTML = name == showHTMLTool
        return Tool(
            id: id,
            name: name,
            title: title(toolName: name, arguments: arguments),
            state: .running,
            output: "",
            html: isHTML ? arguments["html"] as? String ?? "" : nil,
            htmlTitle: isHTML ? arguments["title"] as? String ?? "" : "",
        )
    }

    /// "Open", "Read the page": a tool call in the person's terms.
    static func title(toolName: String, arguments: [String: Any]) -> String {
        let name = toolName.replacingOccurrences(of: "mcp__openarc__browser_", with: "")
        let argument = { (keys: [String]) in
            keys.lazy.compactMap { arguments[$0] as? String }.first { !$0.isEmpty }.map(Self.shortened) ?? ""
        }
        let joined = { (verb: String, object: String) in object.isEmpty ? verb : "\(verb) \(object)" }
        if toolName.hasPrefix("mcp__computer__") {
            switch toolName.dropFirst("mcp__computer__".count) {
            case "get_accessibility_tree", "get_window_state", "list_apps", "list_windows", "verify_state", "zoom":
                return BrowserStrings.chatToolApps
            case "get_desktop_state": return BrowserStrings.chatToolScreenshot
            case "launch_app": return joined(BrowserStrings.chatToolOpen, argument(["name", "bundle_id"]))
            // The driver's click names no target the person would know.
            case "click", "double_click", "right_click": return BrowserStrings.chatToolClick
            case "set_value", "type_text": return joined(BrowserStrings.chatToolType, argument(["text", "value"]))
            case "press_key": return joined(BrowserStrings.chatToolPress, argument(["key"]))
            case "hotkey":
                let keys = (arguments["keys"] as? [Any] ?? []).compactMap { $0 as? String }
                return joined(BrowserStrings.chatToolPress, keys.joined(separator: "+"))
            case "check_permissions", "get_guide": return BrowserStrings.chatToolAppsReady
            default: return BrowserStrings.chatToolApp
            }
        }
        switch name {
        // Only Cua Driver's tools load through tool_search in the chat (`openarc-chat.ts`).
        case "tool_search": return BrowserStrings.chatToolAppsReady
        case "navigate", "open": return joined(BrowserStrings.chatToolOpen, argument(["url"]))
        // The agent's own `read` reads a file; the browser's reads a page.
        case "read" where toolName != "read":
            let target = argument(["url", "selector", "target"])
            return target.isEmpty ? BrowserStrings.chatToolReadPage : joined(BrowserStrings.chatToolRead, target)
        case "snapshot": return BrowserStrings.chatToolSnapshot
        case "eval": return BrowserStrings.chatToolScript
        case "screenshot": return BrowserStrings.chatToolScreenshot
        case "click", "double_click": return joined(BrowserStrings.chatToolClick, argument(["target", "ref"]))
        case "fill", "type": return joined(BrowserStrings.chatToolType, argument(["text", "value"]))
        case "press": return joined(BrowserStrings.chatToolPress, argument(["key", "keys"]))
        case "history": return BrowserStrings.chatToolHistory
        case "note", "notes": return BrowserStrings.chatToolNotes
        case "tabs": return BrowserStrings.chatToolTabs
        case "here": return BrowserStrings.chatToolHere
        case "bash", "powershell": return joined(BrowserStrings.chatToolCommand, argument(["command"]))
        case "edit", "write": return joined(BrowserStrings.chatToolWrite, argument(["path"]))
        default:
            if toolName == "read" { return joined(BrowserStrings.chatToolReadFile, argument(["path"])) }
            return name.replacingOccurrences(of: "_", with: " ").capitalized(with: nil)
        }
    }

    /// The text of message content: a string, or the text blocks of a list.
    private static func text(_ content: Any?) -> String {
        if let string = content as? String {
            return string
        }
        let blocks = content as? [[String: Any]] ?? []
        return blocks.compactMap { $0["type"] as? String == "text" ? $0["text"] as? String : nil }
            .joined(separator: "\n")
    }

    private static func shortened(_ text: String) -> String {
        var text = text.replacingOccurrences(of: "\n", with: " ")
        for prefix in ["https://", "http://", "www."] where text.hasPrefix(prefix) {
            text.removeFirst(prefix.count)
        }
        return text.count > 60 ? String(text.prefix(59)) + "…" : text
    }

    /// Follows one event from the agent's output.
    mutating func apply(_ event: [String: Any]) {
        switch event["type"] as? String {
        case "agent_start":
            isRunning = true
        case "agent_settled":
            isRunning = false
            streamingAssistant = nil
            for index in items.indices {
                if case .question(var question) = items[index], question.answer == nil {
                    question.answer = ""
                    items[index] = .question(question)
                }
            }
        case "message_start":
            guard let message = event["message"] as? [String: Any] else { return }
            switch message["role"] as? String {
            case "user":
                let text = Self.text(message["content"])
                if !text.isEmpty {
                    append(.user(id: nextID(), text: text))
                }
            case "assistant":
                streamingAssistant = items.count
                append(.assistant(id: nextID(), text: "", thinking: ""))
            default:
                break
            }
        case "message_update":
            guard let update = event["assistantMessageEvent"] as? [String: Any], let index = streamingAssistant,
                  case .assistant(let id, let text, let thinking) = items[index]
            else { return }
            let delta = update["delta"] as? String ?? ""
            switch update["type"] as? String {
            case "text_delta": items[index] = .assistant(id: id, text: text + delta, thinking: thinking)
            case "thinking_delta": items[index] = .assistant(id: id, text: text, thinking: thinking + delta)
            default: break
            }
        case "message_end":
            guard let message = event["message"] as? [String: Any], message["role"] as? String == "assistant",
                  let index = streamingAssistant
            else { return }
            streamingAssistant = nil
            items.remove(at: index)
            appendAssistant(message, streaming: true, at: index)
        case "tool_execution_start":
            let id = event["toolCallId"] as? String ?? nextID()
            let name = event["toolName"] as? String ?? ""
            let arguments = event["args"] as? [String: Any] ?? [:]
            if !items.contains(where: { $0.id == "tool-\(id)" }) {
                append(.tool(Self.tool(id: id, name: name, arguments: arguments)))
            }
        case "tool_execution_end":
            finishTool(
                id: event["toolCallId"] as? String ?? "",
                output: Self.text((event["result"] as? [String: Any])?["content"]),
                failed: event["isError"] as? Bool == true,
            )
        case "extension_ui_request":
            applyQuestion(event)
        case "extension_error":
            append(.notice(id: nextID(), text: event["error"] as? String ?? "", isError: true))
        case "auto_retry_end":
            if event["success"] as? Bool == false, let error = event["finalError"] as? String {
                append(.notice(id: nextID(), text: error, isError: true))
            }
        default:
            break
        }
    }

    /// Records the person's answer to a question.
    mutating func answer(questionID: String, with option: String) {
        for index in items.indices {
            if case .question(var question) = items[index], question.id == questionID {
                question.answer = option
                items[index] = .question(question)
            }
        }
    }

    mutating func appendNotice(_ text: String, isError: Bool) {
        append(.notice(id: nextID(), text: text, isError: isError))
    }

    private mutating func nextID() -> String {
        counter += 1
        return "item-\(counter)"
    }

    private mutating func append(_ item: Item) {
        items.append(item)
    }

    /// An assistant message's text, its tool calls as rows, and its error, if it ended with one.
    private mutating func appendAssistant(_ message: [String: Any], streaming: Bool, at index: Int? = nil) {
        var added = [Item]()
        let blocks = message["content"] as? [[String: Any]] ?? []
        let text = blocks.compactMap { $0["type"] as? String == "text" ? $0["text"] as? String : nil }
            .joined(separator: "\n")
        let thinking = blocks.compactMap { $0["type"] as? String == "thinking" ? $0["thinking"] as? String : nil }
            .joined(separator: "\n")
        if !text.isEmpty || !thinking.isEmpty {
            added.append(.assistant(id: nextID(), text: text, thinking: thinking))
        }
        // Live, a tool's row comes from its execution events; stored, from the call.
        if !streaming {
            for block in blocks where block["type"] as? String == "toolCall" {
                added.append(.tool(Self.tool(
                    id: block["id"] as? String ?? nextID(),
                    name: block["name"] as? String ?? "",
                    arguments: block["arguments"] as? [String: Any] ?? [:],
                )))
            }
        }
        switch message["stopReason"] as? String {
        case "error":
            added.append(.notice(
                id: nextID(),
                text: message["errorMessage"] as? String ?? BrowserStrings.chatAgentFailed,
                isError: true,
            ))
        case "aborted":
            added.append(.notice(id: nextID(), text: BrowserStrings.chatStopped, isError: false))
        default:
            break
        }
        items.insert(contentsOf: added, at: min(index ?? items.count, items.count))
    }

    private mutating func finishTool(id: String, output: String, failed: Bool) {
        guard let index = items.firstIndex(where: { $0.id == "tool-\(id)" }), case .tool(var tool) = items[index] else {
            return
        }
        tool.state = failed ? .failed : .done
        tool.output = output
        items[index] = .tool(tool)
    }

    private mutating func applyQuestion(_ event: [String: Any]) {
        guard let id = event["id"] as? String else { return }
        switch event["method"] as? String {
        case "confirm", "select":
            let lines = (event["title"] as? String ?? "").split(separator: "\n", maxSplits: 1).map(String.init)
            let options = event["method"] as? String == "confirm"
                ? [BrowserStrings.chatAllow, BrowserStrings.chatDeny]
                : event["options"] as? [String] ?? []
            append(.question(Question(
                id: id,
                title: lines.first ?? "",
                detail: lines.count > 1 ? lines[1] : event["message"] as? String ?? "",
                options: options,
                answer: nil,
            )))
        case "notify":
            if let message = event["message"] as? String {
                append(.notice(id: nextID(), text: message, isError: event["notifyType"] as? String == "error"))
            }
        default:
            break
        }
    }
}
