// BrowserChatSession.swift

import Combine
import Foundation

// MARK: - BrowserChatModelChoice

/// A model the chat can answer with, as the agent lists it.
struct BrowserChatModelChoice: Equatable, Hashable {
    let provider: String
    let id: String
    let name: String

    /// The model's key in the list of shown models.
    var key: String {
        "\(provider)/\(id)"
    }

    init(provider: String, id: String, name: String) {
        self.provider = provider
        self.id = id
        self.name = name
    }

    init?(_ object: [String: Any]?) {
        guard let object, let provider = object["provider"] as? String, let id = object["id"] as? String,
              id != "unknown"
        else { return nil }
        self.init(provider: provider, id: id, name: object["name"] as? String ?? id)
    }
}

// MARK: - BrowserChatModelList

/// Which models the model menu under the message field lists: a few current ones by default, the rest once the
/// person shows them from the panel's Models button.
enum BrowserChatModelList {
    static let defaultShown: Set<String> = Set(
        [BrowserChatAgentFiles.defaultModelID, "gpt-6.3-astra", "gpt-6.1-terra"]
            .map { "\(BrowserChatAgentFiles.openAIProvider)/\($0)" },
    )

    /// Pi includes this alias in its catalog, but a ChatGPT account cannot use it.
    static func supported(provider: String, id: String) -> Bool {
        provider != BrowserChatAgentFiles.openAIProvider || id.lowercased() != "chat-latest"
    }

    static func listed(_ catalog: [[String: Any]]) -> [BrowserChatModelChoice] {
        catalog.compactMap { BrowserChatModelChoice($0) }.filter { supported(provider: $0.provider, id: $0.id) }
    }

    /// The models the menu lists, newest first. The model in use stays listed, and a plan that offers none of the
    /// shown ones lists all of its own.
    static func menu(
        models: [BrowserChatModelChoice],
        shown: Set<String>,
        current: BrowserChatModelChoice?,
    ) -> [BrowserChatModelChoice] {
        let listed = models.filter { shown.contains($0.key) || $0 == current }
        return sorted(listed.contains(where: { $0 != current }) ? listed : models)
    }

    /// Newest first: by the version in the model's ID (GPT-6.2 before GPT-6.1 before GPT-5), the
    /// o-series between GPT-4.1 and GPT-5, and models without a version last. One version's models go by name.
    static func sorted(_ models: [BrowserChatModelChoice]) -> [BrowserChatModelChoice] {
        models.enumerated()
            .sorted { first, second in
                let a = rank(first.element)
                let b = rank(second.element)
                if a != b {
                    return a > b
                }
                let byName = first.element.name.localizedStandardCompare(second.element.name)
                return byName == .orderedSame ? first.offset < second.offset : byName == .orderedAscending
            }
            .map(\.element)
    }

    /// How new a model is, from its ID: higher is newer, and an ID without a version ranks below every version.
    private static func rank(_ model: BrowserChatModelChoice) -> Double {
        let id = model.id.lowercased()
        if let match = id.firstMatch(of: /^gpt-(\d+)(?:\.(\d+))?/) {
            let major = Double(match.1) ?? 0
            let minor = match.2.flatMap { Double($0) } ?? 0
            return major + minor / 100
        }
        // o1, o3, o4-mini came after GPT-4.1 and before GPT-5.
        if let match = id.firstMatch(of: /^o(\d+)/) {
            return 4.5 + (Double(match.1) ?? 0) / 100
        }
        return -1
    }
}

// MARK: - BrowserChatSession

/// One chat: its agent process, started when the chat is first shown or written to, and what it shows.
@MainActor final class BrowserChatSession: ObservableObject {
    // MARK: Internal

    enum State: Equatable {
        case idle
        case starting
        case ready
        case failed(String)
    }

    let id: String
    @Published private(set) var transcript = BrowserChatTranscript()
    @Published private(set) var state = State.idle
    @Published private(set) var model: BrowserChatModelChoice?
    @Published private(set) var models = [BrowserChatModelChoice]()
    /// How hard the model reasons: "off", "low", "medium"…, as the agent names it.
    @Published private(set) var thinkingLevel: String?
    /// The levels the model offers; only "off" for one that does not reason.
    @Published private(set) var thinkingLevels = [String]()

    /// The first message, which names the chat in the sidebar.
    var onFirstMessage: ((String) -> Void)?
    /// Anything changed that the chat's list keeps: its last activity.
    var onActivity: (() -> Void)?
    /// The person picked a model or a reasoning level: the next chats start with them.
    var onChooseDefaults: ((BrowserChatModelChoice?, String?) -> Void)?

    // MARK: Private

    private let launch: () throws -> BrowserChatAgentProcess.Launch
    private var process: BrowserChatAgentProcess?

    init(id: String, launch: @escaping () throws -> BrowserChatAgentProcess.Launch) {
        self.id = id
        self.launch = launch
    }

    /// Starts the agent and shows the conversation it stored. Does nothing while it runs.
    func start() async {
        guard process == nil else { return }
        state = .starting
        do {
            let process = try BrowserChatAgentProcess(launch: launch())
            process.onEvent = { [weak self] event in self?.receive(event) }
            process.onExit = { [weak self] errors in self?.processEnded(errors: errors) }
            try process.start()
            self.process = process
            let messages = try await process.send(["type": "get_messages"])["messages"] as? [[String: Any]] ?? []
            transcript = BrowserChatTranscript(messages: messages)
            models = try await BrowserChatModelList.listed(
                process.send(["type": "get_available_models"])["models"] as? [[String: Any]] ?? [],
            )
            try await refreshModelState()
            state = .ready
            // pi first reports its cached catalog and refreshes it asynchronously.
            Task { [weak self, weak process] in
                for delay in [3, 12] {
                    try? await Task.sleep(for: .seconds(delay))
                    guard let self, let process, self.process === process else { return }
                    await refreshCatalog()
                }
            }
        } catch {
            process?.stop()
            process = nil
            state = .failed(error.localizedDescription)
        }
    }

    func refreshCatalog() async {
        guard let process,
              let reply = try? await process.send(["type": "get_available_models"]),
              self.process === process, let available = reply["models"] as? [[String: Any]] else { return }
        let choices = BrowserChatModelList.listed(available)
        if !choices.isEmpty, models != choices { models = choices }
    }

    /// Sends the person's message. While the agent works, it goes in after the current step.
    func send(_ text: String, images: [Data] = []) async {
        let text = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty || !images.isEmpty else { return }
        if process == nil {
            await start()
        }
        guard let process, state == .ready else { return }
        let isFirst = !transcript.items.contains {
            if case .user = $0 {
                true
            } else {
                false
            }
        }
        var command: [String: Any] = ["type": "prompt", "message": text]
        if !images.isEmpty {
            command["images"] = images
                .map { ["type": "image", "data": $0.base64EncodedString(), "mimeType": "image/png"] }
        }
        if transcript.isRunning {
            command["streamingBehavior"] = "steer"
        }
        do {
            try await process.send(command)
            if isFirst {
                onFirstMessage?(text)
                _ = try? await process.send(["type": "set_session_name", "name": BrowserChatStore.title(from: text)])
            }
            onActivity?()
        } catch {
            transcript.appendNotice(error.localizedDescription, isError: true)
        }
    }

    /// Stops the answer in progress.
    func stop() {
        guard let process, transcript.isRunning else { return }
        if let question = transcript.openQuestion {
            answer(question, with: BrowserStrings.chatDeny)
        }
        Task { _ = try? await process.send(["type": "abort"]) }
    }

    func answer(_ question: BrowserChatTranscript.Question, with option: String) {
        guard question.answer == nil else { return }
        transcript.answer(questionID: question.id, with: option)
        var response: [String: Any] = ["type": "extension_ui_response", "id": question.id]
        if question.options == [BrowserStrings.chatAllow, BrowserStrings.chatDeny] {
            response["confirmed"] = option == BrowserStrings.chatAllow
        } else {
            response["value"] = option
        }
        process?.post(response)
    }

    func select(_ choice: BrowserChatModelChoice) {
        guard let process, choice != model else { return }
        let previous = model
        model = choice
        Task {
            do {
                try await process.send(["type": "set_model", "provider": choice.provider, "modelId": choice.id])
                try await refreshModelState()
                onChooseDefaults?(model, thinkingLevel)
            } catch {
                model = previous
                transcript.appendNotice(error.localizedDescription, isError: true)
            }
        }
    }

    /// Sets how hard the model reasons; the agent keeps it for the next chats too.
    func select(thinkingLevel level: String) {
        guard let process, level != thinkingLevel else { return }
        let previous = thinkingLevel
        thinkingLevel = level
        Task {
            do {
                try await process.send(["type": "set_thinking_level", "level": level])
                // Only the level: the model may already be another one on its way in.
                onChooseDefaults?(nil, level)
            } catch {
                thinkingLevel = previous
                transcript.appendNotice(error.localizedDescription, isError: true)
            }
        }
    }

    /// Ends the agent, as when the chat is deleted or the person signs out.
    func shutDown() {
        process?.stop()
        process = nil
        state = .idle
    }

    /// The model in use, its reasoning level and the levels it offers.
    private func refreshModelState() async throws {
        guard let process else { return }
        var state = try await process.send(["type": "get_state"])
        // Pi restores a conversation’s previous model independently of the defaults.
        if let kept = BrowserChatModelChoice(state["model"] as? [String: Any]),
           !BrowserChatModelList.supported(provider: kept.provider, id: kept.id)
        {
            try await process.send([
                "type": "set_model", "provider": BrowserChatAgentFiles.openAIProvider,
                "modelId": BrowserChatAgentFiles.defaultModelID,
            ])
            state = try await process.send(["type": "get_state"])
        }
        model = BrowserChatModelChoice(state["model"] as? [String: Any])
        thinkingLevel = state["thinkingLevel"] as? String
        thinkingLevels = try await process.send(["type": "get_available_thinking_levels"])["levels"] as? [String] ?? []
    }

    private func receive(_ event: [String: Any]) {
        if event["type"] as? String == "thinking_level_changed", let level = event["level"] as? String {
            thinkingLevel = level
        }
        transcript.apply(event)
        if event["type"] as? String == "agent_settled" {
            onActivity?()
        }
    }

    private func processEnded(errors: String) {
        guard process != nil else { return }
        process = nil
        let line = errors.split(separator: "\n").last { !$0.trimmingCharacters(in: .whitespaces).isEmpty }
        state = .failed(line.map(String.init) ?? BrowserStrings.chatAgentStopped)
        transcript.appendNotice(BrowserStrings.chatAgentStopped, isError: true)
    }
}
