// BrowserChromeModel+Boosts.swift

import Foundation

// MARK: - BrowserBoostZapSession

/// Zapping in one tab's page: each clicked element joins one of the host's Boosts.
struct BrowserBoostZapSession: Equatable {
    static let pollInterval: TimeInterval = 0.25
    /// Polls the page may miss in a row, such as while it is busy, before zapping ends.
    static let missedPollLimit = 8

    let id = UUID()
    let tabID: String
    let boostID: String
    let host: String
    var missedPolls = 0
}

// MARK: - BrowserBoostTarget

/// The Boost an editor works on: its identity, and the site it is for until it is saved.
struct BrowserBoostTarget: Equatable {
    let id: String
    let host: String
}

// MARK: - BrowserChromeModel + Boosts

extension BrowserChromeModel {
    /// The host whose Boost the current page edits; nil for pages that are not websites.
    var currentBoostHost: String? {
        guard !isIncognito else { return nil }
        return currentTab.flatMap { userPreferencesStore.boosts.editableHost(forURLString: $0.urlString) }
    }

    /// Incognito windows neither run nor edit Boosts.
    var canEditBoost: Bool {
        !isIncognito && currentBoostHost != nil
    }

    /// The current page's site, or a domain above it, has a Boost.
    var currentSiteHasBoost: Bool {
        !currentSiteBoosts.isEmpty
    }

    /// A Boost is adding something to the current page.
    var currentSiteHasActiveBoost: Bool {
        guard !isIncognito else { return false }
        return currentTab
            .map { !userPreferencesStore.boosts.applicableBoosts(forURLString: $0.urlString).isEmpty } ?? false
    }

    /// The Boost with `target`'s identity, or an empty one for its site that is not saved yet.
    func boost(_ target: BrowserBoostTarget) -> BrowserBoost {
        userPreferencesStore.boosts.boost(id: target.id) ?? BrowserBoost(host: target.host, syncID: target.id)
    }

    func updateBoost(_ target: BrowserBoostTarget, _ change: (inout BrowserBoost) -> Void) {
        guard !isIncognito else { return }
        userPreferencesStore.boosts.updateBoost(id: target.id, host: target.host, change)
    }

    func removeBoost(id: String) {
        guard !isIncognito else { return }
        if boostZapSession?.boostID == id {
            stopZapping()
        }
        userPreferencesStore.boosts.removeBoost(id: id)
    }

    /// The current page's Boosts: those of its site, or of the closest domain above it that has any.
    var currentSiteBoosts: [BrowserBoost] {
        guard !isIncognito else { return [] }
        return currentTab.map { userPreferencesStore.boosts.matchingBoosts(forURLString: $0.urlString) } ?? []
    }

    /// The current site's first Boost, or a new one for `host` when it has none.
    func currentSiteBoostTarget(host: String) -> BrowserBoostTarget {
        currentSiteBoosts.first.map { BrowserBoostTarget(id: $0.syncID, host: $0.host) }
            ?? BrowserBoostTarget(id: UUID().uuidString, host: host)
    }

    /// Edit Boost: opens the editor on the current site's first Boost, or a new one when it has none.
    @discardableResult func editCurrentSiteBoost() -> Bool {
        guard canEditBoost, let host = currentBoostHost, let onEditBoost else { return false }
        onEditBoost(currentSiteBoostTarget(host: host))
        return true
    }

    /// Whether Customize Page… can open the Boost editor for a tab's site.
    func canCustomizePage(ofTabID tabID: String) -> Bool {
        !isIncognito && tabs.first { $0.id == tabID }
            .flatMap { userPreferencesStore.boosts.editableHost(forURLString: $0.urlString) } != nil
    }

    /// Customize Page…: shows the tab and opens the Boost editor for its site, which belongs to the shown page.
    func customizePage(ofTabID tabID: String) {
        guard canCustomizePage(ofTabID: tabID), let tab = tabs.first(where: { $0.id == tabID }) else { return }
        // Reopening a dormant pin or Favorite assigns a new engine ID.
        selectTab(id: tabID)
        guard currentTab?.syncID == tab.syncID else { return }
        editCurrentSiteBoost()
    }

    /// New Boost: one more Boost for the current site, beside those it has.
    @discardableResult func newCurrentSiteBoost() -> Bool {
        guard canEditBoost, let host = currentBoostHost, let onEditBoost else { return false }
        onEditBoost(BrowserBoostTarget(id: UUID().uuidString, host: host))
        return true
    }

    /// Opens the editor on one Boost of the current site.
    func editBoost(id: String) {
        guard !isIncognito, let boost = userPreferencesStore.boosts.boost(id: id) else { return }
        onEditBoost?(BrowserBoostTarget(id: boost.syncID, host: boost.host))
    }

    /// Whether the editor of `host` still belongs to the current page: a page
    /// of another site closes it, a page that is not a website yet keeps it.
    func currentPageKeepsBoostEditor(host: String) -> Bool {
        guard !isIncognito else { return false }
        guard let urlString = currentTab?.urlString,
              let pageHost = BrowserBoost.host(ofURLString: urlString)
        else { return true }
        return BrowserBoost.candidateHosts(forHost: pageHost).contains(host)
            || userPreferencesStore.boosts.editableHost(forURLString: urlString) == host
    }

    /// Opens the site of a Boost in a new tab with its editor.
    func openBoostedSite(id: String) {
        guard !isIncognito, let boost = userPreferencesStore.boosts.boost(id: id),
              let url = URL(string: "https://\(boost.host)/")
        else { return }
        closeLibrary()
        openURLInNewTab(url)
        onEditBoost?(BrowserBoostTarget(id: boost.syncID, host: boost.host))
    }

    /// The Library's Boosts.
    /// The window's Library lists the Boosts; an installed site's window has none.
    var canViewBoosts: Bool {
        librarySections.contains(.boosts)
    }

    @discardableResult func viewBoosts() -> Bool {
        guard canViewBoosts else { return false }
        openLibrary(section: .boosts)
        return true
    }

    func setBoostEnabled(id: String, _ isEnabled: Bool) {
        guard !isIncognito, let boost = userPreferencesStore.boosts.boost(id: id) else { return }
        updateBoost(BrowserBoostTarget(id: id, host: boost.host)) { $0.isEnabled = isEnabled }
    }

    /// A blank name goes back to the default one.
    func renameBoost(_ target: BrowserBoostTarget, title: String) {
        let title = title.trimmingCharacters(in: .whitespacesAndNewlines)
        updateBoost(target) { $0.title = title.isEmpty ? nil : title }
    }

    /// Open pages take the new boosts: a changed stylesheet is replaced in
    /// place, changed JavaScript reloads the page.
    func applyBoostChange(from old: [BrowserBoost], to new: [BrowserBoost]) {
        guard !isIncognito else { return }
        let refreshes = BrowserBoostRefresh.refreshes(forURLStrings: tabs.map(\.urlString), from: old, to: new)
        for (tab, refresh) in zip(tabs, refreshes) {
            switch refresh {
            case .none:
                break
            case .restyle(let script):
                evaluateJavaScript(script, inTabWithID: tab.id) { _ in }
            case .reload:
                evaluateJavaScript("location.reload(); undefined", inTabWithID: tab.id) { _ in }
            }
        }
    }

    // MARK: Zapping

    /// Lets the user click elements of the current page to hide them with one of its site's Boosts.
    func startZapping(_ target: BrowserBoostTarget) {
        guard let tabID = selectedTabID else { return }
        stopZapping()
        let session = BrowserBoostZapSession(tabID: tabID, boostID: target.id, host: target.host)
        boostZapSession = session
        evaluateJavaScript(BrowserBoostScript.zapStartScript, inTabWithID: tabID) { [weak self] answer in
            guard let self, boostZapSession?.id == session.id else { return }
            guard answer == "started" || answer == "active" else {
                boostZapSession = nil
                return
            }
            scheduleZapPoll(session.id)
        }
    }

    /// Ends zapping, keeping what was clicked so far.
    func stopZapping() {
        guard let session = boostZapSession else { return }
        boostZapSession = nil
        evaluateJavaScript(BrowserBoostScript.zapStopScript, inTabWithID: session.tabID) { [weak self] answer in
            self?.recordZapped(
                BrowserBoostScript.zapPoll(fromJSON: answer)?.picked ?? [],
                in: BrowserBoostTarget(id: session.boostID, host: session.host),
            )
        }
    }

    /// A poll's answer: the elements clicked since the last one, and whether
    /// zapping ended in the page, by Escape or by leaving it.
    func handleZapPoll(_ answer: String?, sessionID: UUID) {
        guard var session = boostZapSession, session.id == sessionID else { return }
        guard let poll = BrowserBoostScript.zapPoll(fromJSON: answer) else {
            session.missedPolls += 1
            if session.missedPolls >= BrowserBoostZapSession.missedPollLimit {
                boostZapSession = nil
            } else {
                boostZapSession = session
                scheduleZapPoll(sessionID)
            }
            return
        }
        recordZapped(poll.picked, in: BrowserBoostTarget(id: session.boostID, host: session.host))
        guard boostZapSession?.id == sessionID else { return }
        if poll.done {
            boostZapSession = nil
            return
        }
        if session.missedPolls > 0 {
            session.missedPolls = 0
            boostZapSession = session
        }
        scheduleZapPoll(sessionID)
    }

    private func scheduleZapPoll(_ sessionID: UUID) {
        DispatchQueue.main.asyncAfter(deadline: .now() + BrowserBoostZapSession.pollInterval) { [weak self] in
            self?.pollZap(sessionID)
        }
    }

    private func pollZap(_ sessionID: UUID) {
        guard let session = boostZapSession, session.id == sessionID else { return }
        // Zapping belongs to the page it started in.
        guard selectedTabID == session.tabID else {
            stopZapping()
            return
        }
        evaluateJavaScript(BrowserBoostScript.zapPollScript, inTabWithID: session.tabID) { [weak self] answer in
            self?.handleZapPoll(answer, sessionID: sessionID)
        }
    }

    /// Zapped elements stay hidden, so their Boost turns on.
    private func recordZapped(_ selectors: [String], in target: BrowserBoostTarget) {
        guard !selectors.isEmpty else { return }
        updateBoost(target) { boost in
            boost.zappedSelectors += selectors
            boost.isEnabled = !boost.holdsScript
        }
    }
}

// MARK: - BrowserChromeModel + Boost links

extension BrowserChromeModel {
    /// Share Boost…: the Boost as its link shares it.
    func boostShareDocument(id: String) -> BrowserShareDocument? {
        guard windowMode == .normal, let boost = userPreferencesStore.boosts.boost(id: id),
              boost.hasContent else { return nil }
        return BrowserShareDocument(
            kind: .boost,
            sourceID: id,
            title: boost.displayTitle(defaultTitle: boost.host),
            json: coreBoostShareRequest(boost: boost.core),
            host: boost.host,
            hasJavaScript: !boost.javaScript.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
        )
    }

    /// Adds a shared Boost as a new one, on, with its JavaScript only when `keepsJavaScript`. Returns its identity.
    @discardableResult func addSharedBoost(json: String, keepsJavaScript: Bool) -> String? {
        guard windowMode == .normal,
              let core = coreBoostFromShare(
                  boostJson: json,
                  syncId: UUID().uuidString,
                  keepsJavaScript: keepsJavaScript,
              )
        else { return nil }
        let boost = BrowserBoost(core)
        updateBoost(BrowserBoostTarget(id: boost.syncID, host: boost.host)) { $0 = boost }
        guard let installed = userPreferencesStore.boosts.boost(id: boost.syncID) else { return nil }
        noteAction(BrowserAppLanguage.localized(
            "browser.toast.boost_installed",
            value: "Boost installed!",
            comment: "A shared Boost was added.",
        ))
        return installed.syncID
    }

    /// Shuffle: a random tint and another font for the Boost, as one change.
    func shuffleBoost(_ target: BrowserBoostTarget, seed: UInt64 = .random(in: .min ... .max)) {
        guard !isIncognito else { return }
        updateBoost(target) { boost in
            var shuffled = BrowserBoost(coreBoostShuffled(boost: boost.core, seed: seed))
            shuffled.isEnabled = !boost.holdsScript
            boost = shuffled
        }
    }
}
