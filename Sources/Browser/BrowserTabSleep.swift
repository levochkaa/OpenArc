// BrowserTabSleep.swift

import AppKit
import Foundation

// MARK: - BrowserMemoryPressure

/// The system's memory pressure, as the kernel reports it to the app. `OPENARC_MEMORY_PRESSURE_FILE` names a file
/// whose word (`normal`, `warning`, `critical`) stands in for it, so a check can play pressure on one copy alone.
@MainActor final class BrowserMemoryPressure {
    static let shared = BrowserMemoryPressure()

    private var reported = CoreMemoryPressure.normal
    private let source = DispatchSource.makeMemoryPressureSource(
        eventMask: [.normal, .warning, .critical],
        queue: .main,
    )
    private let overrideFile = ProcessInfo.processInfo.environment["OPENARC_MEMORY_PRESSURE_FILE"]

    var level: CoreMemoryPressure {
        if let overrideFile {
            let word = (try? String(contentsOfFile: overrideFile, encoding: .utf8))?
                .trimmingCharacters(in: .whitespacesAndNewlines)
            switch word {
            case "warning": return .warning
            case "critical": return .critical
            default: return .normal
            }
        }
        return reported
    }

    private init() {
        source.setEventHandler { [weak self] in
            MainActor.assumeIsolated {
                guard let self else { return }
                let event = self.source.data
                self.reported = event.contains(.critical) ? .critical : event.contains(.warning) ? .warning : .normal
            }
        }
        source.activate()
    }
}

// MARK: - BrowserTabSleepState

/// What a window keeps of its sleeping tabs between the planner's turns.
@MainActor final class BrowserTabSleepState {
    var timer: Timer?
    /// Each tab's latest CPU samples, the oldest first.
    var cpuSamples = [String: [Double]]()
    /// Each renderer's CPU time when last sampled.
    var lastUsage = [Int32: (usage: BrowserTaskManagerSampler.Usage, at: Date)]()
    var frozenTabIDs = Set<String>()
    /// Tabs that gave up their page under memory pressure; the rows dim.
    var unloadedTabIDs = Set<String>()
    /// What each unloaded page kept (scroll, form fields), by the tab's sync identity.
    var keptStates = [String: (profile: String?, state: String)]()
    /// Pages loading again that get their kept state once loaded, by tab.
    var pendingRestores = [String: (profile: String?, state: String)]()
}

// MARK: - BrowserChromeModel

/// Settings ▸ Advanced ▸ Performance: background tabs unload under memory pressure and freeze while they burn the
/// CPU; the Rust core (`tab_sleep`) plans which, this window does it.
extension BrowserChromeModel {
    /// Whether a tab sleeps: unloaded or frozen. Its row dims.
    func isTabAsleep(_ id: String) -> Bool {
        tabSleep.unloadedTabIDs.contains(id) || tabSleep.frozenTabIDs.contains(id)
    }

    /// Starts the planner's turns in a window of the profile; each turn reads the settings.
    func updateTabSleepTimer() {
        let wanted = !isIncognito && !isWebApp
        if wanted, tabSleep.timer == nil {
            _ = BrowserMemoryPressure.shared
            tabSleep.timer = Timer.scheduledTimer(
                withTimeInterval: coreTabSleepSampleInterval(),
                repeats: true,
            ) { [weak self] timer in
                guard let self else {
                    timer.invalidate()
                    return
                }
                MainActor.assumeIsolated { self.planTabSleep() }
            }
        } else if !wanted {
            tabSleep.timer?.invalidate()
            tabSleep.timer = nil
        }
    }

    /// A tab about to show runs again at once.
    func wakeTabIfFrozen(_ id: String) {
        for pane in Set(splitPaneTabIDs(forTabID: id) + [id]) where tabSleep.frozenTabIDs.remove(pane) != nil {
            setPageFrozen(false, tabID: pane)
            onTabRowsChanged?()
        }
    }

    /// A page that loaded again after it unloaded gets its scroll and form fields back.
    func restoreKeptPageStateIfNeeded(tabID: String) {
        guard let saved = tabSleep.pendingRestores.removeValue(forKey: tabID),
              let tab = tabs.first(where: { $0.id == tabID }), tab.placement != .app,
              profileDirectory(forSpaceID: tab.spaceID) == saved.profile else { return }
        tabDriver.evaluateJavaScript(coreTabSleepRestoreScript(state: saved.state), inTabWithID: tabID) { _ in }
    }

    /// The tab's page loads again where it unloaded: its kept state waits for the new page, by its new identity.
    func tabSleepWillReopen(oldID: String, newID: String, syncID: String) {
        tabSleep.unloadedTabIDs.remove(oldID)
        tabSleep.cpuSamples[oldID] = nil
        if let state = tabSleep.keptStates.removeValue(forKey: syncID) {
            tabSleep.pendingRestores[newID] = state
        }
    }

    /// Protect both the call and its source, even without a camera or microphone.
    func mediaKeepsTabAwake(_ id: String) -> Bool {
        capturingTabIDs.contains(id) || tabSharesByCapturerID[id] != nil || tabSharesByCapturerID.values.contains(id)
            || tabMediaStates[id].map { $0.isPlaying || $0.inPictureInPicture || $0.call != nil } == true
    }

    /// One turn: samples each page's CPU, asks the core what sleeps, and does it.
    func planTabSleep() {
        let ids = Set(tabs.map(\.id))
        let syncIDs = Set(tabs.map(\.syncID))
        tabSleep.keptStates = tabSleep.keptStates.filter { syncIDs.contains($0.key) }
        tabSleep.pendingRestores = tabSleep.pendingRestores.filter { ids.contains($0.key) }
        tabSleep.frozenTabIDs.formIntersection(ids)
        tabSleep.unloadedTabIDs.formIntersection(ids)
        let preferences = userPreferencesStore
        guard preferences.tabSleepUnloadEnabled || preferences.tabSleepFreezeEnabled
            || !tabSleep.frozenTabIDs.isEmpty
        else {
            tabSleep.cpuSamples = [:]
            tabSleep.lastUsage = [:]
            return
        }
        let settings = CoreSleepSettings(
            unload: preferences.tabSleepUnloadEnabled,
            freeze: preferences.tabSleepFreezeEnabled,
            exceptions: preferences.tabSleepExceptions,
        )
        let shown = Set(selectedTabID.map { splitPaneTabIDs(forTabID: $0) + [$0] } ?? [])
        let processes = tabDriver.rendererProcessIDsByTabID()
        let now = Date()
        // A renderer that also draws a shown page counts as that page's: its background tabs are not to blame.
        let shownProcesses = Set(shown.compactMap { processes[$0] })
        var percents = [Int32: Double]()
        for pid in Set(processes.values) {
            guard let usage = BrowserTaskManagerSampler.usage(of: pid) else { continue }
            let last = tabSleep.lastUsage[pid]
            percents[pid] = BrowserTaskManagerSampler.cpuPercent(
                from: last?.usage,
                to: usage,
                elapsed: last.map { now.timeIntervalSince($0.at) } ?? 0,
            )
            tabSleep.lastUsage[pid] = (usage, now)
        }
        tabSleep.lastUsage = tabSleep.lastUsage.filter { processes.values.contains($0.key) }
        var candidates = [CoreSleepTab]()
        for tab in tabs {
            let pid = processes[tab.id]
            if let pid, let percent = percents[pid] {
                var samples = tabSleep.cpuSamples[tab.id] ?? []
                samples.append(shownProcesses.contains(pid) ? 0 : percent)
                tabSleep.cpuSamples[tab.id] = Array(samples.suffix(12))
            }
            candidates.append(CoreSleepTab(
                id: tab.id,
                url: tab.urlString,
                idleSeconds: now.timeIntervalSince(tab.lastActivityAt),
                shown: shown.contains(tab.id),
                busy: tab.isLoading || mediaKeepsTabAwake(tab.id),
                hasPage: tab.placement != .app && tab.creationState == .ready && !hasNoPage(tab.id)
                    && !closingTabIDs.contains(tab.id) && tab.urlString.hasPrefix("http"),
                cpu: pid == nil ? [] : tabSleep.cpuSamples[tab.id] ?? [],
                frozen: tabSleep.frozenTabIDs.contains(tab.id),
            ))
        }
        tabSleep.cpuSamples = tabSleep.cpuSamples.filter { processes[$0.key] != nil }
        let plan = coreTabSleepPlan(tabs: candidates, settings: settings, pressure: BrowserMemoryPressure.shared.level)
        for id in plan.thaw where tabSleep.frozenTabIDs.remove(id) != nil {
            setPageFrozen(false, tabID: id)
        }
        for id in plan.freeze {
            tabSleep.frozenTabIDs.insert(id)
            tabSleep.cpuSamples[id] = []
            setPageFrozen(true, tabID: id)
        }
        for id in plan.unload {
            unloadTabForSleep(id: id)
        }
        if !plan.thaw.isEmpty || !plan.freeze.isEmpty {
            onTabRowsChanged?()
        }
    }

    private func setPageFrozen(_ frozen: Bool, tabID: String) {
        tabDriver.executeDevTools(
            method: "Page.setWebLifecycleState",
            paramsJSON: frozen ? #"{"state":"frozen"}"# : #"{"state":"active"}"#,
            tabID: tabID,
        ) { _ in }
    }

    /// The tab gives up its page and keeps its row at its address, with the page's scroll and changed fields kept
    /// to put back when it loads again.
    private func unloadTabForSleep(id: String) {
        guard let tab = tabs.first(where: { $0.id == id }), id != selectedTabID else { return }
        let profile = profileDirectory(forSpaceID: tab.spaceID)
        let url = tab.urlString
        if tabSleep.frozenTabIDs.remove(id) != nil { setPageFrozen(false, tabID: id) }
        tabDriver.evaluateJavaScript(coreTabSleepCaptureScript(), inTabWithID: id) { [weak self] state in
            guard let self, let tab = tabs.first(where: { $0.id == id }), id != selectedTabID, !hasNoPage(id),
                  tab.urlString == url, tab.placement != .app, !tab.isLoading, !closingTabIDs.contains(id),
                  profileDirectory(forSpaceID: tab.spaceID) == profile,
                  selectedTabID.map({ !splitPaneTabIDs(forTabID: $0).contains(id) }) ?? true,
                  !mediaKeepsTabAwake(id),
                  userPreferencesStore.tabSleepUnloadEnabled,
                  !coreTabSleepIsException(url: url, exceptions: userPreferencesStore.tabSleepExceptions),
                  let state, let captured = coreTabSleepCapturedState(result: state, url: url) else { return }
            tabSleep.keptStates[tab.syncID] = (profile, captured)
            tabSleep.frozenTabIDs.remove(id)
            tabSleep.cpuSamples[id] = nil
            tabSleep.unloadedTabIDs.insert(id)
            markTabUnloadedForSleep(id: id, placement: tab.placement)
            tabDriver.closeTab(withID: id, forceClose: true)
            onTabRowsChanged?()
            persistSessionSoon()
        }
    }
}
