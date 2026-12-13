// BrowserNativeSettingsTests.swift

import AppKit
import GRDB
import Testing

// MARK: - BrowserNativeSettingsTests

@Suite(.serialized)
@MainActor struct BrowserNativeSettingsTests {
    // MARK: Private

    @MainActor private struct Fixture {
        // MARK: Internal

        let suite: String
        let defaults: UserDefaults
        let root: URL
        let profiles: BrowserProfileStore
        let model: BrowserChromeModel

        init() throws {
            self.suite = BrowserTestDefaults.suiteName("OpenArcNativeSettingsTests")
            self.defaults = try #require(UserDefaults(suiteName: suite))
            self.root = FileManager.default.temporaryDirectory.appendingPathComponent(suite)
            try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
            self.profiles = BrowserProfileStore(
                rootCacheURL: root,
                sessionStorageURL: root.appendingPathComponent("Session"),
            )
            self.model = BrowserChromeModel(
                tabDriver: FakeBrowserTabDriver(),
                sessionSnapshotStore: InMemorySessionSnapshotStore(),
                sessionPreferencesStore: InMemorySessionPreferencesStore(),
                commandBarSuggestionProvider: FakeSuggestionProvider(),
                userPreferencesStore: BrowserUserPreferencesStore(userDefaults: defaults),
                shortcutStore: BrowserShortcutStore(userDefaults: defaults),
                extensionManager: FakeBrowserExtensionManager(),
                windowTitleHandler: { _ in },
                allTabsClosedHandler: {},
            )
        }

        func controller(_ pane: BrowserSettingsPane) -> BrowserSettingsViewController {
            BrowserSettingsViewController(
                model: model,
                profileStore: profiles,
                currentProfileID: BrowserProfile.defaultProfile.id,
                accountStore: nil,
                pane: pane,
                openProfile: { _ in },
                openURL: { _ in },
            )
        }

        func cleanup() { defaults.removePersistentDomain(forName: suite)
            try? FileManager.default.removeItem(at: root)
        }
    }

    // MARK: Internal

    @Test func adBlockerChoiceUsesOnlyTheRequestedProfile() throws {
        let fixture = try Fixture()
        defer { fixture.cleanup() }
        let profile = fixture.profiles.createProfile()
        let blocker = BrowserExtension(
            id: "cjpalhdlnbpafiamejdnhcphjbkeiagm",
            name: "Blocker",
            version: "1",
            isEnabled: false,
        )
        let manager = FakeBrowserExtensionManager(extensions: [blocker])
        let current = BrowserProfile.defaultProfile
        let controller = BrowserSettingsViewController(
            model: fixture.model,
            profileStore: fixture.profiles,
            currentProfileID: current.id,
            accountStore: nil,
            pane: .profiles,
            extensionManagerForProfile: { $0.id == profile.id ? manager : nil },
            openProfile: { _ in },
            openURL: { _ in },
        )
        let prefix = "browser.settings.profile.ad-blocker."
        #expect(find(prefix + current.id, in: controller.view) == nil)
        let picker = try #require(find(prefix + profile.id, in: controller.view) as? BrowserActionPopUpButton)
        picker.onChange(1)
        #expect(manager.extensions.first?.isEnabled == true)
        #expect(fixture.model.userPreferencesStore.adBlockerOffProfiles == [profile.directoryName])
        let refreshed = try #require(find(prefix + profile.id, in: controller.view) as? BrowserActionPopUpButton)
        refreshed.onChange(0)
        #expect(manager.extensions.first?.isEnabled == false)
        #expect(fixture.model.userPreferencesStore.adBlockerOffProfiles.isEmpty)
    }

    @Test func unusedProfileSheetKeepsReturnAndEscapeOnCancel() throws {
        let profiles = [
            BrowserProfile(directoryName: "Profile 1", name: "Reading"),
            BrowserProfile(directoryName: "Profile 2", name: "Notes"),
        ]
        let alert = BrowserSettingsViewController.deleteUnusedProfilesAlert(profiles)
        #expect(alert.messageText == BrowserStrings.settingsDeleteUnusedProfilesTitle)
        let names = ListFormatter.localizedString(byJoining: ["Reading", "Notes"])
        #expect(alert.informativeText == BrowserStrings.settingsDeleteUnusedProfilesMessage(names))
        try #require(alert.buttons.map(\.title) == [BrowserStrings.cancelAction, BrowserStrings.settingsDeleteProfile])

        // Resolve the unhosted runner's keys in the bundle that ships the strings before measuring the card.
        let bundle = Bundle(for: BrowserSettingsViewController.self)
        func localized(_ key: String) -> String {
            bundle.localizedString(forKey: key, value: nil, table: nil)
        }
        alert.messageText = localized(alert.messageText)
        alert.informativeText = String(format: localized(alert.informativeText), names)
        for button in alert.buttons {
            button.title = localized(button.title)
        }
        alert.layout()
        #expect(alert.window.contentView?.frame.width == BrowserChromeLayout.alertWidth)
        #expect(alert.informativeText.contains("Reading"))
        #expect(alert.informativeText.contains("Notes"))
        #expect((alert.buttons[0] as? BrowserAlertButton)?.style == .primary)
        #expect((alert.buttons[1] as? BrowserAlertButton)?.style == .destructive)
        #expect(alert.buttons[0].keyEquivalent == "\r")
        #expect(alert.buttons[1].keyEquivalent.isEmpty)

        // Dispatch only to the unshown panel. No event goes to the keyboard or the front app.
        let receiver = ProfileDeletionReceiver()
        for button in alert.buttons {
            button.target = receiver
            button.action = #selector(ProfileDeletionReceiver.chosen(_:))
        }
        for (code, characters) in [(UInt16(53), "\u{1b}"), (UInt16(36), "\r")] {
            let event = try #require(NSEvent.keyEvent(
                with: .keyDown,
                location: .zero,
                modifierFlags: [],
                timestamp: 0,
                windowNumber: alert.window.windowNumber,
                context: nil,
                characters: characters,
                charactersIgnoringModifiers: characters,
                isARepeat: false,
                keyCode: code,
            ))
            receiver.response = nil
            _ = alert.window.performKeyEquivalent(with: event)
            #expect(receiver.response == .alertFirstButtonReturn)
        }
        alert.buttons[1].performClick(nil)
        #expect(receiver.response == .alertSecondButtonReturn)
    }

    @Test func savedSpacesProtectProfilesAcrossWindowChangesAndDeletionConfirmation() throws {
        let fixture = try Fixture()
        defer { fixture.cleanup() }
        let target = fixture.profiles.createProfile()
        let other = fixture.profiles.createProfile()
        let spare = fixture.profiles.createProfile()
        let session = fixture.root.appendingPathComponent("Session")
        let owner = session.appendingPathComponent(other.id)
        try FileManager.default.createDirectory(at: owner, withIntermediateDirectories: true)
        let db = try DatabaseQueue(path: owner.appendingPathComponent("OpenArc.sqlite").path)
        try db.write { db in
            try db.execute(sql: "CREATE TABLE browser_spaces (profile_directory TEXT)")
            try db.execute(sql: "INSERT INTO browser_spaces VALUES (?)", arguments: [other.id])
        }
        let controller = fixture.controller(.profiles)
        let delete = try #require(find(
            "browser.settings.profile.delete.\(target.id)",
            in: controller.view,
        ) as? BrowserActionButton)
        #expect(delete.isEnabled)
        let asked = controller.unusedProfiles()
        #expect(asked.contains(other))
        #expect(asked.contains(target))

        try db.write { db in
            try db.execute(sql: "INSERT INTO browser_spaces VALUES (?)", arguments: [target.id])
        }
        delete.performClick(nil)
        #expect(fixture.profiles.profile(withID: target.id) != nil)
        let fresh = fixture.controller(.profiles)
        let disabled = try #require(find(
            "browser.settings.profile.delete.\(target.id)",
            in: fresh.view,
        ) as? BrowserActionButton)
        #expect(!disabled.isEnabled)
        controller.deleteUnusedProfiles(asked)
        #expect(fixture.profiles.profile(withID: target.id) != nil)
        #expect(fixture.profiles.profile(withID: other.id) == nil)
        #expect(fixture.profiles.profile(withID: spare.id) == nil)
    }

    @Test func openProfileCannotBeDeletedEvenIfItOpensAfterSettingsRenders() async throws {
        let fixture = try Fixture()
        defer { fixture.cleanup() }
        let profile = fixture.profiles.createProfile()
        var openProfiles = Set<String>()
        let controller = BrowserSettingsViewController(
            model: fixture.model,
            profileStore: fixture.profiles,
            currentProfileID: BrowserProfile.defaultProfile.id,
            accountStore: nil,
            pane: .profiles,
            canDeleteProfile: { !openProfiles.contains($0.id) },
            openProfile: { _ in },
            openURL: { _ in },
        )
        let delete = try #require(find(
            "browser.settings.profile.delete.\(profile.id)",
            in: controller.view,
        ) as? BrowserActionButton)
        #expect(delete.isEnabled)
        openProfiles.insert(profile.id)
        delete.performClick(nil)
        #expect(fixture.profiles.profile(withID: profile.id) != nil)

        let freshController = BrowserSettingsViewController(
            model: fixture.model,
            profileStore: fixture.profiles,
            currentProfileID: BrowserProfile.defaultProfile.id,
            accountStore: nil,
            pane: .profiles,
            canDeleteProfile: { !openProfiles.contains($0.id) },
            openProfile: { _ in },
            openURL: { _ in },
        )
        let disabled = try #require(find(
            "browser.settings.profile.delete.\(profile.id)",
            in: freshController.view,
        ) as? BrowserActionButton)
        #expect(!disabled.isEnabled)
        #expect(disabled.toolTip == BrowserStrings.sessionRecoveryCloseProfileBeforeDeleting)
        openProfiles.remove(profile.id)
        fixture.model.updateProfilePresentation(profile: .defaultProfile, availableProfileCount: 2)
        try await waitUntil { disabled.isEnabled }
        #expect(disabled.toolTip == nil)
        delete.performClick(nil)
        #expect(fixture.profiles.profile(withID: profile.id) == nil)
    }

    @Test func togglesAndPopupsWriteToExistingPreferencesAndReceiveExternalChanges() async throws {
        let fixture = try Fixture()
        defer { fixture.cleanup() }
        let controller = fixture.controller(.general)
        let toggle = try #require(find("browser.settings.battery-saver", in: controller.view) as? BrowserActionToggle)
        let oldValue = fixture.model.userPreferencesStore.batterySaverEnabled
        toggle.performClick(nil)
        #expect(fixture.model.userPreferencesStore.batterySaverEnabled != oldValue)
        fixture.model.userPreferencesStore.batterySaverEnabled = oldValue
        try await waitUntil { toggle.state == (oldValue ? .on : .off) }
        let profiles = fixture.controller(.profiles)
        let popup = try #require(find(
            "browser.settings.search-engine",
            in: profiles.view,
        ) as? BrowserActionPopUpButton)
        popup.selectItem(withTitle: BrowserSearchEngine.brave.title)
        _ = popup.sendAction(popup.action, to: popup.target)
        #expect(fixture.model.userPreferencesStore.searchEngine == .brave)
        fixture.model.userPreferencesStore.searchEngine = .duckDuckGo
        try await waitUntil { popup.titleOfSelectedItem == BrowserSearchEngine.duckDuckGo.title }
    }

    @Test func settingsFollowTheOwningWindowWhenAnotherProfileWasActive() throws {
        let fixture = try Fixture()
        defer { fixture.cleanup() }
        let other = fixture.profiles.createProfile()
        let preferences = fixture.model.userPreferencesStore
        preferences.activeProfileID = other.id
        preferences.searchEngine = .brave
        let controller = fixture.controller(.profiles)
        let profiles = try #require(find(
            "browser.settings.profile-settings.profile",
            in: controller.view,
        ) as? BrowserActionPopUpButton)
        let engines = try #require(find(
            "browser.settings.search-engine",
            in: controller.view,
        ) as? BrowserActionPopUpButton)
        #expect(profiles.titleOfSelectedItem == BrowserProfile.defaultProfile.displayName)
        #expect(engines.titleOfSelectedItem == BrowserSearchEngine.google.title)
        engines.selectItem(withTitle: BrowserSearchEngine.duckDuckGo.title)
        _ = engines.sendAction(engines.action, to: engines.target)
        #expect(preferences.profileSettings(for: BrowserProfile.defaultProfile.id).searchEngine == .duckDuckGo)
        #expect(preferences.profileSettings(for: other.id).searchEngine == .brave)
        #expect(preferences.activeProfileID == other.id)
    }

    @Test func editingAnotherProfileLeavesTheActiveSearchEngineAlone() throws {
        let fixture = try Fixture()
        defer { fixture.cleanup() }
        let other = fixture.profiles.createProfile()
        let controller = fixture.controller(.profiles)
        let profiles = try #require(find(
            "browser.settings.profile-settings.profile",
            in: controller.view,
        ) as? BrowserActionPopUpButton)
        let engines = try #require(find(
            "browser.settings.search-engine",
            in: controller.view,
        ) as? BrowserActionPopUpButton)
        profiles.selectItem(withTitle: other.displayName)
        _ = profiles.sendAction(profiles.action, to: profiles.target)
        engines.selectItem(withTitle: BrowserSearchEngine.brave.title)
        _ = engines.sendAction(engines.action, to: engines.target)
        let preferences = fixture.model.userPreferencesStore
        #expect(preferences.profileSettings(for: other.id).searchEngine == .brave)
        #expect(preferences.searchEngine == .google)
        profiles.selectItem(withTitle: BrowserProfile.defaultProfile.displayName)
        _ = profiles.sendAction(profiles.action, to: profiles.target)
        #expect(engines.titleOfSelectedItem == BrowserSearchEngine.google.title)
    }

    @Test func downloadLocationShowsTheChosenFolderAndFallsBackToDownloads() async throws {
        let fixture = try Fixture()
        defer { fixture.cleanup() }
        let preferences = fixture.model.userPreferencesStore
        preferences.downloadDirectoryPath = nil
        let controller = fixture.controller(.profiles)
        _ = controller.view
        controller.viewWillAppear()
        let path = try #require(find("browser.settings.download-location.path", in: controller.view) as? NSTextField)
        let reset = try #require(find(
            "browser.settings.download-location.reset",
            in: controller.view,
        ) as? BrowserActionButton)
        let downloads = BrowserDownloadLocation.defaultDirectory()
        #expect(path.stringValue == (downloads.path as NSString).abbreviatingWithTildeInPath)
        #expect(reset.isHidden)

        let folder = FileManager.default
            .temporaryDirectory
            .appendingPathComponent("OpenArcDownloads-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        preferences.downloadDirectoryPath = folder.path
        try await waitUntil { !reset.isHidden }
        #expect(path.stringValue == (folder.path as NSString).abbreviatingWithTildeInPath)
        #expect(BrowserDownloadLocation.directory(customPath: folder.path) == URL(
            fileURLWithPath: folder.path,
            isDirectory: true,
        ))
        #expect(
            BrowserDownloadLocation.directory(customPath: folder.path + "-missing") == downloads,
            "A missing folder falls back",
        )
        reset.performClick(nil)
        #expect(preferences.downloadDirectoryPath == nil)
    }

    @Test func accountsPaneExistsOnlyWithTheHostedService() {
        #expect(BrowserSettingsPane.available.contains(.accounts) == BrowserHostedService.isEnabled)
    }

    @Test func savedSignInsHaveTheirOwnPaneOutsideProfiles() throws {
        let fixture = try Fixture()
        defer { fixture.cleanup() }
        let store = SettingsPasswordStore()
        let login = BrowserSavedLogin(origin: "https://example.com", username: "lev")
        _ = store.save("secret", for: login)
        fixture.model.passwordStore = store
        func shows(_ host: String, in pane: BrowserSettingsPane) -> Bool {
            descendants(fixture.controller(pane).view).contains { ($0 as? NSTextField)?.stringValue == host }
        }
        #expect(shows(login.host, in: .passwords))
        #expect(!shows(login.host, in: .profiles))
        #expect(BrowserSettingsPane.passwords.title == BrowserStrings.settingsPasswordsTab)

        let later = BrowserSavedLogin(origin: "https://example.org", username: "lev")
        let controller = fixture.controller(.passwords)
        _ = controller.view
        _ = store.save("secret", for: later)
        controller.viewWillAppear()
        #expect(descendants(controller.view).contains { ($0 as? NSTextField)?.stringValue == later.host })

        // A row without a username keeps its buttons at the trailing edge, as the others do.
        _ = store.save("secret", for: BrowserSavedLogin(origin: "https://example.net", username: ""))
        controller.viewWillAppear()
        controller.view.layoutSubtreeIfNeeded()
        let edges = descendants(controller.view)
            .filter { ($0 as? BrowserActionButton)?.title == BrowserStrings.passwordEdit }
            .map { $0.convert($0.bounds, to: controller.view).maxX }
        #expect(edges.count == 3)
        #expect(try #require(edges.max()) - #require(edges.min()) < 0.5)
    }

    @Test func passwordsAskForTouchIDOnceWhileTheTabStaysOpen() async throws {
        let fixture = try Fixture()
        defer { fixture.cleanup() }
        let store = SettingsPasswordStore()
        _ = store.save("secret", for: BrowserSavedLogin(origin: "https://example.com", username: "lev"))
        fixture.model.passwordStore = store
        var answers = [false, true]
        var asked = 0
        let controller = BrowserSettingsViewController(
            model: fixture.model,
            profileStore: fixture.profiles,
            currentProfileID: BrowserProfile.defaultProfile.id,
            accountStore: nil,
            pane: .passwords,
            authenticate: { _ in
                asked += 1
                return answers.isEmpty ? true : answers.removeFirst()
            },
            openProfile: { _ in },
            openURL: { _ in },
        )
        let edit = try #require(descendants(controller.view)
            .first { ($0 as? BrowserActionButton)?.title == BrowserStrings.passwordEdit } as? BrowserActionButton)

        edit.performClick(nil)
        try await waitUntil { asked == 1 }
        edit.performClick(nil)
        try await waitUntil { asked == 2 }
        edit.performClick(nil)
        try await Task.sleep(for: .milliseconds(50))
        #expect(asked == 2, "A refusal is asked again; a success is kept")

        controller.viewDidDisappear()
        edit.performClick(nil)
        try await waitUntil { asked == 3 }
    }

    @Test func passwordsTabSwitchesBetweenProfiles() throws {
        let fixture = try Fixture()
        defer { fixture.cleanup() }
        let other = fixture.profiles.createProfile()
        let own = SettingsPasswordStore()
        _ = own.save("secret", for: BrowserSavedLogin(origin: "https://own.example", username: "lev"))
        let others = SettingsPasswordStore()
        _ = others.save("secret", for: BrowserSavedLogin(origin: "https://other.example", username: "lev"))
        fixture.model.passwordStore = own
        let controller = BrowserSettingsViewController(
            model: fixture.model,
            profileStore: fixture.profiles,
            currentProfileID: BrowserProfile.defaultProfile.id,
            accountStore: nil,
            pane: .passwords,
            passwordStoreForProfile: { $0 == other.id ? others : nil },
            openProfile: { _ in },
            openURL: { _ in },
        )
        func shows(_ host: String) -> Bool {
            descendants(controller.view).contains { ($0 as? NSTextField)?.stringValue == host }
        }
        let picker = try #require(find(
            "browser.settings.passwords.profile",
            in: controller.view,
        ) as? BrowserActionPopUpButton)
        #expect(!picker.isHiddenOrHasHiddenAncestor)
        #expect(picker.titleOfSelectedItem == BrowserProfile.defaultProfile.displayName)
        #expect(shows("own.example"))

        picker.selectItem(withTitle: other.displayName)
        _ = picker.sendAction(picker.action, to: picker.target)
        #expect(shows("other.example"))
        #expect(!shows("own.example"))
    }

    @Test func passwordsTabHidesTheProfilePickerWithOneProfile() throws {
        let fixture = try Fixture()
        defer { fixture.cleanup() }
        let controller = fixture.controller(.passwords)
        let picker = try #require(find("browser.settings.passwords.profile", in: controller.view))
        #expect(picker.isHiddenOrHasHiddenAncestor)
    }

    @Test func everyPaneLaysOutNativeContentWithinTheViewport() throws {
        let fixture = try Fixture()
        defer { fixture.cleanup() }
        for pane in BrowserSettingsPane.allCases {
            let controller = fixture.controller(pane)
            controller.view.layoutSubtreeIfNeeded()
            #expect(controller.view.fittingSize == NSSize(
                width: BrowserSettingsLayout.windowWidth,
                height: BrowserSettingsLayout.windowHeight,
            ))
            let views = descendants(controller.view)
            let scroll = try #require(views.first { $0 is BrowserNativeScrollingStack } as? BrowserNativeScrollingStack)
            scroll.layoutSubtreeIfNeeded()
            #expect(scroll.documentView?.bounds.width == scroll.contentView.bounds.width)
            for control in views.compactMap({ $0 as? NSControl }) where !control.isHiddenOrHasHiddenAncestor {
                #expect(control.frame.width > 0, "\(pane): zero-width \(control)")
                #expect(control.frame.height > 0, "\(pane): zero-height \(control)")
            }
        }
    }

    @Test func multilineDescriptionsKeepControlsInOneTrailingColumn() throws {
        let fixture = try Fixture()
        defer { fixture.cleanup() }
        let controller = fixture.controller(.general)
        controller.view.layoutSubtreeIfNeeded()
        let ids = ["automatic-updates", "warn-before-quitting", "battery-saver", "folder-previews"]
        let edges = try ids.map { id in
            let control = try #require(find("browser.settings.\(id)", in: controller.view))
            return control.convert(control.bounds, to: controller.view).maxX
        }
        #expect(try #require(edges.max()) - #require(edges.min()) < 0.5)
    }

    @Test func filteringShortcutsRetainsSearchFieldAndFindsTitlesAndKeyCaps() throws {
        let fixture = try Fixture()
        defer { fixture.cleanup() }
        let controller = fixture.controller(.shortcuts)
        let search = try #require(find("browser.settings.shortcut-search", in: controller.view) as? NSSearchField)
        controller.loadAllShortcutRows()
        let count = recordingButtons(controller.view).count
        #expect(count == fixture.model.shortcutStore.commandIDs.count)
        search.stringValue = "battery-nonexistent-shortcut"
        controller.controlTextDidChange(Notification(name: NSControl.textDidChangeNotification, object: search))
        controller.loadAllShortcutRows()
        #expect(recordingButtons(controller.view).isEmpty)
        #expect(find("browser.settings.shortcut-search", in: controller.view) === search)
        search.stringValue = "Find"
        controller.controlTextDidChange(Notification(name: NSControl.textDidChangeNotification, object: search))
        controller.loadAllShortcutRows()
        #expect(!recordingButtons(controller.view).isEmpty)
        #expect(recordingButtons(controller.view).count < count)
    }

    @Test func recorderConsumesBrowserShortcutsAndEscapeBeforeGlobalDispatch() throws {
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 200, height: 100),
            styleMask: [.titled],
            backing: .buffered,
            defer: false,
        )
        window.isReleasedWhenClosed = false
        let capture = BrowserShortcutCaptureNSView()
        window.contentView = capture
        defer { window.makeFirstResponder(nil)
            window.contentView = nil
            window.close()
        }
        var captured = [BrowserKeyboardShortcut]()
        var cancelled = false
        capture.onCapture = { captured.append($0) }
        capture.onCancel = { cancelled = true }
        #expect(window.makeFirstResponder(capture))
        let reload = try #require(NSEvent.keyEvent(
            with: .keyDown,
            location: .zero,
            modifierFlags: [.command],
            timestamp: 0,
            windowNumber: window.windowNumber,
            context: nil,
            characters: "r",
            charactersIgnoringModifiers: "r",
            isARepeat: false,
            keyCode: 15,
        ))
        #expect(BrowserShortcutCaptureNSView.handleRecordingEvent(reload))
        #expect(captured == [BrowserKeyboardShortcut("r")])
        let escape = try #require(NSEvent.keyEvent(
            with: .keyDown,
            location: .zero,
            modifierFlags: [],
            timestamp: 0,
            windowNumber: window.windowNumber,
            context: nil,
            characters: "\u{1B}",
            charactersIgnoringModifiers: "\u{1B}",
            isARepeat: false,
            keyCode: 53,
        ))
        #expect(BrowserShortcutCaptureNSView.handleRecordingEvent(escape))
        #expect(cancelled)
        window.makeFirstResponder(nil)
        #expect(!BrowserShortcutCaptureNSView.handleRecordingEvent(reload))
    }

    @Test func linkRulesAreAddedEditedAndRemovedInLinks() throws {
        let fixture = try Fixture()
        defer { fixture.cleanup() }
        let preferences = fixture.model.userPreferencesStore
        let controller = fixture.controller(.links)
        let add = try #require(find("browser.settings.link-routes.add", in: controller.view) as? BrowserActionButton)
        add.performClick(nil)
        let route = try #require(preferences.linkRoutes.first)
        let firstSpace = fixture.model.spaces.first
        #expect(route.destination == firstSpace.map {
            .space(profileID: BrowserProfile.defaultProfile.id, spaceID: $0.id)
        } ?? .littleWindow)

        let field = try #require(find("browser.settings.link-routes.pattern", in: controller.view) as? NSTextField)
        field.stringValue = "figma.com"
        controller.controlTextDidChange(Notification(name: NSControl.textDidChangeNotification, object: field))
        let match = try #require(find(
            "browser.settings.link-routes.match",
            in: controller.view,
        ) as? BrowserActionPopUpButton)
        match.onChange(1)
        let destination = try #require(
            find("browser.settings.link-routes.destination", in: controller.view) as? BrowserActionPopUpButton,
        )
        destination.onChange(destination.numberOfItems - 1)
        #expect(preferences.linkRoutes == [BrowserLinkRoute(
            id: route.id,
            match: .contains,
            pattern: "figma.com",
            destination: .littleWindow,
            spaceTitle: route.spaceTitle,
        )])

        let remove = try #require(find(
            "browser.settings.link-routes.remove",
            in: controller.view,
        ) as? BrowserActionButton)
        remove.performClick(nil)
        #expect(preferences.linkRoutes.isEmpty)
        #expect(find("browser.settings.link-routes.remove", in: controller.view) == nil)
    }

    @Test func siteSearchesAreAddedEditedRestoredAndRemovedInProfiles() throws {
        let fixture = try Fixture()
        defer { fixture.cleanup() }
        let preferences = fixture.model.userPreferencesStore
        preferences.siteSearches = []
        let controller = fixture.controller(.profiles)
        let add = try #require(find("browser.settings.site-search.add", in: controller.view) as? BrowserActionButton)
        add.performClick(nil)
        let added = try #require(preferences.siteSearches.first)
        for (identifier, value) in [
            ("name", "Google Translate"),
            ("keyword", "@t"),
            ("url", "https://translate.google.com/?q=%s"),
        ] {
            let field = try #require(find(
                "browser.settings.site-search.\(identifier)",
                in: controller.view,
            ) as? NSTextField)
            field.stringValue = value
            controller.controlTextDidChange(Notification(name: NSControl.textDidChangeNotification, object: field))
        }
        #expect(preferences.siteSearches == [BrowserSiteSearch(
            id: added.id,
            name: "Google Translate",
            keyword: "@t",
            urlTemplate: "https://translate.google.com/?q=%s",
        )])

        let restore = try #require(find(
            "browser.settings.site-search.restore",
            in: controller.view,
        ) as? BrowserActionButton)
        restore.performClick(nil)
        #expect(preferences.siteSearches.count == BrowserSiteSearch.arcDefaults.count + 1)
        restore.performClick(nil)
        #expect(preferences.siteSearches.count == BrowserSiteSearch.arcDefaults.count + 1)

        let remove = try #require(find(
            "browser.settings.site-search.remove",
            in: controller.view,
        ) as? BrowserActionButton)
        remove.performClick(nil)
        // Restored entries get identities of their own.
        #expect(preferences.siteSearches.map(\.keyword) == BrowserSiteSearch.arcDefaults.map(\.keyword))
        #expect(Set(preferences.siteSearches.map(\.id)).isDisjoint(with: BrowserSiteSearch.arcDefaults.map(\.id)))
        let importMenu = try #require(find(
            "browser.settings.site-search.import",
            in: controller.view,
        ) as? NSPopUpButton)
        // The Chromium browsers with a profile on this Mac, in the import list's order.
        let installed = BrowserBookmarkImportSource.allCases
            .filter { $0.engine == .chromium && !$0.chromiumProfileDirectories().isEmpty }
            .map(\.browserName)
        #expect(Array(importMenu.itemTitles.dropFirst()) == installed)
    }

    @Test func advancedImportRowsOpenUnifiedImporterWithoutDuplicateArcRow() throws {
        let fixture = try Fixture()
        defer { fixture.cleanup() }
        var requestedSource: BrowserBookmarkImportSource?
        fixture.model.onImportFromBrowser = { requestedSource = $0 }

        let controller = fixture.controller(.advanced)
        #expect(find("browser.settings.import-arc-sidebar", in: controller.view) == nil)
        #expect(find("browser.settings.import-bookmarks-html", in: controller.view) as? BrowserActionButton != nil)

        let safari = try #require(find("browser.settings.import-safari", in: controller.view) as? BrowserActionButton)
        safari.performClick(nil)
        #expect(requestedSource == .safari)
    }

    private func find(_ id: String, in view: NSView) -> NSView? {
        descendants(view).first { $0.accessibilityIdentifier() == id }
    }

    private func descendants(_ view: NSView) -> [NSView] { [view] + view.subviews.flatMap(descendants) }

    private func recordingButtons(_ view: NSView) -> [NSView] {
        descendants(view)
            .filter { $0.accessibilityIdentifier().hasPrefix("browser.settings.shortcut.record.") == true }
    }

    private func waitUntil(_ predicate: () -> Bool) async throws {
        for _ in 0..<100 {
            if predicate() {
                return
            }
            try await Task.sleep(for: .milliseconds(5))
        }
        #expect(predicate())
    }
}

// MARK: - ProfileDeletionReceiver

@MainActor private final class ProfileDeletionReceiver: NSObject {
    var response: NSApplication.ModalResponse?

    @objc func chosen(_ sender: NSButton) {
        response = NSApplication.ModalResponse(rawValue: sender.tag)
    }
}

// MARK: - SettingsPasswordStore

private final class SettingsPasswordStore: BrowserPasswordStoring {
    var items = [BrowserSavedLogin: String]()

    func allLogins() -> [BrowserSavedLogin] { items.keys.sorted { $0.id < $1.id } }
    func password(for login: BrowserSavedLogin) -> String? { items[login] }
    func save(_ password: String, for login: BrowserSavedLogin) -> Bool {
        items[login] = password
        return true
    }

    func delete(_ login: BrowserSavedLogin) { items[login] = nil }
}
