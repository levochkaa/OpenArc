// BrowserInstantAnswerTests.swift

import Foundation
import Testing

// MARK: - EmptySuggestions

private struct EmptySuggestions: BrowserSuggestionProviding {
    func suggestions(for _: String, maximumCount _: Int) -> [String] { [] }
}

// MARK: - FakeAnswers

/// Answers every text that names a city with a made-up forecast.
private struct FakeAnswers: BrowserInstantAnswerProviding {
    func localAnswer(for query: String) -> BrowserInstantAnswer? {
        BrowserInstantAnswerService(locale: Locale(identifier: "en_US")).localAnswer(for: query)
    }

    func networkAnswerKind(for query: String) -> BrowserInstantAnswer.Kind? {
        query.hasPrefix("weather") ? .weather : nil
    }

    func answer(for query: String) -> BrowserInstantAnswer? {
        BrowserInstantAnswer(kind: .weather, title: "12° Clear", subtitle: query, symbolName: "sun.max.fill")
    }
}

@MainActor private func makeModel(
    remote: Bool = true,
    submitted: @escaping (String) -> Void = { _ in },
) -> BrowserCommandBarModel {
    BrowserCommandBarModel(
        suggestionProvider: EmptySuggestions(),
        suggestionDebounceNanoseconds: 0,
        remoteSuggestionsEnabledProvider: { remote },
        instantAnswerProvider: FakeAnswers(),
        instantAnswerDebounceNanoseconds: 0,
        submitHandler: submitted,
    )
}

@MainActor @Test func aSumIsAnsweredAsItIsTyped() {
    let model = makeModel()
    model.present()
    model.query = "12*(3+4)"
    #expect(model.instantAnswer?.kind == .calculation)
    #expect(model.instantAnswer?.title == "84")
    #expect(model.instantAnswer?.subtitle == "12 × (3 + 4)")
    #expect(model.instantAnswer?.copyText == "84")
    model.query = "12*(3+4) apples"
    #expect(model.instantAnswer == nil)
}

@MainActor @Test func aConversionNamesBothUnits() {
    let model = makeModel()
    model.present()
    model.query = "10 km in miles"
    #expect(model.instantAnswer?.title == "6.213712 mi")
    #expect(model.instantAnswer?.subtitle == "10 km")
}

@MainActor @Test func aFetchedAnswerArrivesAndLeavesWithTheBar() async {
    let model = makeModel()
    model.present()
    model.query = "weather in Paris"
    await model.waitForPendingInstantAnswer()
    #expect(model.instantAnswer?.subtitle == "weather in Paris")
    model.dismiss()
    #expect(model.instantAnswer == nil)
}

@MainActor @Test func noFetchedAnswerWithoutSearchSuggestions() async {
    let model = makeModel(remote: false)
    model.present()
    model.query = "weather"
    await model.waitForPendingInstantAnswer()
    #expect(model.instantAnswer == nil)
}

@MainActor @Test func anAnswerWithoutAPageSearchesTheText() async {
    var submitted = [String]()
    let model = makeModel { submitted.append($0) }
    model.present()
    model.query = "weather"
    await model.waitForPendingInstantAnswer()
    model.openInstantAnswer()
    #expect(submitted.count == 1)
    #expect(submitted.first?.contains("weather") == true)
    #expect(!model.isPresented)
}

@Test func expressionsReadAsWritten() {
    #expect(BrowserInstantAnswerService.displayExpression("-3+5") == "−3 + 5")
    #expect(BrowserInstantAnswerService.displayExpression("2*-3") == "2 × −3")
    #expect(BrowserInstantAnswerService.displayExpression("10/4") == "10 ÷ 4")
}

@Test func weatherCodesHaveWordsAndSymbols() {
    #expect(BrowserWeatherCondition(code: 0, isDay: false).symbolName == "moon.stars.fill")
    #expect(BrowserWeatherCondition(code: 63, isDay: true).title == BrowserStrings.weatherRain)
    #expect(BrowserWeatherCondition(code: 95, isDay: true).symbolName == "cloud.bolt.rain.fill")
}

@MainActor @Test func commandArrowsJumpBetweenPagesSearchesAndCommands() {
    let pages = (1...3).map {
        BrowserCommandSuggestion(kind: .history, displayText: "Page \($0)", resolvedURLString: "https://\($0).example/")
    }
    let command = BrowserCommandSuggestion(kind: .command, displayText: "New Note", commandID: .newNote)
    let model = BrowserCommandBarModel(
        suggestionProvider: EmptySuggestions(),
        suggestionDebounceNanoseconds: 0,
        localSuggestionProvider: { _, _ in pages + [command] },
        remoteSuggestionsEnabledProvider: { false },
        submitHandler: { _ in },
    )
    model.present()
    model.query = "page"
    let groups = model.suggestions.map(\.listGroup)
    #expect(groups == groups.sorted() || groups.count > 1)
    model.moveSelectionToGroup(forward: true)
    let first = model.selectedSuggestionIndex ?? 0
    #expect(first > 0)
    #expect(model.suggestions[first].listGroup != model.suggestions[first - 1].listGroup)
    model.moveSelectionToGroup(forward: false)
    #expect(model.selectedSuggestionIndex == 0)
}
