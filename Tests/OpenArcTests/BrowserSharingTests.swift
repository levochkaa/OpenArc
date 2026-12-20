// BrowserSharingTests.swift

import AppKit
import Testing

// MARK: - FakeShareTransport

private final class FakeShareTransport: BrowserShareTransport, @unchecked Sendable {
    var published = [BrowserShareRequest]()
    var listed = [BrowserSharedLink]()
    var deleted = [String]()
    var content: BrowserSharedContent?
    var publishError: BrowserShareError?
    var deleteError: BrowserShareError?

    func publishShare(_ request: BrowserShareRequest, authSession _: BrowserAuthSession) throws
        -> BrowserSharedLink
    {
        if let publishError { throw publishError }
        published.append(request)
        let (sourceID, title): (String, String) =
            switch request {
            case .folder(let collection),
                 .space(let collection): (collection.sourceID, collection.title)
            case .quote(let quote): (quote.urlString, quote.title ?? "")
            case .document(let document): (document.sourceID, document.title)
            }
        return link(
            id: "Link\(String(format: "%06d", sourceID.count))",
            kind: request.kind,
            sourceID: sourceID,
            title: title,
        )
    }

    func listShares(authSession _: BrowserAuthSession) -> [BrowserSharedLink] { listed }

    func deleteShare(id: String, authSession _: BrowserAuthSession) throws {
        if let deleteError { throw deleteError }
        deleted.append(id)
    }

    func readShare(id _: String) throws -> BrowserSharedContent {
        guard let content else { throw BrowserShareError.notFound }
        return content
    }

    func link(id: String, kind: BrowserShareKind = .space, sourceID: String = "s", title: String = "Space")
        -> BrowserSharedLink
    {
        BrowserSharedLink(
            id: id,
            kind: kind,
            url: URL(string: "https://openarcbrowser.app/\(kind == .quote ? "q" : "s")/\(id)")!,
            sourceID: sourceID,
            title: title,
            excerpt: nil,
            itemCount: 1,
            createdAt: Date(timeIntervalSince1970: 0),
            updatedAt: Date(timeIntervalSince1970: 0),
        )
    }
}

// MARK: - BrowserSharingTests

@Suite(.serialized)
@MainActor struct BrowserSharingTests {
    private static let png = Data([0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3])

    @Test func shareLinksNameOneIdentifier() throws {
        let url = try #require(BrowserShareLink.url(id: "AbCdEfGh12"))
        #expect(url.absoluteString == "openarc://share/AbCdEfGh12")
        #expect(BrowserShareLink.id(from: url) == "AbCdEfGh12")
        #expect(try BrowserShareLink.id(from: #require(URL(string: "OPENARC://Share/AbCdEfGh12"))) == "AbCdEfGh12")
        #expect(try BrowserShareLink.id(from: #require(URL(string: "openarc://settings/AbCdEfGh12"))) == nil)
        #expect(try BrowserShareLink.id(from: #require(URL(string: "openarc://share/AbCdEfGh12/more"))) == nil)
        #expect(try BrowserShareLink.id(from: #require(URL(string: "openarc://share/short"))) == nil)
        #expect(try BrowserShareLink.id(from: #require(URL(string: "https://share/AbCdEfGh12"))) == nil)
        #expect(BrowserShareLink.url(id: "../../etc") == nil)
        let dataURL = BrowserShareLink.dataURL(png: Self.png)
        #expect(dataURL.hasPrefix("data:image/png;base64,"))
        #expect(BrowserShareLink.png(dataURL: dataURL) == Self.png)
        #expect(BrowserShareLink.png(dataURL: "data:image/svg+xml,<svg/>") == nil)
    }
}
