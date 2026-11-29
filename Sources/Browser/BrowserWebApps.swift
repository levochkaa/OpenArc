// BrowserWebApps.swift

import AppKit
import Foundation

// MARK: - BrowserWebAppDisplayMode

enum BrowserWebAppDisplayMode: String, Codable, Equatable {
    case browser
    case fullscreen
    case minimalUI = "minimal-ui"
    case standalone
    case windowControlsOverlay = "window-controls-overlay"
}

// MARK: - BrowserWebAppConfiguration

struct BrowserWebAppConfiguration: Equatable {
    // MARK: Internal

    static let identifierInfoKey = "OpenArcWebAppIdentifier"
    static let nameInfoKey = "OpenArcWebAppName"
    static let startURLInfoKey = "OpenArcWebAppStartURL"
    static let scopeURLInfoKey = "OpenArcWebAppScopeURL"
    static let profileDirectoryNameInfoKey = "OpenArcWebAppProfileDirectoryName"
    static let profileNameInfoKey = "OpenArcWebAppProfileName"
    static let hostBundlePathInfoKey = "OpenArcHostBundlePath"
    static let manifestURLInfoKey = "OpenArcWebAppManifestURL"
    static let applicationIDURLInfoKey = "OpenArcWebAppApplicationIDURL"
    static let descriptionInfoKey = "OpenArcWebAppDescription"
    static let displayModeInfoKey = "OpenArcWebAppDisplayMode"
    static let themeColorInfoKey = "OpenArcWebAppThemeColor"
    static let backgroundColorInfoKey = "OpenArcWebAppBackgroundColor"
    static let iconURLInfoKey = "OpenArcWebAppIconURL"
    static let bundleArgumentPrefix = "--web-app-bundle="

    let identifier: String
    let name: String
    let startURL: URL
    let scopeURL: URL
    let profileDirectoryName: String
    let profileName: String
    let hostBundleURL: URL
    let bundleURL: URL
    let manifestURL: URL?
    let applicationIDURL: URL?
    let appDescription: String?
    let displayMode: BrowserWebAppDisplayMode?
    let themeColor: String?
    let backgroundColor: String?
    let iconURL: URL?

    var isolatedRuntimeSuffix: String {
        "web-app-\(identifier)"
    }

    var profile: BrowserProfile {
        BrowserProfile(directoryName: profileDirectoryName, name: profileName)
    }

    init(
        identifier: String,
        name: String,
        startURL: URL,
        scopeURL: URL,
        profileDirectoryName: String,
        profileName: String,
        hostBundleURL: URL,
        bundleURL: URL,
        manifestURL: URL? = nil,
        applicationIDURL: URL? = nil,
        appDescription: String? = nil,
        displayMode: BrowserWebAppDisplayMode? = nil,
        themeColor: String? = nil,
        backgroundColor: String? = nil,
        iconURL: URL? = nil,
    ) {
        self.identifier = identifier
        self.name = name
        self.startURL = startURL
        self.scopeURL = scopeURL
        self.profileDirectoryName = profileDirectoryName
        self.profileName = profileName
        self.hostBundleURL = hostBundleURL
        self.bundleURL = bundleURL
        self.manifestURL = manifestURL
        self.applicationIDURL = applicationIDURL
        self.appDescription = appDescription
        self.displayMode = displayMode
        self.themeColor = themeColor
        self.backgroundColor = backgroundColor
        self.iconURL = iconURL
    }

    static func current(
        bundle: Bundle = .main,
        arguments: [String] = ProcessInfo.processInfo.arguments,
    ) -> BrowserWebAppConfiguration? {
        if let bundleArgument = arguments.first(where: { $0.hasPrefix(bundleArgumentPrefix) }) {
            let bundlePath = String(bundleArgument.dropFirst(bundleArgumentPrefix.count))
            let bundleURL = URL(fileURLWithPath: bundlePath, isDirectory: true).standardizedFileURL
            if let webAppBundle = Bundle(url: bundleURL),
               let configuration = configuration(
                   infoDictionary: webAppBundle.infoDictionary,
                   bundleURL: bundleURL,
               )
            {
                return configuration
            }
        }

        return configuration(infoDictionary: bundle.infoDictionary, bundleURL: bundle.bundleURL)
    }

    static func configuration(
        infoDictionary: [String: Any]?,
        bundleURL: URL,
    ) -> BrowserWebAppConfiguration? {
        guard
            let infoDictionary,
            let identifier = nonemptyString(infoDictionary[identifierInfoKey]),
            let name = nonemptyString(infoDictionary[nameInfoKey]),
            let startURLString = nonemptyString(infoDictionary[startURLInfoKey]),
            let startURL = validatedWebURL(startURLString),
            let scopeURLString = nonemptyString(infoDictionary[scopeURLInfoKey]),
            let scopeURL = validatedWebURL(scopeURLString),
            sameOrigin(startURL, scopeURL),
            let profileDirectoryName = nonemptyString(infoDictionary[profileDirectoryNameInfoKey]),
            let profileName = nonemptyString(infoDictionary[profileNameInfoKey]),
            let hostBundlePath = nonemptyString(infoDictionary[hostBundlePathInfoKey])
        else {
            return nil
        }

        return BrowserWebAppConfiguration(
            identifier: identifier,
            name: name,
            startURL: startURL,
            scopeURL: scopeURL,
            profileDirectoryName: profileDirectoryName,
            profileName: profileName,
            hostBundleURL: URL(fileURLWithPath: hostBundlePath, isDirectory: true),
            bundleURL: bundleURL,
            manifestURL: optionalWebURL(infoDictionary[manifestURLInfoKey]),
            applicationIDURL: optionalWebURL(infoDictionary[applicationIDURLInfoKey]),
            appDescription: nonemptyString(infoDictionary[descriptionInfoKey]),
            displayMode: nonemptyString(infoDictionary[displayModeInfoKey])
                .flatMap(BrowserWebAppDisplayMode.init(rawValue:)),
            themeColor: nonemptyString(infoDictionary[themeColorInfoKey]),
            backgroundColor: nonemptyString(infoDictionary[backgroundColorInfoKey]),
            iconURL: optionalWebURL(infoDictionary[iconURLInfoKey]),
        )
    }

    static func scopeURL(for pageURL: URL) -> URL? {
        coreWebAppScopeUrl(pageUrl: pageURL.absoluteString).flatMap(URL.init(string:))
    }

    static func stableIdentifier(
        for pageURL: URL,
        profileDirectoryName: String,
        applicationIDURL: URL? = nil,
    ) -> String? {
        coreWebAppStableIdentifier(
            pageUrl: pageURL.absoluteString,
            profileDirectoryName: profileDirectoryName,
            applicationIdUrl: applicationIDURL?.absoluteString,
        )
    }

    // MARK: Private

    private static func validatedWebURL(_ string: String) -> URL? {
        coreWebAppValidatedUrl(text: string).flatMap(URL.init(string:))
    }

    private static func optionalWebURL(_ value: Any?) -> URL? {
        nonemptyString(value).flatMap(validatedWebURL)
    }

    private static func nonemptyString(_ value: Any?) -> String? {
        guard let string = value as? String else {
            return nil
        }

        let trimmedString = string.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmedString.isEmpty ? nil : trimmedString
    }

    private static func sameOrigin(_ lhs: URL, _ rhs: URL) -> Bool {
        coreWebAppSameOrigin(left: lhs.absoluteString, right: rhs.absoluteString)
    }
}

// MARK: - BrowserWebAppInstallMetadata

struct BrowserWebAppInstallMetadata: Equatable {
    let sourcePageURL: URL
    let manifestURL: URL?
    let applicationIDURL: URL
    let name: String?
    let shortName: String?
    let appDescription: String?
    let startURL: URL
    let scopeURL: URL
    let displayMode: BrowserWebAppDisplayMode?
    let themeColor: String?
    let backgroundColor: String?
    let iconURL: URL?

    func preferredName(fallbackTitle: String) -> String {
        if let name {
            return name
        }
        if let shortName {
            return shortName
        }
        return BrowserWebAppBundleInstaller.suggestedName(
            pageTitle: fallbackTitle,
            pageURL: sourcePageURL,
        )
    }
}

// MARK: - BrowserWebAppManifestParser

/// What installing a page takes from it and its web app manifest; the Rust core reads them
/// (`Core/openarc-core/src/web_apps.rs`).
enum BrowserWebAppManifestParser {
    static func installMetadata(
        payloadJSON: String?,
        fallbackPageURL: URL,
        fallbackTitle _: String,
        fallbackIconURL: URL?,
    ) -> BrowserWebAppInstallMetadata {
        let core = coreWebAppInstallMetadata(
            payloadJson: payloadJSON,
            fallbackPageUrl: fallbackPageURL.absoluteString,
            fallbackIconUrl: fallbackIconURL?.absoluteString,
        )
        let url = { (string: String) in URL(string: string) ?? fallbackPageURL }
        return BrowserWebAppInstallMetadata(
            sourcePageURL: url(core.sourcePageUrl),
            manifestURL: core.manifestUrl.flatMap(URL.init(string:)),
            applicationIDURL: url(core.applicationIdUrl),
            name: core.name,
            shortName: core.shortName,
            appDescription: core.appDescription,
            startURL: url(core.startUrl),
            scopeURL: url(core.scopeUrl),
            displayMode: core.displayMode.map(BrowserWebAppDisplayMode.init),
            themeColor: core.themeColor,
            backgroundColor: core.backgroundColor,
            iconURL: core.iconUrl.flatMap(URL.init(string:)),
        )
    }
}

extension BrowserWebAppDisplayMode {
    init(_ core: CoreWebAppDisplayMode) {
        self =
            switch core {
            case .browser: .browser
            case .fullscreen: .fullscreen
            case .minimalUi: .minimalUI
            case .standalone: .standalone
            case .windowControlsOverlay: .windowControlsOverlay
            }
    }
}

// MARK: - BrowserWebAppInstallRequest

struct BrowserWebAppInstallRequest: Equatable {
    // MARK: Internal

    let name: String
    let metadata: BrowserWebAppInstallMetadata
    let profile: BrowserProfile
    let bundleIconData: Data?

    var pageURL: URL {
        metadata.sourcePageURL
    }

    init(
        name: String,
        metadata: BrowserWebAppInstallMetadata,
        profile: BrowserProfile,
        bundleIconData: Data? = nil,
    ) {
        self.name = name
        self.metadata = metadata
        self.profile = profile
        self.bundleIconData = bundleIconData
    }
}

// MARK: - BrowserInstalledWebApp

struct BrowserInstalledWebApp: Equatable {
    let configuration: BrowserWebAppConfiguration
    let bundleURL: URL
}

// MARK: - BrowserWebAppBundleInstaller

struct BrowserWebAppBundleInstaller {
    // MARK: Internal

    typealias BundleSigner = (URL, String) throws -> Void

    static let installedAppsDirectoryName = "OpenArc Apps"
    static let launcherExecutableName = "OpenArc Web App Launcher"

    let hostBundleURL: URL
    let applicationsDirectoryURL: URL

    // MARK: Private

    private let fileManager: FileManager
    private let bundleSigner: BundleSigner

    init(
        hostBundleURL: URL,
        applicationsDirectoryURL: URL,
        fileManager: FileManager = .default,
        bundleSigner: @escaping BundleSigner = Self.signBundle,
    ) {
        self.hostBundleURL = hostBundleURL
        self.applicationsDirectoryURL = applicationsDirectoryURL
        self.fileManager = fileManager
        self.bundleSigner = bundleSigner
    }

    static func defaultApplicationsDirectoryURL(fileManager: FileManager = .default) -> URL? {
        fileManager.urls(for: .applicationDirectory, in: .userDomainMask)
            .first?
            .appendingPathComponent(installedAppsDirectoryName, isDirectory: true)
    }

    static func suggestedName(pageTitle: String, pageURL: URL) -> String {
        coreWebAppSuggestedName(pageTitle: pageTitle, pageUrl: pageURL.absoluteString) ?? BrowserStrings.applicationName
    }

    private static func sanitizedAppName(_ rawName: String) -> String {
        let invalidCharacters = CharacterSet(charactersIn: "/:")
        let components = rawName.components(separatedBy: invalidCharacters)
        let joinedName = components.joined(separator: "-")
        let collapsedWhitespace = joinedName
            .components(separatedBy: .whitespacesAndNewlines)
            .filter { !$0.isEmpty }
            .joined(separator: " ")
        return String(collapsedWhitespace.prefix(64))
            .trimmingCharacters(in: CharacterSet(charactersIn: ". "))
    }

    private static func sanitizedExecutableName(_ appName: String) -> String {
        let allowedCharacters = CharacterSet.alphanumerics.union(CharacterSet(charactersIn: "-_. "))
        let scalars = appName.unicodeScalars.map { scalar in
            allowedCharacters.contains(scalar) ? Character(scalar) : "-"
        }
        let name = String(scalars).trimmingCharacters(in: .whitespacesAndNewlines)
        return name.isEmpty ? "OpenArc Web App" : name
    }

    private static func bundleIdentifier(for identifier: String) -> String {
        "com.levochkaa.OpenArc.webapp.\(identifier)"
    }

    private static func signBundle(at bundleURL: URL, identifier: String) throws {
        let process = Process()
        let errorPipe = Pipe()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/codesign", isDirectory: false)
        process.arguments = [
            "--force",
            "--deep",
            "--sign",
            "-",
            "--identifier",
            identifier,
            "--timestamp=none",
            bundleURL.path,
        ]
        process.standardError = errorPipe

        do {
            try process.run()
            process.waitUntilExit()
        } catch {
            throw BrowserWebAppInstallationError.bundleSigningFailed(error.localizedDescription)
        }

        guard process.terminationStatus == 0 else {
            let errorData = errorPipe.fileHandleForReading.readDataToEndOfFile()
            let errorMessage = String(decoding: errorData, as: UTF8.self)
                .trimmingCharacters(in: .whitespacesAndNewlines)
            throw BrowserWebAppInstallationError.bundleSigningFailed(errorMessage)
        }
    }

    func install(_ request: BrowserWebAppInstallRequest) throws -> BrowserInstalledWebApp {
        guard
            BrowserWebAppConfiguration.scopeURL(for: request.metadata.startURL) != nil,
            let identifier = BrowserWebAppConfiguration.stableIdentifier(
                for: request.pageURL,
                profileDirectoryName: request.profile.directoryName,
                applicationIDURL: request.metadata.applicationIDURL,
            )
        else {
            throw BrowserWebAppInstallationError.unsupportedURL
        }
        let scopeURL = request.metadata.scopeURL
        let legacyIdentifier = BrowserWebAppConfiguration.stableIdentifier(
            for: request.pageURL,
            profileDirectoryName: request.profile.directoryName,
        )

        let appName = Self.sanitizedAppName(request.name)
        guard !appName.isEmpty else {
            throw BrowserWebAppInstallationError.invalidName
        }

        let hostInfoDictionary = try hostInfoDictionary()
        let hostExecutableName = try hostExecutableName(from: hostInfoDictionary)
        let hostExecutableURL = hostBundleURL
            .appendingPathComponent("Contents/MacOS", isDirectory: true)
            .appendingPathComponent(hostExecutableName, isDirectory: false)
        guard fileManager.isExecutableFile(atPath: hostExecutableURL.path) else {
            throw BrowserWebAppInstallationError.missingHostExecutable
        }
        let launcherExecutableURL = hostBundleURL
            .appendingPathComponent("Contents/Resources", isDirectory: true)
            .appendingPathComponent(Self.launcherExecutableName, isDirectory: false)
        guard fileManager.isExecutableFile(atPath: launcherExecutableURL.path) else {
            throw BrowserWebAppInstallationError.missingLauncherExecutable
        }

        try fileManager.createDirectory(at: applicationsDirectoryURL, withIntermediateDirectories: true)
        let destinationURL = existingBundleURL(forAny: Set([identifier, legacyIdentifier].compactMap(\.self)))
            ?? availableBundleURL(preferredName: appName)
        let stagingURL = applicationsDirectoryURL
            .appendingPathComponent(".installing-\(UUID().uuidString).app", isDirectory: true)

        do {
            try createBundle(
                at: stagingURL,
                appName: appName,
                identifier: identifier,
                request: request,
                scopeURL: scopeURL,
                hostInfoDictionary: hostInfoDictionary,
                launcherExecutableURL: launcherExecutableURL,
            )
            try moveStagedBundle(from: stagingURL, to: destinationURL)
        } catch {
            try? fileManager.removeItem(at: stagingURL)
            throw error
        }

        let installedBundleURL = URL(fileURLWithPath: destinationURL.path, isDirectory: true)
        let configuration = BrowserWebAppConfiguration(
            identifier: identifier,
            name: appName,
            startURL: request.metadata.startURL,
            scopeURL: scopeURL,
            profileDirectoryName: request.profile.directoryName,
            profileName: request.profile.displayName,
            hostBundleURL: hostBundleURL,
            bundleURL: installedBundleURL,
            manifestURL: request.metadata.manifestURL,
            applicationIDURL: request.metadata.applicationIDURL,
            appDescription: request.metadata.appDescription,
            displayMode: request.metadata.displayMode,
            themeColor: request.metadata.themeColor,
            backgroundColor: request.metadata.backgroundColor,
            iconURL: request.metadata.iconURL,
        )
        return BrowserInstalledWebApp(configuration: configuration, bundleURL: installedBundleURL)
    }

    private func hostInfoDictionary() throws -> [String: Any] {
        let infoURL = hostBundleURL.appendingPathComponent("Contents/Info.plist", isDirectory: false)
        let infoData = try Data(contentsOf: infoURL)
        guard
            let infoDictionary = try PropertyListSerialization.propertyList(from: infoData, format: nil)
            as? [String: Any]
        else {
            throw BrowserWebAppInstallationError.invalidHostBundle
        }
        return infoDictionary
    }

    private func hostExecutableName(from infoDictionary: [String: Any]) throws -> String {
        guard
            let executableName = infoDictionary["CFBundleExecutable"] as? String,
            !executableName.isEmpty
        else {
            throw BrowserWebAppInstallationError.invalidHostBundle
        }
        return executableName
    }

    private func existingBundleURL(forAny identifiers: Set<String>) -> URL? {
        guard
            let appURLs = try? fileManager.contentsOfDirectory(
                at: applicationsDirectoryURL,
                includingPropertiesForKeys: nil,
                options: [.skipsHiddenFiles],
            )
        else {
            return nil
        }

        return appURLs.first { appURL in
            let infoURL = appURL.appendingPathComponent("Contents/Info.plist", isDirectory: false)
            guard
                let infoData = try? Data(contentsOf: infoURL),
                let infoDictionary = try? PropertyListSerialization.propertyList(from: infoData, format: nil)
                as? [String: Any],
                let identifier = infoDictionary[BrowserWebAppConfiguration.identifierInfoKey] as? String
            else {
                return false
            }
            return identifiers.contains(identifier)
        }
    }

    private func availableBundleURL(preferredName: String) -> URL {
        let preferredURL = applicationsDirectoryURL
            .appendingPathComponent(preferredName, isDirectory: false)
            .appendingPathExtension("app")
        guard fileManager.fileExists(atPath: preferredURL.path) else {
            return preferredURL
        }

        var index = 2
        while true {
            let candidateURL = applicationsDirectoryURL
                .appendingPathComponent("\(preferredName) \(index)", isDirectory: false)
                .appendingPathExtension("app")
            if !fileManager.fileExists(atPath: candidateURL.path) {
                return candidateURL
            }
            index += 1
        }
    }

    private func createBundle(
        at bundleURL: URL,
        appName: String,
        identifier: String,
        request: BrowserWebAppInstallRequest,
        scopeURL: URL,
        hostInfoDictionary: [String: Any],
        launcherExecutableURL: URL,
    ) throws {
        let contentsURL = bundleURL.appendingPathComponent("Contents", isDirectory: true)
        let macOSURL = contentsURL.appendingPathComponent("MacOS", isDirectory: true)
        try fileManager.createDirectory(at: macOSURL, withIntermediateDirectories: true)

        let executableName = Self.sanitizedExecutableName(appName)
        try fileManager.copyItem(
            at: launcherExecutableURL,
            to: macOSURL.appendingPathComponent(executableName, isDirectory: false),
        )

        let bundleIdentifier = Self.bundleIdentifier(for: identifier)
        if let bundleIconData = request.bundleIconData {
            let resourcesURL = contentsURL.appendingPathComponent("Resources", isDirectory: true)
            try fileManager.createDirectory(at: resourcesURL, withIntermediateDirectories: true)
            try bundleIconData.write(
                to: resourcesURL.appendingPathComponent("app.icns", isDirectory: false),
                options: .atomic,
            )
        }

        let infoDictionary = makeInfoDictionary(
            appName: appName,
            executableName: executableName,
            bundleIdentifier: bundleIdentifier,
            identifier: identifier,
            request: request,
            scopeURL: scopeURL,
            hostInfoDictionary: hostInfoDictionary,
        )
        let infoData = try PropertyListSerialization.data(
            fromPropertyList: infoDictionary,
            format: .binary,
            options: 0,
        )
        try infoData.write(
            to: contentsURL.appendingPathComponent("Info.plist", isDirectory: false),
            options: .atomic,
        )
        try bundleSigner(bundleURL, bundleIdentifier)
    }

    private func makeInfoDictionary(
        appName: String,
        executableName: String,
        bundleIdentifier: String,
        identifier: String,
        request: BrowserWebAppInstallRequest,
        scopeURL: URL,
        hostInfoDictionary: [String: Any],
    ) -> [String: Any] {
        var infoDictionary: [String: Any] = [
            "CFBundleDevelopmentRegion": hostInfoDictionary["CFBundleDevelopmentRegion"] as? String ?? "en",
            "CFBundleDisplayName": appName,
            "CFBundleExecutable": executableName,
            "CFBundleIdentifier": bundleIdentifier,
            "CFBundleInfoDictionaryVersion": "6.0",
            "CFBundleName": appName,
            "CFBundlePackageType": "APPL",
            "CFBundleShortVersionString": hostInfoDictionary["CFBundleShortVersionString"] as? String ?? "0",
            "CFBundleVersion": hostInfoDictionary["CFBundleVersion"] as? String ?? "0",
            "LSEnvironment": ["MallocNanoZone": "0"],
            "LSMinimumSystemVersion": hostInfoDictionary["LSMinimumSystemVersion"] as? String ?? "26.0",
            "NSHighResolutionCapable": true,
            "NSPrincipalClass": "NSApplication",
            BrowserWebAppConfiguration.hostBundlePathInfoKey: hostBundleURL.path,
            BrowserWebAppConfiguration.identifierInfoKey: identifier,
            BrowserWebAppConfiguration.nameInfoKey: appName,
            BrowserWebAppConfiguration.profileDirectoryNameInfoKey: request.profile.directoryName,
            BrowserWebAppConfiguration.profileNameInfoKey: request.profile.displayName,
            BrowserWebAppConfiguration.scopeURLInfoKey: scopeURL.absoluteString,
            BrowserWebAppConfiguration.startURLInfoKey: request.metadata.startURL.absoluteString,
        ]
        if request.bundleIconData != nil {
            infoDictionary["CFBundleIconFile"] = "app.icns"
        }
        infoDictionary[BrowserWebAppConfiguration.manifestURLInfoKey] = request.metadata.manifestURL?.absoluteString
        infoDictionary[BrowserWebAppConfiguration.applicationIDURLInfoKey] =
            request.metadata.applicationIDURL.absoluteString
        infoDictionary[BrowserWebAppConfiguration.descriptionInfoKey] = request.metadata.appDescription
        infoDictionary[BrowserWebAppConfiguration.displayModeInfoKey] = request.metadata.displayMode?.rawValue
        infoDictionary[BrowserWebAppConfiguration.themeColorInfoKey] = request.metadata.themeColor
        infoDictionary[BrowserWebAppConfiguration.backgroundColorInfoKey] = request.metadata.backgroundColor
        infoDictionary[BrowserWebAppConfiguration.iconURLInfoKey] = request.metadata.iconURL?.absoluteString
        return infoDictionary
    }

    private func moveStagedBundle(from stagingURL: URL, to destinationURL: URL) throws {
        if fileManager.fileExists(atPath: destinationURL.path) {
            _ = try fileManager.replaceItemAt(destinationURL, withItemAt: stagingURL)
            return
        }

        try fileManager.moveItem(at: stagingURL, to: destinationURL)
    }
}

// MARK: - BrowserWebAppInstallationError

enum BrowserWebAppInstallationError: LocalizedError {
    case applicationsDirectoryUnavailable
    case invalidHostBundle
    case invalidName
    case bundleSigningFailed(String)
    case missingHostExecutable
    case missingLauncherExecutable
    case unsupportedURL

    // MARK: Internal

    var errorDescription: String? {
        switch self {
        case .applicationsDirectoryUnavailable:
            BrowserStrings.webAppErrorApplicationsDirectoryUnavailable
        case .invalidHostBundle:
            BrowserStrings.webAppErrorInvalidHostBundle
        case .invalidName:
            BrowserStrings.webAppErrorInvalidName
        case .bundleSigningFailed(let message):
            BrowserStrings.webAppErrorBundleSigningFailed(message)
        case .missingHostExecutable:
            BrowserStrings.webAppErrorMissingHostExecutable
        case .missingLauncherExecutable:
            BrowserStrings.webAppErrorMissingLauncherExecutable
        case .unsupportedURL:
            BrowserStrings.webAppErrorUnsupportedURL
        }
    }
}

// MARK: - BrowserWebAppPreferences

@MainActor final class BrowserWebAppPreferences: ObservableObject {
    // MARK: Internal

    @Published var alwaysShowsToolbarInFullscreen: Bool {
        didSet {
            userDefaults.set(alwaysShowsToolbarInFullscreen, forKey: Self.toolbarKey(identifier: identifier))
        }
    }

    @Published var alwaysShowsFullURLs: Bool {
        didSet {
            userDefaults.set(alwaysShowsFullURLs, forKey: Self.fullURLKey(identifier: identifier))
        }
    }

    // MARK: Private

    private let identifier: String
    private let userDefaults: UserDefaults

    init(identifier: String, userDefaults: UserDefaults = .standard) {
        self.identifier = identifier
        self.userDefaults = userDefaults
        self.alwaysShowsToolbarInFullscreen = userDefaults.bool(
            forKey: Self.toolbarKey(identifier: identifier),
        )
        self.alwaysShowsFullURLs = userDefaults.bool(
            forKey: Self.fullURLKey(identifier: identifier),
        )
    }

    private static func toolbarKey(identifier: String) -> String {
        "browser.webApp.\(identifier).alwaysShowsToolbarInFullscreen"
    }

    private static func fullURLKey(identifier: String) -> String {
        "browser.webApp.\(identifier).alwaysShowsFullURLs"
    }
}
