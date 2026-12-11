// BrowserWebKitFindStepTests.swift

import Testing

// MARK: - BrowserWebKitFindStepTests

struct BrowserWebKitFindStepTests {
    @Test func aNewQuerySelectsTheFirstMatchOrTheLastGoingBack() {
        #expect(BrowserWebKitFindStep.start(forward: true).ordinal(after: 2, count: 3) == 1)
        #expect(BrowserWebKitFindStep.start(forward: false).ordinal(after: 0, count: 3) == 3)
        #expect(BrowserWebKitFindStep.start(forward: false).ordinal(after: 0, count: 1) == 1)
    }

    @Test func nextAndPreviousWrapAround() {
        let next = BrowserWebKitFindStep.step(forward: true)
        let previous = BrowserWebKitFindStep.step(forward: false)
        #expect([1, 2, 3].map { next.ordinal(after: $0, count: 3) } == [2, 3, 1])
        #expect([1, 2, 3].map { previous.ordinal(after: $0, count: 3) } == [3, 1, 2])
        #expect(next.ordinal(after: 1, count: 1) == 1)
        #expect(previous.ordinal(after: 1, count: 1) == 1)
    }

    @Test func aStepFromNoMatchOrPastFewerMatchesStaysInTheCount() {
        #expect(BrowserWebKitFindStep.step(forward: true).ordinal(after: 0, count: 2) == 1)
        #expect(BrowserWebKitFindStep.step(forward: false).ordinal(after: 0, count: 2) == 2)
        #expect(BrowserWebKitFindStep.step(forward: true).ordinal(after: 5, count: 2) == 1)
        #expect(BrowserWebKitFindStep.step(forward: false).ordinal(after: 5, count: 2) == 2)
    }

    @Test func nothingIsSelectedWithoutMatches() {
        #expect(BrowserWebKitFindStep.start(forward: true).ordinal(after: 1, count: 0) == 0)
        #expect(BrowserWebKitFindStep.step(forward: false).ordinal(after: 1, count: 0) == 0)
    }
}
