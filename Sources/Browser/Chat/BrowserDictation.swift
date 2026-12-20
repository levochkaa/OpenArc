// BrowserDictation.swift

import AVFAudio
import Foundation
import Security
import Speech
#if os(macOS)
    import AVFoundation
#endif

// MARK: - BrowserDictationEngine

/// What turns the chat's dictation into text: macOS on the Mac, or OpenAI's Whisper with the person's own key.
enum BrowserDictationEngine: String, CaseIterable {
    case system
    case openAI

    /// The engines Settings offers: macOS's own transcriber needs macOS 26.
    static var offeredHere: [BrowserDictationEngine] {
        isSystemAvailable ? allCases : [.openAI]
    }

    static var isSystemAvailable: Bool {
        guard #available(macOS 26.0, iOS 26, *) else { return false }
        #if os(macOS)
            return BrowserSystemVersion.isAtLeast(26)
        #else
            return true
        #endif
    }
}

// MARK: - BrowserDictationConfiguration

/// Dictation's settings at the moment a recording ends.
struct BrowserDictationConfiguration: Equatable {
    enum Failure: LocalizedError {
        case missingKey

        var errorDescription: String? {
            BrowserStrings.chatDictationMissingKey
        }
    }

    var engine = BrowserDictationEngine.system
    /// The language to listen for, as an identifier ("ru-RU"). Empty: the system's language for macOS, and any
    /// language for Whisper, which tells them apart itself.
    var language = ""
    var openAIKey: String?

    /// The transcriber these settings ask for.
    /// Before macOS 26 there is no transcriber of macOS's own, and Whisper takes its place.
    func transcriber() throws -> any BrowserDictationTranscriber {
        if engine == .system, #available(macOS 26.0, iOS 26, *), BrowserDictationEngine.isSystemAvailable {
            return BrowserSystemDictationTranscriber(language: language)
        }
        guard let openAIKey, !openAIKey.isEmpty else { throw Failure.missingKey }
        return BrowserWhisperTranscriber(apiKey: openAIKey, language: language)
    }
}

// MARK: - BrowserDictationKey

/// The person's OpenAI key for dictation. On the Mac it stays in the login
/// keychain; on an iPhone or iPad it goes to iCloud Keychain, which brings it
/// to the person's other iPhones and iPads.
enum BrowserDictationKey {
    static let account = "openai"
    static let didChangeNotification = Notification.Name("BrowserDictationKey.didChange")

    /// A copy started with a runtime suffix keeps its own, so an automated check never reads the person's key, which
    /// would ask for the login keychain's password on the person's screen.
    static var service: String { BrowserRuntimeIdentity.keychainService("OpenArc Dictation") }

    private static var baseQuery: [String: Any] {
        var query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
        ]
        #if os(iOS)
            // A key typed on this device or synced from another one.
            query[kSecAttrSynchronizable as String] = kSecAttrSynchronizableAny
        #endif
        return query
    }

    static func read() -> String? {
        var query = baseQuery
        query[kSecReturnData as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne
        var item: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &item) == errSecSuccess, let data = item as? Data else {
            return nil
        }
        return String(data: data, encoding: .utf8)
    }

    /// Stores the key, or removes it when empty; the keychain's answer.
    @discardableResult static func write(_ value: String?) -> OSStatus {
        defer { NotificationCenter.default.post(name: didChangeNotification, object: nil) }
        let query = baseQuery
        let value = value?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        guard !value.isEmpty else {
            return SecItemDelete(query as CFDictionary)
        }
        let data = Data(value.utf8)
        let updated = SecItemUpdate(query as CFDictionary, [kSecValueData as String: data] as CFDictionary)
        guard updated == errSecItemNotFound else { return updated }
        var add = query
        add[kSecValueData as String] = data
        #if os(iOS)
            add[kSecAttrSynchronizable as String] = kCFBooleanTrue
            add[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlock
        #endif
        return SecItemAdd(add as CFDictionary, nil)
    }
}

// MARK: - BrowserDictationTranscriber

/// Turns a recording into text.
protocol BrowserDictationTranscriber: Sendable {
    func transcribe(_ url: URL) async throws -> String
}

// MARK: - BrowserSystemDictationTranscriber

/// macOS's own dictation, on the Mac: the first time for a language, macOS downloads its model.
@available(macOS 26.0, iOS 26, *) struct BrowserSystemDictationTranscriber: BrowserDictationTranscriber {
    enum Failure: LocalizedError {
        case unsupportedLanguage(String)

        var errorDescription: String? {
            switch self {
            case .unsupportedLanguage(let name): BrowserStrings.chatDictationUnsupportedLanguage(name)
            }
        }
    }

    let language: String

    /// Joins the transcriber's pieces with one space between them.
    static func join(_ pieces: [String]) -> String {
        pieces.map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty }
            .joined(separator: " ")
    }

    func transcribe(_ url: URL) async throws -> String {
        let requested = language.isEmpty ? Locale.current : Locale(identifier: language)
        guard let locale = await DictationTranscriber.supportedLocale(equivalentTo: requested) else {
            throw Failure.unsupportedLanguage(
                Locale.current.localizedString(forIdentifier: requested.identifier) ?? requested.identifier,
            )
        }
        let transcriber = DictationTranscriber(locale: locale, preset: .longDictation)
        if let request = try await AssetInventory.assetInstallationRequest(supporting: [transcriber]) {
            try await request.downloadAndInstall()
        }
        let results = transcriber.results
        let collector = Task { () throws -> [String] in
            var pieces = [String]()
            for try await result in results {
                pieces.append(String(result.text.characters))
            }
            return pieces
        }
        let file = try AVAudioFile(forReading: url)
        let analyzer = try await SpeechAnalyzer(inputAudioFile: file, modules: [transcriber], finishAfterFile: true)
        let pieces = try await collector.value
        withExtendedLifetime(analyzer) {}
        return Self.join(pieces)
    }
}

// MARK: - BrowserWhisperTranscriber

/// OpenAI's Whisper, with the person's own API key: the recording goes to OpenAI.
struct BrowserWhisperTranscriber: BrowserDictationTranscriber {
    enum Failure: LocalizedError {
        case service(status: Int, message: String)

        var errorDescription: String? {
            switch self {
            case .service(let status, let message): BrowserStrings.chatDictationServiceFailed(status, message)
            }
        }
    }

    static let endpoint = URL(string: "https://api.openai.com/v1/audio/transcriptions")!
    static let model = "whisper-1"

    let apiKey: String
    var language = ""
    var session = URLSession.shared

    /// The text of a transcription answer, or the reason OpenAI gives for refusing it.
    static func text(fromResponse data: Data, status: Int) throws -> String {
        let object = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
        guard (200..<300).contains(status), let text = object?["text"] as? String else {
            let message = (object?["error"] as? [String: Any])?["message"] as? String
                ?? String(decoding: data.prefix(300), as: UTF8.self)
            throw Failure.service(status: status, message: message)
        }
        return text.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    /// A multipart upload of the recording with the model, and the language when one is set.
    func request(for audio: Data, fileName: String) -> URLRequest {
        let boundary = "OpenArc-\(UUID().uuidString)"
        var request = URLRequest(url: Self.endpoint)
        request.httpMethod = "POST"
        request.timeoutInterval = 120
        request.setValue("Bearer \(apiKey)", forHTTPHeaderField: "Authorization")
        request.setValue("multipart/form-data; boundary=\(boundary)", forHTTPHeaderField: "Content-Type")
        var body = Data()
        func field(_ name: String, _ value: String) {
            body.append(Data("--\(boundary)\r\nContent-Disposition: form-data; name=\"\(name)\"\r\n\r\n".utf8))
            body.append(Data("\(value)\r\n".utf8))
        }
        field("model", Self.model)
        field("response_format", "json")
        // Whisper takes an ISO 639-1 code; without one it recognizes the language itself.
        let code = (Locale(identifier: language) as NSLocale).languageCode
        if !code.isEmpty, !language.isEmpty {
            field("language", code)
        }
        body.append(Data((
            "--\(boundary)\r\nContent-Disposition: form-data; name=\"file\"; filename=\"\(fileName)\"\r\n"
                + "Content-Type: audio/mp4\r\n\r\n"
        ).utf8))
        body.append(audio)
        body.append(Data("\r\n--\(boundary)--\r\n".utf8))
        request.httpBody = body
        return request
    }

    func transcribe(_ url: URL) async throws -> String {
        let audio = try Data(contentsOf: url)
        let (data, response) = try await session.data(for: request(for: audio, fileName: url.lastPathComponent))
        return try Self.text(fromResponse: data, status: (response as? HTTPURLResponse)?.statusCode ?? 0)
    }
}

// MARK: - BrowserDictationRecorder

/// Records the microphone into an AAC file for dictation and reports how loud each moment is.
@MainActor final class BrowserDictationRecorder {
    // MARK: Internal

    enum Failure: LocalizedError {
        case microphoneDenied
        case noInput

        var errorDescription: String? {
            switch self {
            case .microphoneDenied: BrowserStrings.chatDictationMicrophoneDenied
            case .noInput: BrowserStrings.chatDictationNoInput
            }
        }
    }

    /// How loud the last moment was, from 0 (silence) to 1.
    var onLevel: (Float) -> Void = { _ in }

    // MARK: Private

    private var engine: AVAudioEngine?
    private var writer: BrowserDictationFileWriter?
    private var url: URL?

    nonisolated static func requestMicrophone() async -> Bool {
        if #available(macOS 14.0, iOS 17, *) {
            return await AVAudioApplication.requestRecordPermission()
        }
        return await AVCaptureDevice.requestAccess(for: .audio)
    }

    /// The microphone's buffers arrive on an audio thread: the block must not belong to the main actor, which
    /// Swift checks when it runs.
    private nonisolated static func tap(writing writer: BrowserDictationFileWriter) -> AVAudioNodeTapBlock {
        { buffer, _ in writer.write(buffer) }
    }

    /// Hands each level to the main actor, from the audio thread.
    private nonisolated static func levels(to recorder: BrowserDictationRecorder) -> @Sendable (Float) -> Void {
        { [weak recorder] level in
            Task { @MainActor in recorder?.onLevel(level) }
        }
    }

    /// Asks for the microphone the first time, then starts recording.
    func start() async throws {
        try Task.checkCancellation()
        guard await Self.requestMicrophone() else { throw Failure.microphoneDenied }
        try Task.checkCancellation()
        let engine = AVAudioEngine()
        let input = engine.inputNode
        let format = input.outputFormat(forBus: 0)
        guard format.sampleRate > 0, format.channelCount > 0 else { throw Failure.noInput }
        let url = FileManager.default
            .temporaryDirectory
            .appendingPathComponent("openarc-dictation-\(UUID().uuidString).m4a")
        let file = try AVAudioFile(
            forWriting: url,
            settings: [
                AVFormatIDKey: kAudioFormatMPEG4AAC,
                AVSampleRateKey: format.sampleRate,
                AVNumberOfChannelsKey: min(format.channelCount, 2),
            ],
            commonFormat: .pcmFormatFloat32,
            interleaved: false,
        )
        let writer = BrowserDictationFileWriter(file: file, onLevel: Self.levels(to: self))
        input.installTap(onBus: 0, bufferSize: 2048, format: format, block: Self.tap(writing: writer))
        engine.prepare()
        do {
            try engine.start()
        } catch {
            input.removeTap(onBus: 0)
            try? FileManager.default.removeItem(at: url)
            throw error
        }
        self.engine = engine
        self.writer = writer
        self.url = url
    }

    /// Ends the recording and answers its file, which the caller deletes.
    func stop() -> URL? {
        engine?.inputNode.removeTap(onBus: 0)
        engine?.stop()
        engine = nil
        writer?.close()
        writer = nil
        defer { url = nil }
        return url
    }

    /// Ends the recording and deletes it.
    func cancel() {
        if let url = stop() {
            try? FileManager.default.removeItem(at: url)
        }
    }
}

// MARK: - BrowserDictationFileWriter

/// Writes the microphone's buffers on the audio thread, keeping only the channels the file has.
private final class BrowserDictationFileWriter: @unchecked Sendable {
    private let lock = NSLock()
    private var file: AVAudioFile?
    private let onLevel: @Sendable (Float) -> Void

    init(file: AVAudioFile, onLevel: @escaping @Sendable (Float) -> Void) {
        self.file = file
        self.onLevel = onLevel
    }

    /// Loudness as dBFS mapped onto 0…1, from -50 dB.
    static func level(_ buffer: AVAudioPCMBuffer) -> Float {
        guard let samples = buffer.floatChannelData?[0], buffer.frameLength > 0 else { return 0 }
        var sum: Float = 0
        for index in 0..<Int(buffer.frameLength) {
            sum += samples[index] * samples[index]
        }
        let rms = (sum / Float(buffer.frameLength)).squareRoot()
        let decibels = 20 * log10(max(rms, 0.000_001))
        return min(max((decibels + 50) / 50, 0), 1)
    }

    func write(_ buffer: AVAudioPCMBuffer) {
        lock.lock()
        defer { lock.unlock() }
        guard let file else { return }
        let channels = file.processingFormat.channelCount
        if buffer.format.channelCount != channels,
           let trimmed = AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: buffer.frameLength),
           let source = buffer.floatChannelData, let target = trimmed.floatChannelData
        {
            trimmed.frameLength = buffer.frameLength
            for channel in 0..<Int(channels) {
                target[channel].update(from: source[channel], count: Int(buffer.frameLength))
            }
            try? file.write(from: trimmed)
        } else {
            try? file.write(from: buffer)
        }
        onLevel(Self.level(buffer))
    }

    func close() {
        lock.lock()
        defer { lock.unlock() }
        // Before macOS 15 the file closes when it goes.
        if #available(macOS 15.0, iOS 18, *) {
            file?.close()
        }
        file = nil
    }
}
