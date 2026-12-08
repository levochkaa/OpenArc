// BrowserGPUIAuthentication.swift

import Foundation

// MARK: - BrowserGPUIAuthentication

/// Touch ID or the Mac's password for the GPUI shell's Settings, as the AppKit
/// interface asks it before a saved password is copied
/// (`BrowserCardAuthentication`). The shell's macOS layer
/// (`Desktop/openarc-native/shim/openarc_native_settings_mac.m`) finds this
/// class by its Objective-C name.
@MainActor @objc(OpenArcAuthentication) final class BrowserGPUIAuthentication: NSObject {
    /// `completion` gets whether the person proved it is them, on the main thread.
    @objc(askWithReason:completion:) static func ask(reason: String, completion: @escaping (Bool) -> Void) {
        Task { @MainActor in
            await completion(BrowserCardAuthentication.ask(reason: reason))
        }
    }
}
