// BrowserMobileOpenedFileLoader.swift

import Foundation
import WebKit

// MARK: - BrowserMobileOpenedFileLoader

/// Serves the files of `BrowserMobileOpenedFiles` to WebKit by their address.
@MainActor final class BrowserMobileOpenedFileLoader: NSObject, WKURLSchemeHandler {
    // MARK: Private

    private struct File {
        let data: Data
        let encoding: String?
    }

    private static let pieceSize = 1 << 20

    private let directory: URL
    private var running = [ObjectIdentifier: Task<Void, Never>]()

    init(directory: URL = BrowserMobileOpenedFiles.directory) { self.directory = directory }

    // MARK: Internal

    /// Text in UTF-8 says so nowhere, and WebKit would read it as Latin-1. Any other text is left to the page's own
    /// declaration.
    nonisolated static func textEncoding(of data: Data, contentType: String) -> String? {
        guard contentType.hasPrefix("text/"), data.contains(where: { $0 > 0x7F }),
              String(data: data, encoding: .utf8) != nil else { return nil }
        return "utf-8"
    }

    func webView(_: WKWebView, start task: any WKURLSchemeTask) {
        let request = task.request
        // Only the file's own tab reads it: not a page from the web, and not another file's page.
        guard let url = request.url, let file = BrowserMobileOpenedFiles.fileURL(for: url, in: directory),
              request.mainDocumentURL.map({ $0.scheme == url.scheme && $0.host == url.host }) ?? true
        else {
            task.didFailWithError(URLError(.fileDoesNotExist))
            return
        }
        let type = BrowserMobileOpenedFiles.contentType(of: file.lastPathComponent)
        let key = ObjectIdentifier(task)
        running[key] = Task { [weak self] in
            let read = await Task.detached(priority: .userInitiated) { () -> File? in
                guard let data = try? Data(contentsOf: file, options: .mappedIfSafe) else { return nil }
                return File(data: data, encoding: Self.textEncoding(of: data, contentType: type))
            }.value
            // WebKit raises an exception for a call to a task it stopped.
            guard !Task.isCancelled, let self else { return }
            running[key] = nil
            guard let read else {
                task.didFailWithError(URLError(.fileDoesNotExist))
                return
            }
            task.didReceive(URLResponse(
                url: url, mimeType: type, expectedContentLength: read.data.count, textEncodingName: read.encoding,
            ))
            for start in stride(from: 0, to: read.data.count, by: Self.pieceSize) {
                task.didReceive(read.data.subdata(in: start..<min(start + Self.pieceSize, read.data.count)))
            }
            task.didFinish()
        }
    }

    func webView(_: WKWebView, stop task: any WKURLSchemeTask) {
        running.removeValue(forKey: ObjectIdentifier(task))?.cancel()
    }
}
