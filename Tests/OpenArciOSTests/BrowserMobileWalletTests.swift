// BrowserMobileWalletTests.swift

import Foundation
import Testing
import UIKit
import ZIPFoundation

// MARK: - BrowserMobileWalletTests

@MainActor struct BrowserMobileWalletTests {
    @Test func aPassIsKnownByItsTypeOrItsName() {
        #expect(BrowserMobileWallet.isPass(filename: "Ticket.PKPASS"))
        #expect(BrowserMobileWallet.isPass(filename: "tickets.pkpasses", mimeType: "application/octet-stream"))
        #expect(BrowserMobileWallet.isPass(filename: "M9ESrPrs", mimeType: "application/vnd.apple.pkpass"))
        #expect(!BrowserMobileWallet.isPass(filename: "pkpass.zip", mimeType: "application/zip"))
        #expect(!BrowserMobileWallet.isPass(filename: "pkpass"))
    }

    @Test func anArchiveGivesEachPassAndAPassGivesItself() async throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent("Wallet-\(UUID())")
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: directory) }
        let bundle = directory.appendingPathComponent("tickets.pkpasses")
        try write(["a.pkpass": Data("first".utf8), "b.pkpass": Data("second".utf8), "note.txt": Data()], to: bundle)
        #expect(await Set(BrowserMobileWallet.passFiles(in: bundle)) == [Data("first".utf8), Data("second".utf8)])

        let pass = directory.appendingPathComponent("ticket.pkpass")
        try write(["pass.json": Data("{}".utf8)], to: pass)
        #expect(try await BrowserMobileWallet.passFiles(in: pass) == [Data(contentsOf: pass)])
        // Unsigned, so Wallet shows nothing and the file is asked about.
        #expect(await BrowserMobileWallet.add(from: pass, over: UIViewController()) == false)

        let broken = directory.appendingPathComponent("broken.pkpass")
        try Data("<html>".utf8).write(to: broken)
        #expect(await BrowserMobileWallet.passFiles(in: broken).isEmpty)
    }

    private func write(_ files: [String: Data], to url: URL) throws {
        let archive = try Archive(url: url, accessMode: .create, pathEncoding: nil)
        for (path, data) in files {
            try archive.addEntry(with: path, type: .file, uncompressedSize: Int64(data.count)) { position, size in
                data.subdata(in: Int(position)..<Int(position) + size)
            }
        }
    }
}
