// BrowserPrivateDownloadCloseTests.swift

import Testing

@MainActor struct BrowserPrivateDownloadCloseTests {
    @MainActor private final class Window {
        let downloads = BrowserDownloadsModel()
        let guardState = BrowserPrivateDownloadClose()
        var events = [String]()
        var prompts = 0
        var last = true
        var prepared = true
        var response: (@MainActor (Bool) -> Void)?

        init() {
            downloads.onCancel = { [weak self] id in self?.events.append("cancel \(id)") }
        }

        func update(_ id: String, _ state: BrowserDownloadState) {
            downloads.apply(BrowserDownloadUpdate(
                id: id, fileName: id, urlString: "https://example.test/\(id)", fullPath: nil,
                receivedBytes: 1, totalBytes: 2, currentSpeedBytesPerSecond: 1, state: state,
            ))
        }

        func close() {
            if guardState.shouldClose(
                downloads: downloads,
                isLast: last,
                prepare: {
                    self.events.append("prepare")
                    return self.prepared
                },
                ask: {
                    self.prompts += 1
                    self.response = $0
                },
                retry: { [weak self] in self?.close() },
            ) {
                events.append("close")
            }
        }

        func answer(_ confirmed: Bool) throws {
            let respond = try #require(response)
            response = nil
            respond(confirmed)
        }
    }

    @Test func escapeKeepsTheWindowAndAllowsAnotherAttempt() throws {
        let window = Window()
        window.update("running", .inProgress)
        window.close()
        window.close()
        #expect(window.prompts == 1)
        #expect(window.events.isEmpty)
        try window.answer(false)
        #expect(window.events.isEmpty)
        window.close()
        #expect(window.prompts == 2)
        try window.answer(true)
        #expect(window.events == ["prepare", "cancel running", "close"])
    }

    @Test func completionWhileAskingCannotBypassCancel() throws {
        let window = Window()
        window.update("a", .inProgress)
        window.close()
        window.update("a", .completed)
        window.close()
        #expect(window.events.isEmpty)
        try window.answer(false)
        #expect(window.events.isEmpty)
        window.close()
        #expect(window.prompts == 1)
        #expect(window.events == ["prepare", "close"])
    }

    @Test func confirmationOnlyCancelsTransfersCoveredByTheQuestion() throws {
        let window = Window()
        window.update("a", .inProgress)
        window.close()
        window.update("a", .completed)
        window.update("b", .inProgress)
        try window.answer(true)
        #expect(window.events.isEmpty)
        #expect(window.prompts == 2)
        try window.answer(true)
        #expect(window.events == ["prepare", "cancel b", "close"])
    }

    @Test func aNewIncognitoWindowKeepsTheTransferAlive() throws {
        let window = Window()
        window.update("a", .inProgress)
        window.close()
        window.last = false
        try window.answer(true)
        #expect(window.events == ["prepare", "close"])
    }

    @Test func failedPreflightDoesNotCancelOrLeaveApprovalBehind() throws {
        let window = Window()
        window.update("a", .inProgress)
        window.prepared = false
        window.close()
        try window.answer(true)
        #expect(window.events == ["prepare"])
        window.close()
        #expect(window.prompts == 2)
    }
}
