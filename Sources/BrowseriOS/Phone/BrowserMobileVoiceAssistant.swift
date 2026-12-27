// BrowserMobileVoiceAssistant.swift

import AVFoundation
import FoundationModels
import Speech

// MARK: - BrowserMobileVoiceAssistant

/// A spoken conversation: it listens, sends what it heard to the on-device
/// Apple Intelligence model with the page as context, reads the answer
/// aloud and listens again. Without the model, what it heard becomes a web
/// search.
@MainActor final class BrowserMobileVoiceAssistant: NSObject {
    // MARK: Internal

    enum Phase: Equatable {
        case listening
        case thinking
        case speaking
    }

    /// The page the conversation starts on.
    struct Page: Equatable {
        var title: String
        var url: String
        var text: String
    }

    /// How long the words have to stop before the question counts as asked.
    nonisolated static let silence: TimeInterval = 1.2
    /// The most page text the model gets, in characters.
    nonisolated static let pageTextLimit = 6000

    /// Whether the on-device model can answer now.
    static var canAnswer: Bool {
        if #available(iOS 26,*), case .available = SystemLanguageModel.default.availability { return true }
        return false
    }

    #if DEBUG
        private static var checkQuestion: String? { ProcessInfo.processInfo.environment["OPENARC_VOICE_QUESTION"] }
    #endif

    var onPhase: ((Phase) -> Void)?
    /// The words to show: what is being heard, then the answer.
    var onText: ((String) -> Void)?
    var onLevel: ((Float) -> Void)?
    /// The model cannot answer: search the web for what was said.
    var onSearch: ((String) -> Void)?
    /// Listening ended with nothing heard, or could not start.
    var onFinish: (() -> Void)?

    private(set) var phase = Phase.listening

    // MARK: Private

    private let dictation = BrowserMobileDictation()
    private let synthesizer = AVSpeechSynthesizer()
    private var session: AnyObject?
    private var page: Page?
    private var heard = ""
    private var silenceTimer: Timer?
    private var answerTask: Task<Void, Never>?
    private var isRunning = false
    private var language: String?

    /// The language the answers are read in: `language`, or the system voice's.
    private var spokenLanguage: String {
        language.flatMap { (Locale(identifier: $0) as NSLocale).languageCode }
            ?? AVSpeechSynthesisVoice.currentLanguageCode()
    }

    override init() {
        super.init()
        synthesizer.delegate = self
        dictation.taskHint = .dictation
        dictation.onText = { [weak self] text in self?.heard(text) }
        dictation.onLevel = { [weak self] level in self?.onLevel?(level) }
        dictation.onListeningChange = { [weak self] listening in
            guard let self, !listening, isRunning, phase == .listening else { return }
            // The recognizer gave up on its own: ask what was heard.
            ask()
        }
    }

    /// The instructions the model answers by, with the page it starts on.
    /// They name the `language` of the voice, such as "Turkish": next to an
    /// English page the model does not always keep to the question's. Nil for
    /// one the model does not write.
    nonisolated static func instructions(page: Page?, language: String?) -> String {
        var lines = [
            "You are the voice assistant of the OpenArc web browser.",
            "Your answers are read aloud, so answer in one to three short spoken sentences,",
            "without lists, markdown, links or emoji.",
            "Always answer in \(language ?? "the language the user speaks").",
        ]
        if let page {
            lines.append("The user is looking at the web page \"\(page.title)\" at \(page.url).")
            lines.append("Its language does not change the language you answer in.")
            if !page.text.isEmpty {
                lines.append("Answer questions about it from its text, which begins:")
                lines.append(String(page.text.prefix(pageTextLimit)))
            }
        }
        return lines.joined(separator: "\n")
    }

    /// Starts the conversation on `page`, listening in `language`.
    func start(page: Page?, language: String?) {
        guard !isRunning else { return }
        isRunning = true
        self.page = page
        self.language = language
        session = nil
        listen()
    }

    /// Ends the conversation: listening, thinking and speaking all stop.
    func stop() {
        guard isRunning else { return }
        isRunning = false
        silenceTimer?.invalidate()
        silenceTimer = nil
        answerTask?.cancel()
        answerTask = nil
        dictation.stop()
        synthesizer.stopSpeaking(at: .immediate)
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }

    private func setPhase(_ phase: Phase) {
        self.phase = phase
        onPhase?(phase)
    }

    private func listen() {
        heard = ""
        setPhase(.listening)
        #if DEBUG
            // Checks ask this instead of speaking into the microphone, once,
            // and hear the answer silently.
            if let question = Self.checkQuestion {
                guard session == nil else {
                    onFinish?()
                    return
                }
                DispatchQueue.main.asyncAfter(deadline: .now() + 1) { [weak self] in self?.heard(question) }
                return
            }
        #endif
        dictation.start(language: language)
    }

    private func heard(_ text: String) {
        guard isRunning, phase == .listening else { return }
        heard = text
        onText?(text)
        silenceTimer?.invalidate()
        silenceTimer = Timer.scheduledTimer(withTimeInterval: Self.silence, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated { self?.ask() }
        }
    }

    private func ask() {
        silenceTimer?.invalidate()
        silenceTimer = nil
        guard isRunning, phase == .listening else { return }
        let question = heard.trimmingCharacters(in: .whitespacesAndNewlines)
        // Thinking before the microphone stops, so its stop asks nothing again.
        setPhase(.thinking)
        dictation.stop()
        guard !question.isEmpty else {
            onFinish?()
            return
        }
        guard #available(iOS 26,*), Self.canAnswer else {
            onSearch?(question)
            return
        }
        let session = session as? LanguageModelSession ??
            LanguageModelSession(instructions: Self.instructions(
                page: page,
                language: BrowserAppLanguage.onDeviceName(spokenLanguage),
            ))
        self.session = session
        answerTask = Task { [weak self] in
            let answer: String
            do {
                answer = try await session.respond(to: question).content
            } catch {
                answer = String(mobile: "Sorry, I can’t answer that.")
            }
            guard let self, isRunning, !Task.isCancelled else { return }
            speak(answer)
        }
    }

    private func speak(_ answer: String) {
        onText?(answer)
        setPhase(.speaking)
        let audio = AVAudioSession.sharedInstance()
        try? audio.setCategory(.playback, mode: .spokenAudio, options: .duckOthers)
        try? audio.setActive(true)
        let utterance = AVSpeechUtterance(string: answer)
        utterance.voice = AVSpeechSynthesisVoice(language: spokenLanguage)
        #if DEBUG
            if Self.checkQuestion != nil { utterance.volume = 0 }
        #endif
        synthesizer.speak(utterance)
    }
}

// MARK: AVSpeechSynthesizerDelegate

extension BrowserMobileVoiceAssistant: AVSpeechSynthesizerDelegate {
    nonisolated func speechSynthesizer(_: AVSpeechSynthesizer, didFinish _: AVSpeechUtterance) {
        Task { @MainActor in
            guard self.isRunning, self.phase == .speaking else { return }
            // The answer is said: listen for the next question.
            self.listen()
        }
    }
}
