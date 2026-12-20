// BrowserGPUIFairPlay.swift

import AppKit

/// One Chromium main frame. The desktop library finds this host by its Objective-C name.
/// AVFoundation stays in the app, and only the player the page needs is created.
@MainActor @objc(OpenArcFairPlay) final class BrowserGPUIFairPlay: NSObject {
    @objc var muted = false {
        didSet {
            audio?.tabMuted = muted
            video?.tabMuted = muted
        }
    }

    @objc weak var pageView: NSView? {
        didSet { video?.pageView = pageView }
    }

    private var audio: BrowserFairPlayAudioBridge?
    private var video: BrowserProtectedVideoBridge?
    private let send: @MainActor (String) -> Void
    private let failure: @MainActor () -> Void

    @objc init(send: @escaping @MainActor (String) -> Void, failure: @escaping @MainActor () -> Void) {
        self.send = send
        self.failure = failure
        super.init()
    }

    @objc func receiveAudio(_ json: String) {
        if audio == nil {
            let player = BrowserFairPlayAudioBridge(send: send)
            player.failed = failure
            player.tabMuted = muted
            audio = player
        }
        audio?.receive(json)
    }

    @objc func receiveVideo(_ json: String, data: Data?) {
        if video == nil {
            let player = BrowserProtectedVideoBridge(send: send)
            player.failed = failure
            player.tabMuted = muted
            player.pageView = pageView
            video = player
        }
        video?.receive(json, data: data)
    }

    @objc func stop() {
        audio?.close()
        video?.reset()
        audio = nil
        video = nil
    }
}
