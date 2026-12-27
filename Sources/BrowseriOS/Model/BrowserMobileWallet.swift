// BrowserMobileWallet.swift

import PassKit
import UIKit
import ZIPFoundation

// MARK: - BrowserMobileWallet

/// Passes for Apple Wallet: a `.pkpass` file, or a `.pkpasses` archive of several.
@MainActor enum BrowserMobileWallet {
    // MARK: Internal

    /// What Wallet takes in one `.pkpasses` archive.
    nonisolated static let maximumBytes: Int64 = 150 * 1024 * 1024

    // MARK: Private

    private nonisolated static let types: Set = [
        "application/vnd.apple.pkpass", "application/vnd.apple.pkpasses", "application/vnd-com.apple.pkpass",
    ]
    private nonisolated static let endings: Set = ["pkpass", "pkpasses"]

    static var isAvailable: Bool { PKPassLibrary.isPassLibraryAvailable() && PKAddPassesViewController.canAddPasses() }

    nonisolated static func isPass(filename: String, mimeType: String? = nil) -> Bool {
        endings.contains((filename as NSString).pathExtension.lowercased())
            || mimeType.map { types.contains($0.lowercased()) } == true
    }

    /// Shows the system's alert with Add to Wallet, Review and Cancel; Review opens the passes over `controller`.
    /// False when the file holds no pass Wallet can read. The file is not needed once this returns.
    static func add(from file: URL, over controller: UIViewController) async -> Bool {
        let passes = await passFiles(in: file).compactMap { try? PKPass(data: $0) }
        guard !passes.isEmpty else { return false }
        Task { [weak controller] in
            guard await PKPassLibrary().addPasses(passes) == .shouldReviewPasses,
                  let review = PKAddPassesViewController(passes: passes), var presenter = controller else { return }
            while let presented = presenter.presentedViewController, !presented.isBeingDismissed {
                presenter = presented
            }
            presenter.present(review, animated: true)
        }
        return true
    }

    /// The bytes of each pass: those in the archive, or the file itself.
    nonisolated static func passFiles(in file: URL) async -> [Data] {
        await Task.detached(priority: .userInitiated) {
            guard let size = try? file.resourceValues(forKeys: [.fileSizeKey]).fileSize, size <= maximumBytes,
                  let archive = try? Archive(url: file, accessMode: .read, pathEncoding: nil) else { return [] }
            let passes = archive.filter { $0.type == .file && $0.path.lowercased().hasSuffix(".pkpass") }
            guard !passes.isEmpty else { return (try? [Data(contentsOf: file)]) ?? [] }
            guard passes.reduce(0, { $0 + Double($1.uncompressedSize) }) <= Double(maximumBytes) else { return [] }
            return passes.compactMap { entry in
                var data = Data()
                return (try? archive.extract(entry) { data.append($0) }) == nil ? nil : data
            }
        }.value
    }
}
