// BrowserMobileWhisperDictationTests.swift

import Foundation
import Security
import Testing

// MARK: - BrowserMobileWhisperDictationTests

@Suite(.serialized)
@MainActor struct BrowserMobileWhisperDictationTests {
    @Test func aPauseAfterSpeechEndsTheRecording() {
        let start = ContinuousClock.now
        var speech = WhisperSpeech()
        #expect(speech.hear(0.1, at: start) == .listening)
        #expect(speech.hear(0.7, at: start + .milliseconds(500)) == .listening)
        #expect(speech.heard)
        #expect(speech.hear(0.1, at: start + .milliseconds(800)) == .listening)
        #expect(speech.hear(0.6, at: start + .milliseconds(1500)) == .listening, "Speaking again resets the pause")
        #expect(speech.hear(0.1, at: start + .milliseconds(1600)) == .listening)
        #expect(speech.hear(0.1, at: start + .milliseconds(2800)) == .listening)
        #expect(speech.hear(0.1, at: start + .milliseconds(2950)) == .done)
    }

    @Test func silenceOrAMonologueEndsTheRecording() {
        let start = ContinuousClock.now
        var quiet = WhisperSpeech()
        #expect(quiet.hear(0.1, at: start) == .listening)
        #expect(quiet.hear(0.2, at: start + .seconds(7)) == .listening)
        #expect(quiet.hear(0.2, at: start + .seconds(8)) == .nothingSaid)

        var talking = WhisperSpeech()
        #expect(talking.hear(0.8, at: start) == .listening)
        #expect(talking.hear(0.8, at: start + .seconds(59)) == .listening)
        #expect(talking.hear(0.8, at: start + .seconds(60)) == .done)
    }

    /// An unsigned test host has no keychain (errSecMissingEntitlement); a signed one checks the key.
    @Test(.enabled(if: keychainIsAvailable())) func theKeyIsKeptAndRemoved() {
        let saved = BrowserDictationKey.read()
        defer { BrowserDictationKey.write(saved) }
        let status = BrowserDictationKey.write("  sk-test-123  ")
        #expect(status == errSecSuccess)
        #expect(BrowserDictationKey.read() == "sk-test-123")
        BrowserDictationKey.write("sk-test-456")
        #expect(BrowserDictationKey.read() == "sk-test-456", "Saving again replaces the key")
        BrowserDictationKey.write("")
        #expect(BrowserDictationKey.read() == nil)
    }

    @Test func failuresReadShort() {
        let rejected = BrowserMobileDictation.shortReason(
            BrowserWhisperTranscriber.Failure.service(status: 401, message: "Incorrect API key provided"),
        )
        #expect(rejected == "OpenAI didn't accept the key")
        #expect(BrowserMobileDictation.shortReason(URLError(.notConnectedToInternet)) == "Whisper couldn't hear that")
    }

    @Test func dictationUsesWhisperOnlyWithAKey() {
        let dictation = BrowserMobileDictation()
        dictation.whisperKey = { nil }
        var transcribers = 0
        dictation.makeWhisperTranscriber = { _ in
            transcribers += 1
            return BrowserWhisperTranscriber(apiKey: "unused")
        }
        // Without a recording there is nothing to send, with or without a key.
        dictation.finish()
        #expect(transcribers == 0)
        #expect(!dictation.isListening)
    }
}

private func keychainIsAvailable() -> Bool {
    let query: [String: Any] = [
        kSecClass as String: kSecClassGenericPassword,
        kSecAttrService as String: "OpenArc Tests",
        kSecAttrAccount as String: "probe",
        kSecValueData as String: Data("probe".utf8),
    ]
    SecItemDelete(query as CFDictionary)
    let status = SecItemAdd(query as CFDictionary, nil)
    SecItemDelete(query as CFDictionary)
    return status != errSecMissingEntitlement
}
