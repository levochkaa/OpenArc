// BrowserMobileTabThumbnails.swift

import UIKit

/// Last pictures of tabs for the switcher and the bar's tab stack. Memory holds
/// the recent ones; Caches keeps JPEGs so the switcher has pictures after a relaunch.
/// JPEGs of private tabs stay in memory.
@MainActor final class BrowserMobileTabThumbnails {
    // MARK: Private

    /// A private tab's picture, which must not reach the disk.
    private enum PrivatePicture {
        case encoding(UIImage)
        case encoded(Data)
    }

    // MARK: Internal

    static let shared = BrowserMobileTabThumbnails()
    static let didChange = Notification.Name("BrowserMobileTabThumbnailsDidChange")

    /// Whether the bar was dark over each tab's page. A picture does not tell: a photo may have been under the bar.
    private static let barTonesKey = "BrowserMobileBarTones"

    // MARK: Private

    private let cache = NSCache<NSString, UIImage>()

    private let defaults: UserDefaults
    private lazy var barTones = defaults.dictionary(forKey: Self.barTonesKey) as? [String: Bool] ?? [:]
    private var privateBarTones = [String: Bool]()

    private let directory: URL?
    private var missing = Set<String>()
    private var privatePictures = [String: PrivatePicture]()
    /// Writes and removals in the order they were asked for, so a picture
    /// still being written cannot outlive its tab.
    private let disk = DispatchQueue(label: "BrowserMobileTabThumbnails", qos: .utility)

    init(
        directory: URL? = FileManager.default
            .urls(for: .cachesDirectory, in: .userDomainMask)
            .first?
            .appendingPathComponent("TabThumbnails", isDirectory: true),
        cacheLimit: Int = 96 * 1024 * 1024,
        defaults: UserDefaults = .standard,
    ) {
        self.defaults = defaults
        self.directory = directory
        cache.totalCostLimit = cacheLimit
    }

    private static func cost(_ image: UIImage) -> Int {
        Int(image.size.width * image.scale * image.size.height * image.scale * 4)
    }

    // MARK: Internal

    func image(for tabID: String) -> UIImage? {
        if let image = cache.object(forKey: tabID as NSString) { return image }
        if case .encoding(let image) = privatePictures[tabID] { return image }
        guard !missing.contains(tabID), let data = savedData(tabID), let image = UIImage(data: data, scale: 3)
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
        privatePictures[tabID] = persist ? nil : .encoding(image)
        NotificationCenter.default.post(name: Self.didChange, object: self, userInfo: ["tabID": tabID])
        if !persist { return encode(image, for: tabID) }
        guard let directory, let url = fileURL(tabID) else { return }
        disk.async {
            guard let data = image.jpegData(compressionQuality: 0.7) else { return }
            try? FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            try? data.write(to: url, options: .atomic)
        }
    }

    /// Whether the bar was dark over the tab's page when it last showed.
    func wasBarDark(_ tabID: String) -> Bool? { privateBarTones[tabID] ?? barTones[tabID] }

    /// As a picture, a private tab's stays in memory.
    func keepBarTone(_ isDark: Bool, for tabID: String, persist: Bool) {
        guard wasBarDark(tabID) != isDark else { return }
        guard persist else { return privateBarTones[tabID] = isDark }
        barTones[tabID] = isDark
        defaults.set(barTones, forKey: Self.barTonesKey)
    }

    func remove(_ tabID: String) {
        dropBarTones { $0 == tabID }
        cache.removeObject(forKey: tabID as NSString)
        privatePictures[tabID] = nil
        missing.insert(tabID)
        guard let url = fileURL(tabID) else { return }
        disk.async { try? FileManager.default.removeItem(at: url) }
    }

    /// Deletes the saved pictures of every tab but these: closed ones the
    /// app did not get to clean up after.
    func removeSaved(except tabIDs: Set<String>) {
        dropBarTones { !tabIDs.contains($0) && privateBarTones[$0] == nil }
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

    private func dropBarTones(where isGone: (String) -> Bool) {
        privateBarTones = privateBarTones.filter { !isGone($0.key) }
        guard barTones.keys.contains(where: isGone) else { return }
        barTones = barTones.filter { !isGone($0.key) }
        defaults.set(barTones, forKey: Self.barTonesKey)
    }

    private func savedData(_ tabID: String) -> Data? {
        if case .encoded(let data) = privatePictures[tabID] { return data }
        return fileURL(tabID).flatMap { try? Data(contentsOf: $0) }
    }

    private func encode(_ image: UIImage, for tabID: String) {
        disk.async { [weak self] in
            let data = image.jpegData(compressionQuality: 0.7)
            Task { @MainActor [weak self] in
                // The tab may have closed or drawn anew meanwhile.
                guard let self, let data, case .encoding(let current) = privatePictures[tabID],
                      current === image else { return }
                privatePictures[tabID] = .encoded(data)
            }
        }
    }

    private func fileURL(_ tabID: String) -> URL? {
        guard let directory, let name = tabID.addingPercentEncoding(withAllowedCharacters: .alphanumerics) else {
            return nil
        }
        return directory.appendingPathComponent(name + ".jpg")
    }
}
