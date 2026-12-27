// BrowserIntelligence.swift

import AppKit
import Combine
import FoundationModels

// MARK: - BrowserIntelligenceAvailability

/// Whether the Apple Intelligence model can answer on this Mac now.
enum BrowserIntelligenceAvailability: Equatable {
    case available
    /// Apple Intelligence is off in System Settings.
    case notEnabled
    /// The model is still downloading or getting ready.
    case notReady
    /// This Mac cannot run Apple Intelligence.
    case notEligible

    // MARK: Internal

    var isAvailable: Bool { self == .available }

    /// What Settings says under the Max features while they cannot run.
    var message: String? {
        switch self {
        case .available: nil
        case .notEnabled: BrowserStrings.maxUnavailableNotEnabled
        case .notReady: BrowserStrings.maxUnavailableNotReady
        case .notEligible: BrowserStrings.maxUnavailableNotEligible
        }
    }
}

// MARK: - BrowserIntelligenceError

enum BrowserIntelligenceError: Error, Equatable {
    case unavailable(BrowserIntelligenceAvailability)
    /// The model would not answer, for example on a guardrail.
    case refused
    case failed(String)
}

// MARK: - BrowserIntelligence

/// The on-device language model behind the Max features. Every request runs
/// in its own session on this Mac; nothing is sent anywhere.
@MainActor final class BrowserIntelligence: ObservableObject {
    // MARK: Internal

    static let shared = BrowserIntelligence()

    @Published private(set) var availability: BrowserIntelligenceAvailability

    // MARK: Private

    private var activationObserver: NSObjectProtocol?

    private init() {
        self.availability = Self.currentAvailability()
        self.activationObserver = NotificationCenter.default.addObserver(
            forName: NSApplication.didBecomeActiveNotification,
            object: nil,
            queue: .main,
        ) { _ in
            MainActor.assumeIsolated { BrowserIntelligence.shared.refreshAvailability() }
        }
    }

    /// Opens System Settings at Apple Intelligence & Siri.
    static func openSystemSettings() {
        let urls = [
            "x-apple.systempreferences:com.apple.Siri-Settings.extension",
            "x-apple.systempreferences:com.apple.preference.speech",
        ]
        for string in urls {
            if let url = URL(string: string), NSWorkspace.shared.open(url) {
                return
            }
        }
    }

    /// Before macOS 26 there is no Apple Intelligence model: this Mac cannot run Max (`BrowserSystemVersion`).
    nonisolated static func currentAvailability() -> BrowserIntelligenceAvailability {
        guard #available(macOS 26.0, *), BrowserSystemVersion.isAtLeast(26) else { return .notEligible }
        return switch SystemLanguageModel.default.availability {
        case .available:
            .available
        case .unavailable(.appleIntelligenceNotEnabled):
            .notEnabled
        case .unavailable(.modelNotReady):
            .notReady
        case .unavailable(.deviceNotEligible):
            .notEligible
        case .unavailable:
            .notEligible
        }
    }

    /// Throws `unavailable` before macOS 26, which has no model; then the typed requests can run.
    nonisolated static func requireModelSystem() throws {
        guard #available(macOS 26.0, *), BrowserSystemVersion.isAtLeast(26) else {
            throw BrowserIntelligenceError.unavailable(.notEligible)
        }
    }

    /// The model asked for a typed answer.
    @available(macOS 26.0, *) nonisolated static func respond<Answer: Generable & Sendable>(
        instructions: String,
        prompt: String,
        generating type: Answer.Type,
        temperature: Double? = nil,
        useCase: SystemLanguageModel.UseCase = .general,
    ) async throws -> Answer {
        let model = try availableModel(useCase: useCase)
        let session = LanguageModelSession(model: model, instructions: instructions)
        do {
            let response = try await session.respond(
                to: prompt,
                generating: type,
                options: GenerationOptions(temperature: temperature),
            )
            return response.content
        } catch {
            throw mapped(error)
        }
    }

    /// The model asked for plain text.
    nonisolated static func respond(
        instructions: String,
        prompt: String,
        temperature: Double? = nil,
    ) async throws -> String {
        guard #available(macOS 26.0, *) else { throw BrowserIntelligenceError.unavailable(.notEligible) }
        let model = try availableModel(useCase: .general)
        let session = LanguageModelSession(model: model, instructions: instructions)
        do {
            return try await session.respond(to: prompt, options: GenerationOptions(temperature: temperature)).content
        } catch {
            throw mapped(error)
        }
    }

    /// Plain text as the model writes it: each element is the whole answer so far. In some languages the model
    /// now and then repeats itself without end, so an answer stops at `maximumTokens`.
    nonisolated static func stream(
        instructions: String,
        prompt: String,
        maximumTokens: Int = 700,
    ) -> AsyncThrowingStream<String, Error> {
        AsyncThrowingStream { continuation in
            let task = Task {
                do {
                    guard #available(macOS 26.0, *) else {
                        throw BrowserIntelligenceError.unavailable(.notEligible)
                    }
                    let model = try availableModel(useCase: .general)
                    let session = LanguageModelSession(model: model, instructions: instructions)
                    let options = GenerationOptions(maximumResponseTokens: maximumTokens)
                    for try await partial in session.streamResponse(to: prompt, options: options) {
                        continuation.yield(partial.content)
                    }
                    continuation.finish()
                } catch {
                    continuation.finish(throwing: mapped(error))
                }
            }
            continuation.onTermination = { _ in task.cancel() }
        }
    }

    @available(macOS 26.0, *)
    private nonisolated static func availableModel(useCase: SystemLanguageModel.UseCase) throws
        -> SystemLanguageModel
    {
        let availability = currentAvailability()
        guard availability.isAvailable else {
            throw BrowserIntelligenceError.unavailable(availability)
        }
        return useCase == .general ? .default : SystemLanguageModel(useCase: useCase)
    }

    private nonisolated static func mapped(_ error: Error) -> Error {
        if error is BrowserIntelligenceError || error is CancellationError {
            return error
        }
        if #available(macOS 26.0, *), let generationError = error as? LanguageModelSession.GenerationError {
            switch generationError {
            case .guardrailViolation, .refusal:
                return BrowserIntelligenceError.refused
            case .assetsUnavailable:
                return BrowserIntelligenceError.unavailable(currentAvailability())
            default:
                return BrowserIntelligenceError.failed(generationError.localizedDescription)
            }
        }
        return BrowserIntelligenceError.failed(error.localizedDescription)
    }

    func refreshAvailability() {
        let current = Self.currentAvailability()
        if current != availability {
            availability = current
        }
    }
}
