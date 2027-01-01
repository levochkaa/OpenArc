// BrowserMobileTabPins.swift

import Foundation

// MARK: - BrowserMobileTabPins

/// The tabs pinned to the start of the tab switcher, in the order they were
/// pinned. Pins stay on this device: the server knows no such field of a
/// mobile tab. A private tab's pin is never saved.
@MainActor final class BrowserMobileTabPins {
    // MARK: Internal

    static let key = "mobile.pinnedTabs"

    var onChange: (() -> Void)?
    private(set) var ids: [String]

    // MARK: Private

    private let preferences: UserDefaults?
    private var privateIDs = Set<String>()

    init(preferences: UserDefaults?) {
        self.preferences = preferences
        self.ids = preferences?.stringArray(forKey: Self.key) ?? []
    }

    func contains(_ id: String) -> Bool { ids.contains(id) }

    func index(of id: String) -> Int? { ids.firstIndex(of: id) }

    /// Pins a tab after the others, or back where it was.
    func pin(_ id: String, isPrivate: Bool, at index: Int? = nil) {
        guard !contains(id) else { return }
        if isPrivate { privateIDs.insert(id) }
        ids.insert(id, at: min(max(index ?? ids.count, 0), ids.count))
        save()
        onChange?()
    }

    func unpin(_ id: String) {
        guard contains(id) else { return }
        forget([id])
        onChange?()
    }

    /// Puts a tab before another pinned one, or last, and pins it if it was not.
    func move(_ id: String, isPrivate: Bool, before other: String?) {
        let moved = (contains(id) ? ids : ids + [id]).moving(id, before: other)
        guard moved != ids else { return }
        if isPrivate { privateIDs.insert(id) }
        ids = moved
        save()
        onChange?()
    }

    /// Drops the pins of closed tabs without telling the windows, which hear
    /// of the closing itself.
    func forget(_ closed: Set<String>) {
        guard ids.contains(where: closed.contains) else { return }
        ids.removeAll(where: closed.contains)
        privateIDs.subtract(closed)
        save()
    }

    /// Drops the pins of tabs that are no longer among the saved ones.
    func keep(savedTabIDs: Set<String>) {
        forget(Set(ids).subtracting(savedTabIDs).subtracting(privateIDs))
    }

    private func save() {
        preferences?.set(ids.filter { !privateIDs.contains($0) }, forKey: Self.key)
    }
}

extension [String] {
    /// The same with `id` before `other`; last when that is nil or not here.
    func moving(_ id: String, before other: String?) -> [String] {
        guard contains(id), id != other else { return self }
        var moved = filter { $0 != id }
        moved.insert(id, at: other.flatMap(moved.firstIndex) ?? moved.count)
        return moved
    }
}
