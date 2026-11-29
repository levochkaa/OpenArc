// BrowserChromeModel+Boosts.swift

import Foundation

// MARK: - BrowserBoostZapSession

/// Zapping in one tab's page: each clicked element joins the host's Boost.
struct BrowserBoostZapSession: Equatable {
    static let pollInterval: TimeInterval = 0.25
    /// Polls the page may miss in a row, such as while it is busy, before zapping ends.
    static let missedPollLimit = 8

    let id = UUID()
    let tabID: String
    let host: String
    var missedPolls = 0
}

// MARK: - BrowserChromeModel + Boosts

extension BrowserChromeModel {
    /// The host whose Boost the current page edits; nil for pages that are not websites.
    var currentBoostHost: String? {
        currentTab.flatMap { userPreferencesStore.boosts.editableHost(forURLString: $0.urlString) }
    }

    /// Incognito windows neither run nor edit Boosts.
    var canEditBoost: Bool {
        !isIncognito && currentBoostHost != nil
    }

    /// The current page's site, or a domain above it, has a Boost.
    var currentSiteHasBoost: Bool {
        currentTab.flatMap { userPreferencesStore.boosts.matchingBoost(forURLString: $0.urlString) } != nil
    }

    /// A Boost is adding something to the current page.
    var currentSiteHasActiveBoost: Bool {
        currentTab.flatMap { userPreferencesStore.boosts.applicableBoost(forURLString: $0.urlString) } != nil
    }

    /// The host's Boost, or an empty one that is not saved yet.
    func boost(forHost host: String) -> BrowserBoost {
        userPreferencesStore.boosts.boost(forHost: host) ?? BrowserBoost(host: host)
    }

    func updateBoost(host: String, _ change: (inout BrowserBoost) -> Void) {
        userPreferencesStore.boosts.updateBoost(host: host, change)
    }

    func removeBoost(host: String) {
        if boostZapSession?.host == host {
            stopZapping()
        }
        userPreferencesStore.boosts.removeBoost(host: host)
    }

    /// The current page's Boost, if its site or a domain above it has one.
    var currentSiteBoost: BrowserBoost? {
        currentTab.flatMap { userPreferencesStore.boosts.matchingBoost(forURLString: $0.urlString) }
    }

    /// New Boost or Edit Boost: opens the editor for the current page's site.
    @discardableResult func editCurrentSiteBoost() -> Bool {
        guard canEditBoost, let host = currentBoostHost, let onEditBoost else { return false }
        onEditBoost(host)
        return true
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
    func openBoostedSite(host: String) {
        guard !isIncognito, let url = URL(string: "https://\(host)/") else { return }
        closeLibrary()
        openURLInNewTab(url)
        onEditBoost?(host)
    }

    /// The Library's Boosts.
    @discardableResult func viewBoosts() -> Bool {
        guard librarySections.contains(.boosts) else { return false }
        openLibrary(section: .boosts)
        return true
    }

    func setBoostEnabled(host: String, _ isEnabled: Bool) {
        updateBoost(host: host) { $0.isEnabled = isEnabled }
    }

    /// A blank name goes back to the default one.
    func renameBoost(host: String, title: String) {
        let title = title.trimmingCharacters(in: .whitespacesAndNewlines)
        updateBoost(host: host) { $0.title = title.isEmpty ? nil : title }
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

    /// Lets the user click elements of the current page to hide them for the host.
    func startZapping(host: String) {
        guard let tabID = selectedTabID else { return }
        stopZapping()
        let session = BrowserBoostZapSession(tabID: tabID, host: host)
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
            self?.recordZapped(BrowserBoostScript.zapPoll(fromJSON: answer)?.picked ?? [], host: session.host)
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
        recordZapped(poll.picked, host: session.host)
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
    private func recordZapped(_ selectors: [String], host: String) {
        guard !selectors.isEmpty else { return }
        updateBoost(host: host) { boost in
            boost.zappedSelectors += selectors
            boost.isEnabled = true
        }
    }
}
