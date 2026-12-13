// BrowserPluginPermissionsTests.swift

import Foundation
import Testing

struct BrowserPluginPermissionsTests {
    @Test func pluginRepliesCountTheNewlineAcrossReads() {
        var buffer = BrowserPluginHost.ReplyBuffer()
        var sizes = [Int]()
        func consume(_ bytes: [UInt8]) -> Bool {
            buffer.consume(bytes[...]) { sizes.append($0.count) }
        }
        let limit = BrowserPluginHost.ReplyBuffer.limit
        let prefix = Array(repeating: UInt8(32), count: limit - 1)
        #expect(consume(prefix))
        #expect(sizes.isEmpty)
        #expect(consume(Array("\n{}\n{".utf8)))
        #expect(consume(Array("}\n".utf8)))
        #expect(sizes == [limit - 1, 2, 2])
        #expect(consume(prefix))
        #expect(!consume(Array(" \n{}\n".utf8)))
        #expect(sizes == [limit - 1, 2, 2])
    }

    @Test func checksEveryProposedRedirectBeforeFollowingIt() throws {
        let manifest = try corePluginReadManifest(
            folderName: "sample",
            json: #"""
            {"manifest":1,"name":"sample","title":"Sample","version":"1","main":"main.js",
             "permissions":{"network":["api.example.test","*.cdn.example.test"]}}
            """#,
        )
        let policy = BrowserPluginRedirects(manifest: manifest)
        let start = try #require(URL(string: "https://api.example.test/index"))
        let image = try #require(URL(string: "https://img.cdn.example.test/picture"))
        let outside = try #require(URL(string: "https://other.example.test/data"))
        #expect(policy.permits(start))
        #expect(!policy.permits(nil))
        #expect(policy.redirect(URLRequest(url: image))?.url == image)
        #expect(!policy.refused)
        #expect(policy.redirect(URLRequest(url: outside)) == nil)
        #expect(policy.refused)
        #expect(policy.redirect(URLRequest(url: start)) == nil)
        #expect(BrowserPluginRedirects(manifest: manifest).redirect(URLRequest(url: start))?.url == start)
    }
}
