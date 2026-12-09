// BrowserMobileDictation.swift

import AVFoundation
import Speech

// MARK: - BrowserMobileDictation

/// Speech to text for the search field: the microphone streams into the
/// system's speech recognizer, which reports the words as they come. With
/// an OpenAI key in Settings, OpenAI's Whisper hears instead: the microphone
/// records until the person pauses or taps again, then the recording goes to
/// OpenAI and its words come back at once.
@MainActor final class BrowserMobileDictation {
    // MARK: Internal

    /// The words heard so far, replacing the previous report.
    var onText: ((String) -> Void)?
    /// Listening started or stopped.
    var onListeningChange: ((Bool) -> Void)?
    /// How loud the microphone is, 0 to 1, many times a second.
    var onLevel: ((Float) -> Void)?
    /// What the words are for: a search, or free speech to an assistant.
    var taskHint = SFSpeechRecognitionTaskHint.search
    /// Whisper could not turn the recording into words; the reason, short.
    var onError: ((String) -> Void)?
    /// The OpenAI key that sends speech to Whisper; none keeps the system's recognizer.
    var whisperKey: () -> String? = { BrowserDictationKey.read() }
    /// How Whisper's recording becomes text; tests stand in for OpenAI.
    var makeWhisperTranscriber: (String) -> any BrowserDictationTranscriber = { key in
        // A language chosen in Settings ▸ Languages; otherwise Whisper tells which one it hears.
        BrowserWhisperTranscriber(apiKey: key, language: BrowserMobileVoiceSearchLanguages.preferred() ?? "")
    }

    private(set) var isListening = false

    // MARK: Private

    private let audioEngine = AVAudioEngine()
    private var request: SFSpeechAudioBufferRecognitionRequest?
    private var task: SFSpeechRecognitionTask?
    private var hasTap = false
    private var recorder: BrowserDictationRecorder?
    private var transcription: Task<Void, Never>?
    private var whisperSpeech = WhisperSpeech()
    /// Each start's number, so a late callback from an earlier one does nothing.
    private var generation = 0
    private var previousAudioSession: (
        category: AVAudioSession.Category,
        mode: AVAudioSession.Mode,
        options: AVAudioSession.CategoryOptions,
    )?

    /// The buffer's loudness, 0 to 1: its RMS on a decibel scale from −50 dB.
    nonisolated static func level(of buffer: AVAudioPCMBuffer) -> Float {
        guard let samples = buffer.floatChannelData?[0], buffer.frameLength > 0 else { return 0 }
        var sum: Float = 0
        for index in 0..<Int(buffer.frameLength) {
            sum += samples[index] * samples[index]
        }
        let rms = (sum / Float(buffer.frameLength)).squareRoot()
        let decibels = 20 * log10(max(rms, 0.000_01))
        return min(max((decibels + 50) / 50, 0), 1)
    }

    /// Whisper's failure in a few words for a toast.
    nonisolated static func shortReason(_ error: any Error) -> String {
        if case BrowserWhisperTranscriber.Failure.service(let status, _) = error, status == 401 {
            return String(localized: "OpenAI didn't accept the key", table: "Mobile")
        }
        if let failure = error as? BrowserDictationRecorder.Failure {
            return failure.localizedDescription
        }
        return String(localized: "Whisper couldn't hear that", table: "Mobile")
    }

    // MARK: Private

    private nonisolated static func speechAuthorization() async -> SFSpeechRecognizerAuthorizationStatus {
        await withCheckedContinuation { continuation in
            SFSpeechRecognizer.requestAuthorization { continuation.resume(returning: $0) }
        }
    }

    /// The microphone's tap runs on the audio thread, so it is built outside
    /// the main actor.
    private nonisolated static func tap(
        feeding request: SFSpeechAudioBufferRecognitionRequest,
        level: @escaping @Sendable (Float) -> Void,
    ) -> AVAudioNodeTapBlock {
        { buffer, _ in
            request.append(buffer)
            level(Self.level(of: buffer))
        }
    }

    private nonisolated static func resultHandler(
        _ deliver: @escaping @MainActor @Sendable (String?, Bool) -> Void,
    ) -> (SFSpeechRecognitionResult?, (any Error)?) -> Void {
        { result, error in
            let text = result?.bestTranscription.formattedString
            let isDone = result?.isFinal == true || error != nil
            Task { @MainActor in deliver(text, isDone) }
        }
    }

    // MARK: Internal

    /// Starts listening in `language` (a BCP 47 code, such as the keyboard's),
    /// or the device's language. Asks for the microphone and speech
    /// recognition the first time.
    func start(language: String?) {
        guard !isListening else { return }
        generation += 1
        let generation = generation
        isListening = true
        onListeningChange?(true)
        if let key = whisperKey(), !key.isEmpty {
            startWhisper(key: key, generation: generation)
            return
        }
        Task {
            let speech = await Self.speechAuthorization()
            let microphone = await AVAudioApplication.requestRecordPermission()
            guard self.generation == generation, isListening else { return }
            guard speech == .authorized, microphone else {
                stop()
                return
            }
            begin(language: language, generation: generation)
        }
    }

    /// The person is done speaking: Whisper's recording goes to be heard and
    /// its words arrive before listening ends; the system's recognizer stops,
    /// keeping what it heard.
    func finish() {
        guard isListening else { return }
        guard let recorder else {
            // Whisper is already hearing the recording, or the system recognizer listens.
            if transcription == nil { stop() }
            return
        }
        self.recorder = nil
        let url = recorder.stop()
        restoreAudioSession()
        guard let url, let key = whisperKey(), !key.isEmpty else {
            url.map { try? FileManager.default.removeItem(at: $0) }
            stop()
            return
        }
        let generation = generation
        let transcriber = makeWhisperTranscriber(key)
        transcription = Task { [weak self] in
            let result: Result<String, any Error>
            do {
                result = try await .success(transcriber.transcribe(url))
            } catch {
                result = .failure(error)
            }
            try? FileManager.default.removeItem(at: url)
            guard let self, self.generation == generation, isListening else { return }
            transcription = nil
            switch result {
            case .success(let text):
                if !text.isEmpty { onText?(text) }
            case .failure(let error):
                onError?(Self.shortReason(error))
            }
            stop()
        }
    }

    /// Stops listening; the words heard so far stay in the field. A Whisper
    /// recording not yet heard is thrown away.
    func stop() {
        guard isListening else { return }
        generation += 1
        isListening = false
        transcription?.cancel()
        transcription = nil
        recorder?.cancel()
        recorder = nil
        if audioEngine.isRunning {
            audioEngine.stop()
        }
        if hasTap {
            audioEngine.inputNode.removeTap(onBus: 0)
            hasTap = false
        }
        request?.endAudio()
        request = nil
        task?.cancel()
        task = nil
        restoreAudioSession()
        onListeningChange?(false)
    }

    private func startWhisper(key _: String, generation: Int) {
        Task { [weak self] in
            let microphone = await AVAudioApplication.requestRecordPermission()
            guard let self, self.generation == generation, isListening else { return }
            guard microphone else {
                stop()
                return
            }
            let session = AVAudioSession.sharedInstance()
            previousAudioSession = (session.category, session.mode, session.categoryOptions)
            let recorder = BrowserDictationRecorder()
            whisperSpeech = WhisperSpeech()
            recorder.onLevel = { [weak self] level in
                guard let self, self.generation == generation, isListening, self.recorder != nil else { return }
                onLevel?(level)
                switch whisperSpeech.hear(level, at: .now) {
                case .listening: break
                case .done: finish()
                case .nothingSaid: stop()
                }
            }
            do {
                try session.setCategory(.record, mode: .measurement, options: .duckOthers)
                try session.setActive(true, options: .notifyOthersOnDeactivation)
                try await recorder.start()
            } catch {
                recorder.cancel()
                if self.generation == generation, isListening {
                    if let failure = error as? BrowserDictationRecorder.Failure {
                        onError?(failure.localizedDescription)
                    }
                    stop()
                }
                return
            }
            guard self.generation == generation, isListening else {
                recorder.cancel()
                return
            }
            self.recorder = recorder
        }
    }

    private func begin(language: String?, generation: Int) {
        let recognizer = language.flatMap { SFSpeechRecognizer(locale: Locale(identifier: $0)) }
            ?? SFSpeechRecognizer()
        guard let recognizer, recognizer.isAvailable else {
            stop()
            return
        }
        let request = SFSpeechAudioBufferRecognitionRequest()
        request.shouldReportPartialResults = true
        // On the device when it can, so the words never leave it.
        request.requiresOnDeviceRecognition = recognizer.supportsOnDeviceRecognition
        request.taskHint = taskHint
        let session = AVAudioSession.sharedInstance()
        previousAudioSession = (session.category, session.mode, session.categoryOptions)
        do {
            try session.setCategory(.record, mode: .measurement, options: .duckOthers)
            try session.setActive(true, options: .notifyOthersOnDeactivation)
            let input = audioEngine.inputNode
            let format = input.outputFormat(forBus: 0)
            guard format.sampleRate > 0, format.channelCount > 0 else {
                stop()
                return
            }
            let level: @Sendable (Float) -> Void = { [weak self] value in
                Task { @MainActor in
                    guard let self, self.generation == generation, self.isListening else { return }
                    self.onLevel?(value)
                }
            }
            input.installTap(
                onBus: 0, bufferSize: 1024, format: format, block: Self.tap(feeding: request, level: level),
            )
            hasTap = true
            audioEngine.prepare()
            try audioEngine.start()
        } catch {
            stop()
            return
        }
        self.request = request
        task = recognizer.recognitionTask(with: request, resultHandler: Self.resultHandler { [weak self] text, done in
            guard let self, self.generation == generation, isListening else { return }
            if let text, !text.isEmpty { onText?(text) }
            if done { stop() }
        })
    }

    private func restoreAudioSession() {
        guard let previous = previousAudioSession else { return }
        previousAudioSession = nil
        let session = AVAudioSession.sharedInstance()
        try? session.setActive(false, options: .notifyOthersOnDeactivation)
        try? session.setCategory(previous.category, mode: previous.mode, options: previous.options)
    }
}

// MARK: - WhisperSpeech

/// When a Whisper recording has what it needs: speech, then a pause; or
/// nothing said for a while; or a long monologue.
struct WhisperSpeech {
    enum Verdict: Equatable {
        case listening
        case done
        case nothingSaid
    }

    static let speechLevel: Float = 0.45
    static let quietLevel: Float = 0.3
    static let pause = Duration.milliseconds(1300)
    static let waitForSpeech = Duration.seconds(8)
    static let longest = Duration.seconds(60)

    private(set) var heard = false

    private var started: ContinuousClock.Instant?
    private var quietSince: ContinuousClock.Instant?

    mutating func hear(_ level: Float, at now: ContinuousClock.Instant) -> Verdict {
        let started = started ?? now
        self.started = started
        if started.duration(to: now) >= Self.longest { return heard ? .done : .nothingSaid }
        if level >= Self.speechLevel {
            heard = true
            quietSince = nil
            return .listening
        }
        guard heard else {
            return started.duration(to: now) >= Self.waitForSpeech ? .nothingSaid : .listening
        }
        if level < Self.quietLevel {
            let quietSince = quietSince ?? now
            self.quietSince = quietSince
            return quietSince.duration(to: now) >= Self.pause ? .done : .listening
        }
        return .listening
    }
}
