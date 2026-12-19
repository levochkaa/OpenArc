// BrowserAreaCaptureTests.swift

import AppKit
import Testing

// MARK: - BrowserAreaCaptureTests

@Suite(.serialized)
@MainActor struct BrowserAreaCaptureTests {
    @Test func theElementAnswerReadsEitherEncoding() {
        let frame = CGRect(x: 0.1, y: 0.2, width: 0.3, height: 0.4)
        #expect(BrowserCaptureImaging.elementFrame(fromAnswer: "[0.1,0.2,0.3,0.4]") == frame)
        #expect(BrowserCaptureImaging.elementFrame(fromAnswer: "\"[0.1,0.2,0.3,0.4]\"") == frame)
        #expect(BrowserCaptureImaging.elementFrame(fromAnswer: "") == nil)
        #expect(BrowserCaptureImaging.elementFrame(fromAnswer: "[0,0,0,1]") == nil)
        #expect(BrowserCaptureImaging.elementFrameScript(at: CGPoint(x: 0.5, y: 0.25)).contains("(0.5, 0.25)"))
    }

    @Test func captureAsksTheWindowForAnOutlineThenTheEngineForThatPart() {
        let f = SidebarDragFixture(temporary: ["x"])
        f.model.selectTab(id: f.id("x"))
        f.driver.emitTabCreationState(id: f.id("x"), state: .ready)
        #expect(!f.model.canCaptureArea, "Only a window that can outline the page offers it")
        var outlines = 0
        f.model.onBeginAreaCapture = {
            outlines += 1
            return true
        }
        #expect(f.model.canCaptureArea && f.model.beginAreaCapture() && outlines == 1)
        let part = CGRect(x: 0.1, y: 0.2, width: 0.3, height: 0.4)
        #expect(f.model.captureArea(fraction: part))
        #expect(f.driver.regionCaptures == [part])
        #expect(!f.model.captureArea(fraction: .zero))
    }

    @Test func anOutlineFromTheMenuOpensTheCardWithThatPartAndTheGrayPage() throws {
        let f = SidebarDragFixture(temporary: ["x"])
        f.model.selectTab(id: f.id("x"))
        f.driver.emitTabCreationState(id: f.id("x"), state: .ready)
        let page = try #require(NSBitmapImageRep(
            bitmapDataPlanes: nil, pixelsWide: 200, pixelsHigh: 100, bitsPerSample: 8, samplesPerPixel: 4,
            hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0,
        )?.representation(using: .png, properties: [:]))
        f.driver.pagePicturePNG = page
        var requests = [BrowserCaptureRequest]()
        f.model.onPresentCapture = { requests.append($0) }
        let part = CGRect(x: 0.5, y: 0, width: 0.5, height: 0.5)

        #expect(f.model.captureAreaForCard(fraction: part, tabID: f.id("x")))

        let request = try #require(requests.first)
        #expect(request.placement == .outlined(part) && request.kind == .area && request.tabID == f.id("x"))
        #expect(request.pagePNG == page)
        let picture = try #require(BrowserCaptureImaging.cgImage(png: request.png))
        #expect(picture.width == 100 && picture.height == 50)
        #expect(f.driver.regionCaptures.isEmpty, "Nothing goes to the clipboard on its own")
        #expect(!f.model.captureAreaForCard(fraction: part, tabID: "other"))
    }

    @Test func captureImageFromThePageMenuOpensTheImageCentered() throws {
        let f = SidebarDragFixture(temporary: ["x"])
        f.model.selectTab(id: f.id("x"))
        f.driver.emitTabCreationState(id: f.id("x"), state: .ready)
        var requests = [BrowserCaptureRequest]()
        f.model.onPresentCapture = { requests.append($0) }
        let png = Data([0x89, 0x50, 0x4E, 0x47])

        f.model.handlePageContextCommand(.captureImage, argument: png.base64EncodedString())
        f.model.handlePageContextCommand(.captureImage, argument: "not base64")

        let request = try #require(requests.first)
        #expect(requests.count == 1)
        #expect(request.png == png && request.kind == .image && request.placement == .centered)
    }

    @Test func shiftCommandDragCopiesWhileTheMenuOpensTheCard() {
        let f = SidebarDragFixture(temporary: ["x"])
        f.model.selectTab(id: f.id("x"))
        f.driver.emitTabCreationState(id: f.id("x"), state: .ready)
        var copies = [Bool]()
        f.model.onBeginAreaCapture = { [weak model = f.model] in
            copies.append(model?.areaCaptureCopiesToClipboard ?? false)
            return true
        }
        #expect(f.model.beginAreaCapture())
        #expect(f.model.beginAreaCapture(copyingToClipboard: true))
        #expect(copies == [false, true])
        #expect(!f.model.areaCaptureCopiesToClipboard)
    }

    @Test func selectionFindActionsGoToThePageItself() async throws {
        let f = SidebarDragFixture(temporary: ["x"])
        f.model.selectTab(id: f.id("x"))
        f.driver.emitTabCreationState(id: f.id("x"), state: .ready)
        var changeCount = 1
        f.model.findPasteboardChangeCount = { changeCount }
        f.model.findPasteboardText = { "needle" }
        #expect(f.model.useSelectionForFind())
        #expect(f.driver.pageActions == [Selector(("copyToFindPboard:"))])
        try await Task.sleep(for: .milliseconds(300))
        #expect(!f.model.isFindBarPresented, "Without a new selection nothing is searched")
        changeCount = 2
        try await Task.sleep(for: .milliseconds(300))
        #expect(f.model.isFindBarPresented && f.model.findQuery == "needle", "A late answer still opens it")

        #expect(f.model.jumpToSelection())
        #expect(f.driver.pageActions.last == #selector(NSResponder.centerSelectionInVisibleArea(_:)))
        f.driver.pageActionResult = false
        #expect(!f.model.useSelectionForFind(), "No page view, no find")
    }
}
