// BrowserMobilePageTranslator.swift

import NaturalLanguage
import SwiftUI
import Translation
import UIKit

// MARK: - BrowserMobilePageTranslator

/// Translates the open page in place with the system's on-device
/// translation, into the app's language. The system asks to download a
/// language the first time it is needed.
@available(iOS 18,*) @MainActor final class BrowserMobilePageTranslator {
    // MARK: Internal

    enum Failure: Error, Equatable {
        /// The page is already in the language it would be translated into.
        case sameLanguage(String)
        case excluded
        case unsupported
    }

    // MARK: Private

    @Observable @MainActor fileprivate final class Model {
        struct Job {
            let texts: [String]
            let deliver: @MainActor @Sendable (_ start: Int, _ texts: [String]) -> Void
            let finish: @MainActor @Sendable (Error?) -> Void
        }

        var configuration: TranslationSession.Configuration?
        @ObservationIgnored var job: Job?

        func takeJob() -> Job? {
            defer { job = nil }
            return job
        }
    }

    /// The session lives only inside its task; this hands it to `run` there.
    private struct SessionBox: @unchecked Sendable {
        let session: TranslationSession
    }

    private struct HostView: View {
        let model: Model

        var body: some View {
            Color.clear
                .translationTask(model.configuration) { session in
                    await BrowserMobilePageTranslator.run(SessionBox(session: session), model: model)
                }
        }
    }

    static let targetKey = "BrowserMobileSettings.translationTarget"
    static let excludedKey = "BrowserMobileSettings.excludedLanguages"

    static let allowedKey = "BrowserMobileSettings.allowedLanguages"

    private let model = Model()
    private lazy var host = UIHostingController(rootView: HostView(model: model))

    var targetLanguage: Locale.Language { Self.target() }

    static func target(_ defaults: UserDefaults = .standard) -> Locale.Language {
        defaults.string(forKey: targetKey).map { Locale.Language(identifier: $0) } ?? Locale.current.language
    }

    static func excluded(_ defaults: UserDefaults = .standard) -> Set<String> {
        excluded(defaults, preferred: Locale.preferredLanguages)
    }

    static func excluded(_ defaults: UserDefaults, preferred: [String]) -> Set<String> {
        let automatic = Set(preferred.compactMap { Locale.Language(identifier: $0).languageCode?.identifier })
        let manual = Set(defaults.stringArray(forKey: excludedKey) ?? [])
        let allowed = Set(defaults.stringArray(forKey: allowedKey) ?? [])
        return manual.union(automatic.subtracting(allowed))
    }

    static func setExcluded(_ code: String, _ excluded: Bool, in defaults: UserDefaults) {
        var manual = Set(defaults.stringArray(forKey: excludedKey) ?? [])
        var allowed = Set(defaults.stringArray(forKey: allowedKey) ?? [])
        if excluded { manual.insert(code)
            allowed.remove(code)
        } else { manual.remove(code)
            allowed.insert(code)
        }
        defaults.set(Array(manual), forKey: excludedKey)
        defaults.set(Array(allowed), forKey: allowedKey)
    }

    /// The page's language: its text's, else what the document declares.
    static func sourceLanguage(of text: BrowserMobilePageText) -> Locale.Language? {
        var sample = ""
        for string in text.texts where !string.isEmpty {
            sample += string + "\n"
            if sample.count > 4000 { break }
        }
        let recognizer = NLLanguageRecognizer()
        recognizer.processString(sample)
        if let language = recognizer.dominantLanguage, language != .undetermined {
            return Locale.Language(identifier: language.rawValue)
        }
        let declared = text.language.trimmingCharacters(in: .whitespaces)
        return declared.isEmpty ? nil : Locale.Language(identifier: declared)
    }

    /// Translates the texts, handing each one to the job as soon as it is
    /// done: on-device models take up to a second a paragraph, so the page
    /// fills in from the top instead of all at once.
    private nonisolated static func run(_ box: SessionBox, model: Model) async {
        guard let job = await model.takeJob() else { return }
        do {
            try await box.session.prepareTranslation()
            let requests = job.texts.indices.compactMap { index -> TranslationSession.Request? in
                job.texts[index].isEmpty
                    ? nil
                    : TranslationSession.Request(sourceText: job.texts[index], clientIdentifier: String(index))
            }
            for try await response in box.session.translate(batch: requests) {
                guard let id = response.clientIdentifier, let index = Int(id) else { continue }
                await job.deliver(index, [response.targetText])
            }
            await job.finish(nil)
        } catch {
            await job.finish(error)
        }
    }

    /// Adds the invisible view that hosts translation sessions.
    func install(in parent: UIViewController) {
        guard host.parent == nil else { return }
        parent.addChild(host)
        host.view.frame = CGRect(x: 0, y: 0, width: 1, height: 1)
        host.view.isUserInteractionEnabled = false
        host.view.backgroundColor = .clear
        host.view.alpha = 0
        parent.view.insertSubview(host.view, at: 0)
        host.didMove(toParent: parent)
    }

    func translate(
        _ text: BrowserMobilePageText,
        deliver: @escaping @MainActor @Sendable (_ start: Int, _ texts: [String]) -> Void,
        finish: @escaping @MainActor @Sendable (Error?) -> Void,
    ) {
        let target = targetLanguage
        let source = Self.sourceLanguage(of: text)
        if let code = source?.languageCode?.identifier, Self.excluded().contains(code) {
            finish(Failure.excluded)
            return
        }
        if let source, source.languageCode == target.languageCode {
            let name = Locale.current.localizedString(forLanguageCode: target.languageCode?.identifier ?? "") ?? ""
            finish(Failure.sameLanguage(name))
            return
        }
        Task { @MainActor in
            if let source, await LanguageAvailability().status(from: source, to: target) == .unsupported {
                finish(Failure.unsupported)
                return
            }
            model.job = Model.Job(texts: text.texts, deliver: deliver, finish: finish)
            let configuration = TranslationSession.Configuration(source: source, target: target)
            if model.configuration?.source == configuration.source,
               model.configuration?.target == configuration.target
            {
                model.configuration?.invalidate()
            } else {
                model.configuration = configuration
            }
        }
    }
}
