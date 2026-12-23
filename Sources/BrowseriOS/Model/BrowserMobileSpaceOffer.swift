// BrowserMobileSpaceOffer.swift

/// What Pin says when there is no Space to pin a page to, and what its button does.
enum BrowserMobileSpaceOffer: Equatable {
    case signIn, enableSync, newSpace

    // MARK: Internal

    var message: String {
        switch self {
        case .signIn: String(mobile: "Sign in to pin pages to your Spaces.")
        case .enableSync: String(mobile: "Turn on sync to pin pages to your Spaces.")
        case .newSpace: String(mobile: "Create a Space to pin pages to.")
        }
    }

    var actionTitle: String {
        switch self {
        case .signIn: String(mobile: "Sign In")
        case .enableSync: String(mobile: "Enable Sync")
        case .newSpace: String(mobile: "New Space")
        }
    }

    init(isSignedIn: Bool, isSyncing: Bool) {
        self = !isSignedIn ? .signIn : isSyncing ? .newSpace : .enableSync
    }
}
