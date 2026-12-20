// BrowserCommandBarAnswer.swift

import Foundation

// MARK: - BrowserCommandBarAnswer

/// Apple Intelligence's answer to a question about the page.
struct BrowserCommandBarAnswer: Equatable {
    let question: String
    var text = ""
    var isFinished = false
    /// Why there is no answer, in place of one.
    var error: String?

    static func message(for error: Error) -> String {
        switch error as? BrowserIntelligenceError {
        case .unavailable(let availability)?: availability.message ?? BrowserStrings.maxAnswerFailed
        case .refused?: BrowserStrings.maxAnswerRefused
        default: BrowserStrings.maxAnswerFailed
        }
    }
}
