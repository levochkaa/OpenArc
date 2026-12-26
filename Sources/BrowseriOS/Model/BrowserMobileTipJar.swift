// BrowserMobileTipJar.swift

import StoreKit
import UIKit

// MARK: - BrowserMobileTip

/// A one-time tip as the store sells it, at a price in the person's currency.
struct BrowserMobileTip: Equatable {
    /// Play Billing sells the same product IDs on Android.
    enum Size: String, CaseIterable {
        case small
        case medium
        case large
        case huge

        var productID: String { "openarc.tip." + rawValue }

        /// The store has a name too, but in the system's language and not the one chosen for the app.
        var name: String {
            switch self {
            case .small: String(mobile: "Small Tip")
            case .medium: String(mobile: "Medium Tip")
            case .large: String(mobile: "Large Tip")
            case .huge: String(mobile: "Huge Tip")
            }
        }
    }

    let size: Size
    let price: String
}

// MARK: - BrowserMobileTipOutcome

enum BrowserMobileTipOutcome {
    case paid
    /// A parent or a bank has to approve it first.
    case pending
    case cancelled
}

// MARK: - BrowserMobileTipSelling

@MainActor protocol BrowserMobileTipSelling: AnyObject {
    /// Cheapest first. Empty when the store sells none here.
    func tips() async throws -> [BrowserMobileTip]
    func buy(_ tip: BrowserMobileTip, in scene: UIWindowScene?) async throws -> BrowserMobileTipOutcome
}

// MARK: - BrowserMobileTipJar

/// One-time tips to the developer, sold as consumables. A tip unlocks nothing, so the app keeps no record of it.
@MainActor final class BrowserMobileTipJar: BrowserMobileTipSelling {
    static let shared = BrowserMobileTipJar()

    /// False where Screen Time or a device profile forbids purchases.
    static var isAvailable: Bool { AppStore.canMakePayments }

    private var products = [BrowserMobileTip.Size: Product]()
    private var updates: Task<Void, Never>?

    /// Finishes tips paid outside the tip page: approved later, or cut off by the app's end.
    /// The store sends an unfinished one again at every launch.
    func start() {
        guard updates == nil else { return }
        updates = Task.detached(priority: .utility) {
            for await update in Transaction.updates {
                guard case .verified(let transaction) = update,
                      BrowserMobileTip.Size.allCases.map(\.productID).contains(transaction.productID) else { continue }
                await transaction.finish()
            }
        }
    }

    func tips() async throws -> [BrowserMobileTip] {
        let sizes = BrowserMobileTip.Size.allCases
        for product in try await Product.products(for: sizes.map(\.productID)) {
            guard let size = sizes.first(where: { $0.productID == product.id }) else { continue }
            products[size] = product
        }
        return sizes.compactMap { size in
            products[size].map { BrowserMobileTip(size: size, price: $0.displayPrice) }
        }
    }

    func buy(_ tip: BrowserMobileTip, in scene: UIWindowScene?) async throws -> BrowserMobileTipOutcome {
        guard let product = products[tip.size] else { throw StoreKitError.notAvailableInStorefront }
        let result: Product.PurchaseResult =
            if #available(iOS 17,*), let scene {
                try await product.purchase(confirmIn: scene)
            } else {
                try await product.purchase()
            }
        switch result {
        case .success(.verified(let transaction)):
            await transaction.finish()
            return .paid
        case .success(.unverified(_, let error)): throw error
        case .pending: return .pending
        case .userCancelled: return .cancelled
        @unknown default: return .cancelled
        }
    }
}
