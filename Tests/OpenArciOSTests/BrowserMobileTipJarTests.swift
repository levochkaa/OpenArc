// BrowserMobileTipJarTests.swift

import StoreKit
import StoreKitTest
import Testing
import UIKit

// MARK: - BundleToken

private final class BundleToken {}

/// The page and the store it buys from share the app's windows and the simulator's one test store.
extension BrowserMobileUITests {
    @Test func theStoreSellsEachTipAndLeavesNoPurchaseUnfinished() async throws {
        let session = try testStore()
        defer { session.clearTransactions() }
        let jar = BrowserMobileTipJar()

        let tips = try await jar.tips()
        #expect(tips.map(\.size) == [.small, .medium, .large, .huge])
        #expect(tips.map(\.price) == ["$2.99", "$4.99", "$9.99", "$24.99"])

        // A consumable: the same tip can be given again.
        for _ in 0..<2 {
            #expect(try await jar.buy(tips[0], in: nil) == .paid)
        }
        for await transaction in Transaction.unfinished {
            Issue.record("Unfinished: \(transaction)")
        }
        #expect(session.allTransactions().count == 2)
    }

    @Test func aTipThatNeedsApprovalIsPending() async throws {
        let session = try testStore()
        defer { session.clearTransactions() }
        session.askToBuyEnabled = true
        let jar = BrowserMobileTipJar()
        let tip = try #require(try await jar.tips().first)
        #expect(try await jar.buy(tip, in: nil) == .pending)
    }

    @Test func theTipPageListsTipsAndThanksForOne() async throws {
        let store = FakeTipStore()
        let page = BrowserMobileTipJarViewController(store: store)
        let window = try show(page)
        defer { window.isHidden = true }

        try await wait { page.tableView.numberOfRows(inSection: 0) == 2 }
        #expect(texts(of: page) == ["Small Tip $3", "Large Tip $10"])

        await page.buy(store.sold[1])
        #expect(store.bought == [.large])
        #expect((page.presentedViewController as? UIAlertController)?.title == "Thank you for supporting OpenArc!")
        #expect(texts(of: page) == ["Small Tip $3", "Large Tip $10"])
    }

    @Test func aCancelledTipSaysNothingAndAFailedOneSaysWhy() async throws {
        let store = FakeTipStore()
        let page = BrowserMobileTipJarViewController(store: store)
        let window = try show(page)
        defer { window.isHidden = true }

        store.outcome = .success(.cancelled)
        await page.buy(store.sold[0])
        #expect(page.presentedViewController == nil)

        store.outcome = .failure(URLError(.notConnectedToInternet))
        await page.buy(store.sold[0])
        let alert = try #require(page.presentedViewController as? UIAlertController)
        #expect(alert.title == "The tip didn’t go through.")
        #expect(alert.message?.isEmpty == false)
    }

    @Test func aStoreWithoutTipsOffersAnotherTry() async throws {
        let store = FakeTipStore()
        let sold = store.sold
        store.sold = []
        let page = BrowserMobileTipJarViewController(store: store)
        let window = try show(page)
        defer { window.isHidden = true }

        try await wait { texts(of: page) == ["Try Again"] }
        store.sold = sold
        page.tableView(page.tableView, didSelectRowAt: IndexPath(row: 0, section: 0))
        try await wait { texts(of: page) == ["Small Tip $3", "Large Tip $10"] }
    }

    // MARK: - Support

    private func testStore() throws -> SKTestSession {
        let url = try #require(Bundle(for: BundleToken.self).url(forResource: "Tips", withExtension: "storekit"))
        let session = try SKTestSession(contentsOf: url)
        session.resetToDefaultState()
        session.disableDialogs = true
        session.clearTransactions()
        return session
    }

    private func show(_ page: UIViewController) throws -> UIWindow {
        let scene = try #require(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let window = UIWindow(windowScene: scene)
        window.rootViewController = UINavigationController(rootViewController: page)
        window.makeKeyAndVisible()
        window.layoutIfNeeded()
        return window
    }

    private func texts(of page: UITableViewController) -> [String] {
        (0..<page.tableView.numberOfRows(inSection: 0)).map { row in
            let cell = page.tableView(page.tableView, cellForRowAt: IndexPath(row: row, section: 0))
            let content = cell.contentConfiguration as? UIListContentConfiguration
            return [content?.text, content?.secondaryText].compactMap(\.self).joined(separator: " ")
        }
    }

    private func wait(for condition: () -> Bool) async throws {
        for _ in 0..<200 where !condition() {
            try await Task.sleep(for: .milliseconds(10))
        }
        try #require(condition())
    }
}

// MARK: - FakeTipStore

@MainActor private final class FakeTipStore: BrowserMobileTipSelling {
    var sold = [
        BrowserMobileTip(size: .small, price: "$3"),
        BrowserMobileTip(size: .large, price: "$10"),
    ]
    var outcome = Result<BrowserMobileTipOutcome, any Error>.success(.paid)
    var bought = [BrowserMobileTip.Size]()

    func tips() -> [BrowserMobileTip] { sold }

    func buy(_ tip: BrowserMobileTip, in _: UIWindowScene?) throws -> BrowserMobileTipOutcome {
        bought.append(tip.size)
        return try outcome.get()
    }
}
