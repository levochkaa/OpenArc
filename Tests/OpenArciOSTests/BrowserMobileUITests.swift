// BrowserMobileUITests.swift

import Testing

// MARK: - BrowserMobileUITests

/// UIKit coverage shares the test host's one window scene, so its tests run one at a time.
@MainActor @Suite(.serialized) struct BrowserMobileUITests {}
