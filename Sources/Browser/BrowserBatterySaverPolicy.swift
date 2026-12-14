// BrowserBatterySaverPolicy.swift

import Combine
import Foundation

// MARK: - BrowserBatteryState

struct BrowserBatteryState: Equatable {
    let hasBattery: Bool
    let isUsingBatteryPower: Bool
    let batteryPercentage: Int?
}

// MARK: - BrowserBatterySaverPolicy

enum BrowserBatterySaverPolicy {
    static let lowBatteryThresholdPercent = 20

    static func shouldActivate(
        for state: BrowserBatteryState,
        isEnabledInPreferences: Bool,
    ) -> Bool {
        guard
            isEnabledInPreferences,
            state.hasBattery,
            state.isUsingBatteryPower,
            let batteryPercentage = state.batteryPercentage
        else {
            return false
        }

        return batteryPercentage <= lowBatteryThresholdPercent
    }
}

// MARK: - BrowserBatterySaverApplying

protocol BrowserBatterySaverApplying: Sendable {
    func setBatterySaverActive(_ isActive: Bool)
}

// MARK: - BrowserBatteryStateProviding

protocol BrowserBatteryStateProviding: AnyObject, Sendable {
    var currentState: BrowserBatteryState { get }
    var onStateChange: ((BrowserBatteryState) -> Void)? { get set }

    func start()
    func stop()
}

// MARK: - BrowserBatterySaverController

@MainActor final class BrowserBatterySaverController {
    // MARK: Internal

    private(set) var isActive = false
    var onActiveChange: ((Bool) -> Void)?

    // MARK: Private

    private let preferencesStore: BrowserUserPreferencesStore
    private let stateProvider: BrowserBatteryStateProviding
    private let applier: BrowserBatterySaverApplying

    private var isStarted = false
    private var preferencesCancellable: AnyCancellable?

    init(
        preferencesStore: BrowserUserPreferencesStore,
        stateProvider: BrowserBatteryStateProviding,
        applier: BrowserBatterySaverApplying,
    ) {
        self.preferencesStore = preferencesStore
        self.stateProvider = stateProvider
        self.applier = applier

        stateProvider.onStateChange = { [weak self] state in
            Task { @MainActor in
                self?.handlePowerStateChange(state)
            }
        }
        self.preferencesCancellable = preferencesStore.$batterySaverEnabled.sink { [weak self] enabled in
            // @Published sends the new value before the store's getter changes.
            self?.updateActiveState(enabled: enabled)
        }
    }

    deinit {
        stateProvider.stop()
    }

    func start() {
        guard !isStarted else {
            return
        }

        isStarted = true
        stateProvider.start()
        updateActiveState()
    }

    func stop() {
        guard isStarted else {
            return
        }

        isStarted = false
        stateProvider.stop()
        setActive(false)
    }

    private func handlePowerStateChange(_: BrowserBatteryState) {
        updateActiveState()
    }

    private func updateActiveState(enabled: Bool? = nil) {
        guard isStarted else {
            return
        }

        setActive(BrowserBatterySaverPolicy.shouldActivate(
            for: stateProvider.currentState,
            isEnabledInPreferences: enabled ?? preferencesStore.batterySaverEnabled,
        ))
    }

    private func setActive(_ isActive: Bool) {
        guard self.isActive != isActive else {
            return
        }

        self.isActive = isActive
        applier.setBatterySaverActive(isActive)
        if isStarted { onActiveChange?(isActive) }
    }
}
