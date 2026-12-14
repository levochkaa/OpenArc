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

    private var enabled: Bool
    private let stateProvider: BrowserBatteryStateProviding
    private let apply: (Bool) -> Void

    private var isStarted = false
    private var preferencesCancellable: AnyCancellable?

    init(
        enabled: Bool,
        stateProvider: BrowserBatteryStateProviding,
        apply: @escaping (Bool) -> Void,
    ) {
        self.enabled = enabled
        self.stateProvider = stateProvider
        self.apply = apply
        stateProvider.onStateChange = { [weak self] _ in
            Task { @MainActor in
                self?.updateActiveState()
            }
        }
    }

    convenience init(
        preferencesStore: BrowserUserPreferencesStore,
        stateProvider: BrowserBatteryStateProviding,
        apply: @escaping (Bool) -> Void,
    ) {
        self.init(enabled: preferencesStore.batterySaverEnabled, stateProvider: stateProvider, apply: apply)
        self.preferencesCancellable = preferencesStore.$batterySaverEnabled.sink { [weak self] enabled in
            self?.setEnabled(enabled)
        }
    }

    deinit {
        stateProvider.stop()
    }

    func setEnabled(_ enabled: Bool) {
        self.enabled = enabled
        updateActiveState()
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

    private func updateActiveState() {
        guard isStarted else {
            return
        }

        setActive(BrowserBatterySaverPolicy.shouldActivate(
            for: stateProvider.currentState,
            isEnabledInPreferences: enabled,
        ))
    }

    private func setActive(_ isActive: Bool) {
        guard self.isActive != isActive else {
            return
        }

        self.isActive = isActive
        apply(isActive)
        if isStarted { onActiveChange?(isActive) }
    }
}
