// BrowserPrivateDownloadCloseTests.swift

import Testing

@MainActor struct BrowserPrivateDownloadCloseTests {
    @MainActor private final class Window {
        let downloads: BrowserDownloadsModel
        let guardState = BrowserPrivateDownloadClose()
        var events = [String]()
        var prompts = 0
        var last = true
        var prepared = true
        var response: (@MainActor (Bool) -> Void)?

        init(sharingWith peer: Window? = nil) {
            self.downloads = peer?.downloads.sharingHistory() ?? BrowserDownloadsModel()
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

    @Test func closingTheSourceKeepsOneTransferInTheSurvivingWindow() throws {
        let survivor = Window()
        do {
            let source = Window(sharingWith: survivor)
            source.last = false
            source.update("peek", .inProgress)
            source.close()
            #expect(source.events == ["prepare", "close"])
            #expect(source.prompts == 0)
        }
        #expect(survivor.downloads.items.map(\.id) == ["peek"])
        survivor.close()
        try survivor.answer(false)
        #expect(survivor.events.isEmpty)
        survivor.close()
        try survivor.answer(true)
        #expect(survivor.events == ["prepare", "cancel peek", "close"])
        #expect(Window().downloads.items.isEmpty)
    }

    @Test func lateCompletionWhileAskingOnlyUpdatesTheOriginalPrivateSession() throws {
        let survivor = Window()
        let report: ([String: Any]) -> Void
        do {
            let source = Window(sharingWith: survivor)
            source.update("chrome-7", .inProgress)
            report = source.downloads.privateDownloadHandler
        }
        survivor.close()
        var info: [String: Any] = [
            "id": "chrome-7", "fileName": "test", "url": "https://example.test/",
            "fullPath": "", "receivedBytes": Int64(2), "totalBytes": Int64(2),
            "currentSpeed": Int64(0), "state": "completed", "profilePath": "/synthetic/Default",
        ]
        report(info)
        #expect(survivor.downloads.hasActiveDownloads)
        info["profilePath"] = nil
        report(info)
        report(info)
        #expect(survivor.downloads.items.map(\.state) == [.completed])
        try survivor.answer(true)
        #expect(survivor.events == ["prepare", "close"])
        let next = Window()
        report(info)
        #expect(next.downloads.items.isEmpty)
    }

    @Test func aWindowOpenedDuringConfirmationInheritsOnlyThisSession() throws {
        let first = Window()
        first.update("peek", .inProgress)
        first.close()
        let next = Window(sharingWith: first)
        first.last = false
        try first.answer(true)
        #expect(first.events == ["prepare", "close"])
        #expect(next.downloads.hasActiveDownloads)
        next.update("peek", .completed)
        #expect(first.downloads.items.map(\.state) == [.completed])
        next.close()
        #expect(next.prompts == 0)
        #expect(next.events == ["prepare", "close"])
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
