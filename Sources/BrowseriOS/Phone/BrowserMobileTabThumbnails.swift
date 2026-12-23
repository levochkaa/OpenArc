// BrowserMobileTabThumbnails.swift

import UIKit

/// Last pictures of tabs for the switcher and the bar's tab stack. Memory holds
/// the recent ones; Caches keeps JPEGs so the switcher has pictures after a relaunch.
@MainActor final class BrowserMobileTabThumbnails {
    // MARK: Internal

    static let shared = BrowserMobileTabThumbnails()
    static let didChange = Notification.Name("BrowserMobileTabThumbnailsDidChange")

    // MARK: Private

    private let cache = NSCache<NSString, UIImage>()

    private let directory: URL?
    private var missing = Set<String>()
    /// Writes and removals in the order they were asked for, so a picture
    /// still being written cannot outlive its tab.
    private let disk = DispatchQueue(label: "BrowserMobileTabThumbnails", qos: .utility)

    init(
        directory: URL? = FileManager.default
            .urls(for: .cachesDirectory, in: .userDomainMask)
            .first?
            .appendingPathComponent("TabThumbnails", isDirectory: true),
    ) {
        self.directory = directory
        cache.totalCostLimit = 96 * 1024 * 1024
    }

    // MARK: Private

    private static func cost(_ image: UIImage) -> Int {
        Int(image.size.width * image.scale * image.size.height * image.scale * 4)
    }

    // MARK: Internal

    func image(for tabID: String) -> UIImage? {
        if let image = cache.object(forKey: tabID as NSString) { return image }
        guard !missing.contains(tabID), let url = fileURL(tabID),
              let data = try? Data(contentsOf: url), let image = UIImage(data: data, scale: 3)
        else {
            missing.insert(tabID)
            return nil
        }
        cache.setObject(image, forKey: tabID as NSString, cost: Self.cost(image))
        return image
    }

    /// Keeps the picture; `persist` also writes it to Caches, which a
    /// private tab's picture never is.
    func store(_ image: UIImage, for tabID: String, persist: Bool = true) {
        missing.remove(tabID)
        cache.setObject(image, forKey: tabID as NSString, cost: Self.cost(image))
        NotificationCenter.default.post(name: Self.didChange, object: self, userInfo: ["tabID": tabID])
        guard persist, let directory, let url = fileURL(tabID) else { return }
        disk.async {
            guard let data = image.jpegData(compressionQuality: 0.7) else { return }
            try? FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            try? data.write(to: url, options: .atomic)
        }
    }

    func remove(_ tabID: String) {
        cache.removeObject(forKey: tabID as NSString)
        missing.insert(tabID)
        guard let url = fileURL(tabID) else { return }
        disk.async { try? FileManager.default.removeItem(at: url) }
    }

    /// Deletes the saved pictures of every tab but these: closed ones the
    /// app did not get to clean up after.
    func removeSaved(except tabIDs: Set<String>) {
        guard let directory else { return }
        let kept = Set(tabIDs.compactMap { fileURL($0)?.lastPathComponent })
        disk.async {
            let files = (try? FileManager.default.contentsOfDirectory(atPath: directory.path)) ?? []
            for name in files where !kept.contains(name) {
                try? FileManager.default.removeItem(at: directory.appendingPathComponent(name))
            }
        }
    }

    /// Returns once the pictures asked for so far are written or deleted.
    func waitForDisk() async {
        await withCheckedContinuation { continuation in
            disk.async { continuation.resume() }
        }
    }

    /// Captures the tab's page as it draws now.
    func capture(_ tabID: String, workspace: BrowserMobileWorkspace, width: CGFloat) {
        workspace.snapshot(tabID: tabID, width: width) { [weak self, weak workspace] image in
            // The tab may have closed while WebKit drew the picture.
            guard let image, let tab = workspace?.tabs.first(where: { $0.id == tabID }) else { return }
            self?.store(image, for: tabID, persist: !tab.isPrivate)
        }
    }

    private func fileURL(_ tabID: String) -> URL? {
        guard let directory, let name = tabID.addingPercentEncoding(withAllowedCharacters: .alphanumerics) else {
            return nil
        }
        return directory.appendingPathComponent(name + ".jpg")
    }
}
