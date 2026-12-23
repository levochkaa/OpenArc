// BrowserMobileFavicons.swift

import ImageIO
import UIKit

/// Site icons for the phone's chrome, kept per host in memory and in Caches.
@MainActor final class BrowserMobileFavicons {
    // MARK: Internal

    static let shared = BrowserMobileFavicons()
    static let didChange = Notification.Name("BrowserMobileFaviconsDidChange")
    nonisolated static let pixelSize: CGFloat = 96

    // MARK: Private

    private var images = [String: UIImage]()
    private var imagesOnDark = [String: UIImage]()
    private var loading = Set<String>()
    /// Hosts waiting for their page's icon list.
    private var requests = Set<String>()
    /// Hosts whose page-declared icons all failed.
    private var attempted = Set<String>()
    /// Hosts where only the guessed `/favicon.ico` was tried; a loaded page
    /// may still declare a better one.
    private var guessed = Set<String>()
    private let directory: URL?
    private let session: URLSession

    init(
        directory: URL? = FileManager.default
            .urls(for: .cachesDirectory, in: .userDomainMask)
            .first?
            .appendingPathComponent("Favicons", isDirectory: true),
        // Its own session: the shared one would keep the sites' answers and
        // cookies on disk.
        session: URLSession = URLSession(configuration: .ephemeral),
    ) {
        self.directory = directory
        self.session = session
    }

    // MARK: Internal

    /// The host an icon belongs to: `www.` is the same site. Every icon shown asks
    /// for it, so it stays in Swift: a bridge call would take 0.9 µs instead of
    /// 0.4 µs. Ranking icons and judging them live in the Rust core (`favicons`,
    /// docs/rust-core.md).
    nonisolated static func host(forPage urlString: String?) -> String? {
        guard let urlString, let components = URLComponents(string: urlString),
              let scheme = components.scheme?.lowercased(), scheme == "http" || scheme == "https",
              var host = components.host?.lowercased(), !host.isEmpty else { return nil }
        if host.hasPrefix("www.") { host.removeFirst(4) }
        return host
    }

    /// Orders `[href, rel, sizes, type]` rows from the page: square icons near
    /// 64 px first, then touch icons, then the rest; SVG last since UIKit
    /// cannot draw it.
    nonisolated static func rankedIconURLs(_ rows: [[String]], pageURL: URL?) -> [URL] {
        coreFaviconRankedUrls(rows: rows, pageUrlString: pageURL?.absoluteString).compactMap(URL.init(string:))
    }

    /// Whether the opaque part of an icon is dark throughout, like a black
    /// logo on a transparent background.
    nonisolated static func isTooDarkForDarkBackground(_ image: CGImage) -> Bool {
        samplePixels(image).map { coreFaviconIsTooDark(pixels: Data($0)) } ?? false
    }

    /// Whether nothing of an icon shows, like a canvas a page failed to draw on.
    nonisolated static func isBlank(_ image: CGImage) -> Bool {
        coreFaviconIsBlank(pixels: samplePixels(image).map { Data($0) })
    }

    // MARK: Private

    private nonisolated static func decode(_ data: Data) -> CGImage? {
        guard let source = CGImageSourceCreateWithData(
            data as CFData,
            [kCGImageSourceShouldCache: false] as CFDictionary,
        )
        else { return nil }
        // An .ico holds several sizes; the thumbnail call picks a large one and scales it.
        guard let image = CGImageSourceCreateThumbnailAtIndex(source, 0, [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: pixelSize,
        ] as CFDictionary), !isBlank(image) else { return nil }
        return image
    }

    /// The icon drawn at 16 by 16, premultiplied RGBA.
    private nonisolated static func samplePixels(_ image: CGImage) -> [UInt8]? {
        let side = 16
        var pixels = [UInt8](repeating: 0, count: side * side * 4)
        let drawn = pixels.withUnsafeMutableBytes { buffer -> Bool in
            guard let context = CGContext(
                data: buffer.baseAddress, width: side, height: side, bitsPerComponent: 8, bytesPerRow: side * 4,
                space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue,
            ) else { return false }
            context.draw(image, in: CGRect(x: 0, y: 0, width: side, height: side))
            return true
        }
        return drawn ? pixels : nil
    }

    private static func plated(_ image: UIImage) -> UIImage {
        let size = image.size
        let format = UIGraphicsImageRendererFormat()
        format.scale = image.scale
        return UIGraphicsImageRenderer(size: size, format: format).image { _ in
            UIColor(white: 0.92, alpha: 1).setFill()
            UIBezierPath(roundedRect: CGRect(origin: .zero, size: size), cornerRadius: size.width * 0.22).fill()
            image.draw(in: CGRect(origin: .zero, size: size).insetBy(dx: size.width * 0.14, dy: size.height * 0.14))
        }
    }

    func icon(forPage urlString: String?) -> UIImage? {
        guard let host = Self.host(forPage: urlString) else { return nil }
        if let image = images[host] { return image }
        guard let image = readFromDisk(host: host) else { return nil }
        store(image, host: host, persist: false)
        return image
    }

    /// The icon as it reads on the dark switcher and sheets: a mark too dark
    /// to see there sits on a light rounded plate.
    func iconOnDark(forPage urlString: String?) -> UIImage? {
        guard let host = Self.host(forPage: urlString), let image = icon(forPage: urlString) else { return nil }
        if let plated = imagesOnDark[host] { return plated }
        let result = image.cgImage.map(Self.isTooDarkForDarkBackground) == true ? Self.plated(image) : image
        imagesOnDark[host] = result
        return result
    }

    /// Whether an icon is worth asking for: `fromPage` means the page is
    /// loaded and can list its own icons.
    func needsIcon(forPage urlString: String?, fromPage: Bool) -> Bool {
        guard let host = Self.host(forPage: urlString) else { return false }
        return icon(forPage: urlString) == nil && !loading.contains(host) && !attempted.contains(host)
            && (fromPage || !guessed.contains(host))
    }

    /// Asks for the icons `tabs` lack. The selected tab's page lists its own
    /// icons once it has loaded; other tabs, which may have no page yet, get
    /// the site's /favicon.ico. A private tab's site is not saved among the icons.
    func requestIcons(for tabs: [BrowserMobileTab], in workspace: BrowserMobileWorkspace) {
        for tab in tabs where !tab.isPrivate {
            let fromPage = tab.id == workspace.selectedTabID
            if fromPage, tab.state.isLoading || tab.state.progress < 1 { continue }
            guard needsIcon(forPage: tab.urlString, fromPage: fromPage),
                  let host = Self.host(forPage: tab.urlString), requests.insert(host).inserted
            else { continue }
            let page = tab.urlString
            let finish: @MainActor ([URL]) -> Void = { [weak self] urls in
                guard let self, requests.remove(host) != nil else { return }
                let candidates = urls.isEmpty ? Self.rankedIconURLs([], pageURL: URL(string: page)) : urls
                load(forPage: page, candidates: candidates, fromPage: fromPage)
            }
            if fromPage {
                workspace.iconURLs(tabID: tab.id, completion: finish)
            } else {
                finish([])
            }
        }
    }

    /// Forgets every site's icon but those of `pages`, the ones still open,
    /// in memory and on disk.
    func clear(keepingPages pages: [String]) {
        let kept = Set(pages.compactMap(Self.host(forPage:)))
        images = images.filter { kept.contains($0.key) }
        imagesOnDark = imagesOnDark.filter { kept.contains($0.key) }
        // An icon still loading for another site is dropped as it arrives.
        loading.formIntersection(kept)
        requests.formIntersection(kept)
        attempted.formIntersection(kept)
        guessed.formIntersection(kept)
        if let directory {
            let names = Set(kept.map { fileURL(host: $0, directory: directory).lastPathComponent })
            for name in (try? FileManager.default.contentsOfDirectory(atPath: directory.path)) ?? []
                where !names.contains(name)
            {
                try? FileManager.default.removeItem(at: directory.appendingPathComponent(name))
            }
        }
        // Earlier versions loaded icons through the shared session, which kept
        // the sites' addresses and cookies.
        // Off the main thread: both wait for the system's network process.
        Task.detached(priority: .utility) {
            URLCache.shared.removeAllCachedResponses()
            HTTPCookieStorage.shared.removeCookies(since: .distantPast)
        }
        NotificationCenter.default.post(name: Self.didChange, object: self)
    }

    /// Tries `candidates` in order and keeps the first image that decodes.
    /// `fromPage` says the page listed them, rather than a guess.
    func load(forPage urlString: String, candidates: [URL], fromPage: Bool) {
        guard let host = Self.host(forPage: urlString), !candidates.isEmpty,
              images[host] == nil, loading.insert(host).inserted else { return }
        let session = session
        Task { [weak self] in
            var found: CGImage?
            for url in candidates {
                guard let (data, response) = try? await session.data(from: url),
                      (response as? HTTPURLResponse).map({ (200..<300).contains($0.statusCode) }) ?? true,
                      let image = Self.decode(data) else { continue }
                found = image
                break
            }
            guard let self, loading.remove(host) != nil else { return }
            if fromPage { attempted.insert(host) } else { guessed.insert(host) }
            guard let found else { return }
            store(UIImage(cgImage: found, scale: 3, orientation: .up), host: host, persist: true)
        }
    }

    private func store(_ image: UIImage, host: String, persist: Bool) {
        images[host] = image
        imagesOnDark[host] = nil
        if persist, let directory, let data = image.pngData() {
            try? FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            try? data.write(to: fileURL(host: host, directory: directory), options: .atomic)
        }
        NotificationCenter.default.post(name: Self.didChange, object: self, userInfo: ["host": host])
    }

    private func readFromDisk(host: String) -> UIImage? {
        guard let directory, let data = try? Data(contentsOf: fileURL(host: host, directory: directory)),
              let image = Self.decode(data) else { return nil }
        return UIImage(cgImage: image, scale: 3, orientation: .up)
    }

    private func fileURL(host: String, directory: URL) -> URL {
        let name = host.addingPercentEncoding(withAllowedCharacters: .alphanumerics.union(.init(charactersIn: ".-")))
            ?? host
        return directory.appendingPathComponent(name + ".png")
    }
}
