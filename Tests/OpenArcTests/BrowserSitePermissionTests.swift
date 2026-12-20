// BrowserSitePermissionTests.swift

import AppKit
import Foundation
import Testing

// MARK: - SitePermissionFixture

@Test func sitePermissionOriginsCompareWithoutDefaultPortsOrCase() {
    #expect(BrowserSitePermissionRequest
        .origin(ofURLString: "https://Meet.Google.com:443/abc?x=1") == "https://meet.google.com")
    #expect(BrowserSitePermissionRequest.origin(ofURLString: "http://localhost:3000/") == "http://localhost:3000")
    #expect(BrowserSitePermissionRequest.origin(ofURLString: "about:blank") == nil)
    let request = BrowserSitePermissionRequest(
        id: 1,
        tabID: "t",
        origin: "https://meet.google.com:8443/",
        kinds: [.camera],
        isMediaAccess: true,
    )
    #expect(request.displayOrigin == "meet.google.com:8443")
}

@MainActor private func sitePermissionView(_ identifier: String, in view: NSView) -> NSView? {
    if view.accessibilityIdentifier() == identifier {
        return view
    }
    for subview in view.subviews {
        if let match = sitePermissionView(identifier, in: subview) {
            return match
        }
    }
    return nil
}
