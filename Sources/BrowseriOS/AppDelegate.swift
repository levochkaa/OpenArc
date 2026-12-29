// AppDelegate.swift

import UIKit

@main final class BrowserMobileAppDelegate: UIResponder, UIApplicationDelegate {
    func application(
        _: UIApplication, didFinishLaunchingWithOptions _: [UIApplication.LaunchOptionsKey: Any]? = nil,
    ) -> Bool {
        // First: the rest reads the settings it brings back.
        BrowserMobileSettingsBackup.shared.start()
        BrowserMobileContentBlocking.start()
        BrowserMobileTipJar.shared.start()
        if #available(iOS 18.4,*) { BrowserMobileExtensions.shared.start() }
        Task { BrowserMobileSummaries.shareRegistrationIfNeeded() }
        #if DEBUG && targetEnvironment(simulator)
            if #available(iOS 16,*) { BrowserMobileCheckServer.shared.start() }
        #endif
        return true
    }

    func application(_: UIApplication, didDiscardSceneSessions sceneSessions: Set<UISceneSession>) {
        BrowserMobileSceneSessions.shared.discard(sessionIDs: Set(sceneSessions.map(\.persistentIdentifier)))
    }
}
