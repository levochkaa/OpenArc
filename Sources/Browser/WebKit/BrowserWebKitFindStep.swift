// BrowserWebKitFindStep.swift

// MARK: - BrowserWebKitFindStep

/// What a find on a WebKit page does, and so which match it selects: WebKit's own index drifts from the
/// selection (`BrowserWebKitPage.find` says how), so the page counts the steps itself.
enum BrowserWebKitFindStep: Equatable {
    /// A new query, or one whose previous match is gone: with no selection, WebKit selects the first match,
    /// or the last going back.
    case start(forward: Bool)
    /// The next or previous match after the one the last find selected, wrapping around.
    case step(forward: Bool)

    /// The selected match among `count`, counted from 1, after the one counted `previous` (0 for none).
    func ordinal(after previous: Int, count: Int) -> Int {
        guard count > 0 else { return 0 }
        switch self {
        case .start(let forward):
            return forward ? 1 : count
        case .step(forward: true):
            return (1..<count).contains(previous) ? previous + 1 : 1
        case .step(forward: false):
            return previous > 1 && previous <= count ? previous - 1 : count
        }
    }
}
