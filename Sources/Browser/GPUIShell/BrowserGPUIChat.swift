// BrowserGPUIChat.swift

import Foundation

/// Platform speech services for the GPUI composer. Each recording belongs to one chat window.
@MainActor @objc(OpenArcChat) final class BrowserGPUIChat: NSObject {
    private static let preferences = BrowserUserPreferencesStore()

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

    @objc private(set) var level: Float = 0
    @objc private(set) var failure: String?
    @objc private(set) var transcript: String?

    private let recorder = BrowserDictationRecorder()
    private var startup: Task<Void, Never>?
    private var transcription: Task<Void, Never>?

    @objc static func recording() -> BrowserGPUIChat {
        let recording = BrowserGPUIChat()
        recording.start()
        return recording
    }

    @objc func cancel() {
        startup?.cancel()
        transcription?.cancel()
        recorder.cancel()
    }

    @objc func finish() {
        let config = BrowserDictationConfiguration(
            engine: Self.preferences.dictationEngine,
            language: Self.preferences.dictationLanguage,
            openAIKey: BrowserDictationKey.read(),
        )
        transcription = Task { [weak self, recorder, startup] in
            await startup?.value
            guard !Task.isCancelled, self?.failure == nil else { return }
            guard let url = recorder.stop() else {
                self?.failure = BrowserStrings.chatDictationNoInput
                return
            }
            defer { try? FileManager.default.removeItem(at: url) }
            do {
                let text = try await config.transcriber().transcribe(url)
                guard !Task.isCancelled else { return }
                if text.isEmpty {
                    self?.failure = BrowserStrings.chatDictationNothingHeard
                } else {
                    self?.transcript = text
                }
            } catch {
                self?.failure = error.localizedDescription
            }
        }
    }

    private func start() {
        recorder.onLevel = { [weak self] in self?.level = $0 }
        startup = Task { [weak self, recorder] in
            do {
                try await recorder.start()
                if Task.isCancelled { recorder.cancel() }
            } catch {
                self?.failure = error.localizedDescription
            }
        }
    }
}
