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

// MARK: - CountingAnswers

/// Answers as `FakeAnswers` does and counts every question it is asked.
private final class CountingAnswers: BrowserInstantAnswerProviding, @unchecked Sendable {
    private(set) var questions = 0

    func localAnswer(for query: String) -> BrowserInstantAnswer? {
        questions += 1
        return FakeAnswers().localAnswer(for: query)
    }

    func networkAnswerKind(for query: String) -> BrowserInstantAnswer.Kind? {
        questions += 1
        return FakeAnswers().networkAnswerKind(for: query)
    }

    func answer(for query: String) -> BrowserInstantAnswer? {
        questions += 1
        return FakeAnswers().answer(for: query)
    }
}

@MainActor private func makeModel(
    remote: Bool = true,
    answers: Bool = true,
    provider: BrowserInstantAnswerProviding = FakeAnswers(),
    submitted: @escaping (String) -> Void = { _ in },
) -> BrowserCommandBarModel {
    BrowserCommandBarModel(
        suggestionProvider: EmptySuggestions(),
        suggestionDebounceNanoseconds: 0,
        remoteSuggestionsEnabledProvider: { remote },
        instantAnswersEnabledProvider: { answers },
        instantAnswerProvider: provider,
        instantAnswerDebounceNanoseconds: 0,
        submitHandler: submitted,
    )
}

@MainActor @Test func privateSearchDoesNotSendQueriesEvenWithProfileSuggestionsEnabled() async {
    for mode in [BrowserWindowMode.normal, .incognito] {
        let fixture = SidebarDragFixture(windowMode: mode)
        let owner = fixture.model
        let preferences = owner.userPreferencesStore
        preferences.searchEngine = .google
        preferences.searchEngineSuggestionsEnabled = true
        let profile = preferences.profileSettings(for: owner.activeProfileID)
        #expect(owner.canLoadRemoteSearchSuggestions(for: nil) == !owner.isIncognito)
        #expect(owner.canLoadRemoteSearchSuggestions(for: profile) == !owner.isIncognito)
        let model = makeModel(remote: owner.canLoadRemoteSearchSuggestions(for: profile))
        model.present()
        model.query = "12*(3+4)"
        #expect(model.instantAnswer?.title == "84")
        model.query = "weather in Paris"
        await model.waitForPendingInstantAnswer()
        #expect((model.instantAnswer != nil) == !owner.isIncognito)
        model.dismiss()
    }
}

@MainActor @Test func disablingRemoteSuggestionsDuringThePauseCancelsTheAnswerRequest() async {
    let fixture = SidebarDragFixture()
    let preferences = fixture.model.userPreferencesStore
    preferences.searchEngineSuggestionsEnabled = true
    let answers = CountingAnswers()
    let model = BrowserCommandBarModel(
        suggestionProvider: EmptySuggestions(),
        remoteSuggestionsEnabledProvider: { preferences.searchEngineSuggestionsEnabled },
        instantAnswerProvider: answers,
        instantAnswerDebounceNanoseconds: 0,
        submitHandler: { _ in },
    )
    model.present(initialQuery: "weather in Paris")
    let before = answers.questions
    #expect(before > 0)
    preferences.searchEngineSuggestionsEnabled = false
    await model.waitForPendingInstantAnswer()
    #expect(answers.questions == before)
    #expect(model.instantAnswer == nil)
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

@MainActor @Test func replacingAQueryClearsItsCardBeforeTheNextAnswerArrives() async {
    let model = makeModel()
    model.present()
    model.query = "weather in Paris"
    await model.waitForPendingInstantAnswer()
    #expect(model.instantAnswer?.subtitle == "weather in Paris")
    model.moveSelection(by: -1)
    #expect(model.isInstantAnswerSelected)
    model.query = "weather in Rome"
    #expect(model.instantAnswer == nil)
    #expect(!model.isInstantAnswerSelected)
    #expect(model.selectedSuggestionIndex == 0)
    await model.waitForPendingInstantAnswer()
    #expect(model.instantAnswer?.subtitle == "weather in Rome")
    model.query = "weather in Ro"
    #expect(model.instantAnswer == nil)
    model.dismiss()
    #expect(model.instantAnswer == nil)
}

@MainActor @Test func extendingAQueryKeepsTheCardUntilTheNewAnswerArrives() async {
    let model = makeModel()
    model.present()
    model.query = "weather in Par"
    await model.waitForPendingInstantAnswer()
    model.query = "weather in Paris"
    #expect(model.instantAnswer?.subtitle == "weather in Par")
    await model.waitForPendingInstantAnswer()
    #expect(model.instantAnswer?.subtitle == "weather in Paris")
}

@MainActor @Test func noFetchedAnswerWithoutSearchSuggestions() async {
    let model = makeModel(remote: false)
    model.present()
    model.query = "weather"
    await model.waitForPendingInstantAnswer()
    #expect(model.instantAnswer == nil)
}

@MainActor @Test func instantAnswersOffShowNoCardAndAskNothing() async {
    let provider = CountingAnswers()
    let model = makeModel(answers: false, provider: provider)
    model.present()
    for text in ["12*(3+4)", "10 km in miles", "weather in Paris"] {
        model.query = text
        await model.waitForPendingInstantAnswer()
        #expect(model.instantAnswer == nil)
    }
    #expect(provider.questions == 0)
    model.moveSelection(by: -1)
    #expect(!model.isInstantAnswerSelected)
}

@MainActor @Test func instantAnswersOnAnswerAsBefore() async {
    let provider = CountingAnswers()
    let model = makeModel(provider: provider)
    model.present()
    model.query = "12*(3+4)"
    #expect(model.instantAnswer?.title == "84")
    model.query = "weather in Paris"
    await model.waitForPendingInstantAnswer()
    #expect(model.instantAnswer?.subtitle == "weather in Paris")
    #expect(provider.questions > 0)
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

@MainActor @Test func upFromTheFirstRowChoosesTheAnswerAndDownComesBack() {
    let model = makeModel()
    model.present()
    model.query = "12*(3+4)"
    #expect(model.selectedSuggestionIndex == 0)
    #expect(!model.isInstantAnswerSelected)
    model.moveSelection(by: -1)
    #expect(model.isInstantAnswerSelected)
    #expect(model.selectedSuggestionIndex == nil)
    #expect(model.selectedSuggestion == nil)
    #expect(model.previewDisplayText == nil)
    // Up on the card stays there.
    model.moveSelection(by: -1)
    #expect(model.isInstantAnswerSelected)
    model.moveSelection(by: 1)
    #expect(!model.isInstantAnswerSelected)
    #expect(model.selectedSuggestionIndex == 0)
}

@MainActor @Test func upWithoutAnAnswerStaysOnTheFirstRow() {
    let model = makeModel()
    model.present()
    model.query = "plain words"
    model.moveSelection(by: -1)
    #expect(!model.isInstantAnswerSelected)
    #expect(model.selectedSuggestionIndex == 0)
}

@MainActor @Test func returnOnTheChosenAnswerOpensItsPage() async {
    var submitted = [String]()
    let model = makeModel { submitted.append($0) }
    model.present()
    model.query = "weather"
    await model.waitForPendingInstantAnswer()
    model.moveSelection(by: -1)
    #expect(model.isInstantAnswerSelected)
    model.submitSelectionInBackground()
    #expect(submitted.count == 1)
    #expect(submitted.first?.contains("weather") == true)
    #expect(!model.isPresented)
    #expect(!model.isInstantAnswerSelected)
}

@MainActor @Test func typingOrAGoneAnswerGivesTheSelectionBackToTheRows() {
    let model = makeModel()
    model.present()
    model.query = "12*(3+4)"
    model.moveSelection(by: -1)
    #expect(model.isInstantAnswerSelected)
    model.query = "12*(3+4)+1"
    #expect(!model.isInstantAnswerSelected)
    #expect(model.selectedSuggestionIndex == 0)
    model.moveSelection(by: -1)
    model.query = "12*(3+4) apples"
    #expect(model.instantAnswer == nil)
    #expect(!model.isInstantAnswerSelected)
    #expect(model.selectedSuggestionIndex == 0)
}

@MainActor @Test func choosingARowOrJumpingAGroupLeavesTheAnswer() {
    let model = makeModel()
    model.present()
    model.query = "12*(3+4)"
    model.moveSelection(by: -1)
    let first = model.suggestions[0].id
    model.selectSuggestion(id: first)
    #expect(!model.isInstantAnswerSelected)
    #expect(model.selectedSuggestionIndex == 0)
    model.moveSelection(by: -1)
    model.moveSelectionToGroup(forward: true)
    #expect(!model.isInstantAnswerSelected)
    #expect(model.selectedSuggestionIndex != nil)
    model.moveSelection(by: -1)
    model.dismiss()
    #expect(!model.isInstantAnswerSelected)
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
