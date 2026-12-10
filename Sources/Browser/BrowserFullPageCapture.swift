// BrowserFullPageCapture.swift

import AppKit

// MARK: - BrowserFullPageCapture

/// Capture Full Page on a page that answers DevTools methods, as the Chrome engine's do: the page's layout, then
/// its whole content in one PNG, which goes on the pasteboard as CEF's pages put theirs.
@MainActor @objc final class BrowserFullPageCapture: NSObject {
    typealias DevTools = (
        _ method: String,
        _ params: String,
        _ completion: @escaping @MainActor (String?) -> Void,
    ) -> Void

    /// Asks the page for its layout, then for the picture; `completion` gets nil when either answer fails.
    @objc static func capture(
        devTools: @escaping DevTools,
        completion: @escaping @MainActor (Data?) -> Void,
    ) {
        devTools("Page.getLayoutMetrics", "{}") { metrics in
            // A page that reports no layout (Ladybird's) draws its whole content itself.
            guard let params = metrics.map({ coreCaptureFullPageScreenshotParams(layoutMetrics: $0) })
                ?? #"{"format":"png","fromSurface":true,"captureBeyondViewport":true}"#
            else {
                completion(nil)
                return
            }
            devTools("Page.captureScreenshot", params) { answer in
                completion(answer.flatMap(png(fromScreenshot:)))
            }
        }
    }

    /// The picture in a `Page.captureScreenshot` answer.
    nonisolated static func png(fromScreenshot answer: String) -> Data? {
        guard let object = try? JSONSerialization.jsonObject(with: Data(answer.utf8)) as? [String: Any],
              let base64 = object["data"] as? String,
              let png = Data(base64Encoded: base64), !png.isEmpty
        else { return nil }
        return png
    }

    /// Puts the picture on `pasteboard` and tells the window, which shows the capture's toast.
    @objc(copyPNG:toPasteboard:) static func copy(_ png: Data, to pasteboard: NSPasteboard) {
        pasteboard.clearContents()
        pasteboard.setData(png, forType: .png)
        NotificationCenter.default.post(name: BrowserCaptureToastView.didCopyNotification, object: png)
    }
}
