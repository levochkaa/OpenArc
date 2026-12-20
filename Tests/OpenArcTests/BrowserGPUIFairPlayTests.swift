// BrowserGPUIFairPlayTests.swift

import AppKit
import Testing

@MainActor struct BrowserGPUIFairPlayTests {
    @Test func shellFindsTheNativeHostAndReceivesPlayerErrors() throws {
        let type = try #require(NSClassFromString("OpenArcFairPlay") as? BrowserGPUIFairPlay.Type)
        #expect(type.instancesRespond(to: NSSelectorFromString("initWithSend:failure:")))
        #expect(type.instancesRespond(to: NSSelectorFromString("receiveAudio:")))
        #expect(type.instancesRespond(to: NSSelectorFromString("receiveVideo:data:")))
        var events = [String]()
        var failures = 0
        let host = BrowserGPUIFairPlay(send: { events.append($0) }, failure: { failures += 1 })
        defer { host.stop() }
        host.muted = true
        host.receiveAudio(#"{"op":"load","generation":1,"part":0,"parts":1,"playlist":""}"#)
        #expect(failures == 1)
        #expect(events.contains { $0.contains(#""event":"failed""#) })
        host.stop()
        host.receiveVideo(
            #"{"op":"keyRequest","session":1,"keys":1,"keySystem":"com.apple.fps","type":"sinf","data":"AA=="}"#,
            data: nil,
        )
        #expect(failures == 2)
        #expect(events.contains { $0.contains(#""event":"keys""#) && $0.contains(#""ok":false"#) })
    }
}
