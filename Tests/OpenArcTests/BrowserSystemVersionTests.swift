// BrowserSystemVersionTests.swift

import Foundation
import Testing

// MARK: - BrowserSystemVersionTests

struct BrowserSystemVersionTests {
    private let tahoe = OperatingSystemVersion(majorVersion: 26, minorVersion: 2, patchVersion: 0)

    @Test func anOlderVersionInTheEnvironmentWins() {
        let resolved = BrowserSystemVersion.resolved(actual: tahoe, override: "13.6")
        #expect(resolved.majorVersion == 13)
        #expect(resolved.minorVersion == 6)
        #expect(resolved.patchVersion == 0)
    }

    @Test func theEnvironmentNeverRaisesTheVersion() {
        let resolved = BrowserSystemVersion.resolved(actual: tahoe, override: "27.0")
        #expect(resolved.majorVersion == 26)
        #expect(resolved.minorVersion == 2)
    }

    @Test func aMalformedOverrideIsIgnored() {
        for text in ["", "abc", "13.x", "1.2.3.4", "-1", nil] {
            #expect(BrowserSystemVersion.resolved(actual: tahoe, override: text).majorVersion == 26)
        }
    }

    @Test func parsesVersions() throws {
        let full = try #require(BrowserSystemVersion.parse("14.4.1"))
        #expect((full.majorVersion, full.minorVersion, full.patchVersion) == (14, 4, 1))
        let major = try #require(BrowserSystemVersion.parse(" 13 "))
        #expect((major.majorVersion, major.minorVersion, major.patchVersion) == (13, 0, 0))
    }

    @Test func onlyTheLadybirdEditionNeedsMoreThanTheApp() {
        let ladybird = coreEditionMinimumSystemVersion(edition: BrowserEdition.ladybird.rawValue)
        #expect((ladybird.major, ladybird.minor) == (14, 4))
        for edition in [BrowserEdition.chrome, .full, .webkit] {
            let minimum = coreEditionMinimumSystemVersion(edition: edition.rawValue)
            #expect((minimum.major, minimum.minor) == (13, 0))
        }
    }

    @Test func aBinaryOfNoKnownSystemCanLoad() throws {
        let file = FileManager.default.temporaryDirectory.appendingPathComponent("openarc-not-a-binary-\(UUID())")
        try Data("text".utf8).write(to: file)
        defer { try? FileManager.default.removeItem(at: file) }
        #expect(BrowserSystemVersion.canLoad(binaryAt: file.path))
    }
}
