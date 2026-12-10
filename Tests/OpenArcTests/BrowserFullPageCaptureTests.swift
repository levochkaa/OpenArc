// BrowserFullPageCaptureTests.swift

import AppKit
import Testing

// MARK: - BrowserFullPageCaptureTests

@MainActor struct BrowserFullPageCaptureTests {
    @Test func aChromePageIsCapturedWholeAtItsZoomOntoThePasteboard() throws {
        let png = Data([0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A])
        var calls = [(String, String)]()
        var captured: Data?
        BrowserFullPageCapture.capture(
            devTools: { method, params, completion in
                calls.append((method, params))
                switch method {
                case "Page.getLayoutMetrics":
                    completion(#"{"cssContentSize":{"width":640,"height":2400},"cssVisualViewport":{"zoom":1.5}}"#)
                default:
                    completion(#"{"data":"\#(png.base64EncodedString())"}"#)
                }
            },
            completion: { captured = $0 },
        )

        #expect(calls.map(\.0) == ["Page.getLayoutMetrics", "Page.captureScreenshot"])
        let params = try #require(
            JSONSerialization.jsonObject(with: Data(calls[1].1.utf8)) as? [String: Any],
        )
        let clip = try #require(params["clip"] as? [String: Any])
        #expect(clip["width"] as? Double == 960)
        #expect(clip["height"] as? Double == 3600)
        #expect(params["captureBeyondViewport"] as? Bool == true)
        #expect(captured == png)

        let pasteboard = NSPasteboard(name: .init("BrowserFullPageCaptureTests-\(UUID())"))
        defer { pasteboard.releaseGlobally() }
        BrowserFullPageCapture.copy(png, to: pasteboard)
        #expect(pasteboard.data(forType: .png) == png)
    }

    @Test func aPageWithoutLayoutOrPictureCopiesNothing() {
        var screenshots = 0
        var captured: Data? = Data([1])
        BrowserFullPageCapture.capture(
            devTools: { method, _, completion in
                if method == "Page.captureScreenshot" { screenshots += 1 }
                completion(nil)
            },
            completion: { captured = $0 },
        )
        #expect(screenshots == 0)
        #expect(captured == nil)
        #expect(BrowserFullPageCapture.png(fromScreenshot: #"{"data":""}"#) == nil)
    }
}
