// BrowserBatterySaverPolicyTests.swift

import Foundation
import Testing

@Test @MainActor func batterySaverReportsOnlyRealTransitionsUsingTheNewPreference() throws {
    final class PowerSource: BrowserBatteryStateProviding {
        let currentState = BrowserBatteryState(hasBattery: true, isUsingBatteryPower: true, batteryPercentage: 10)
        var onStateChange: ((BrowserBatteryState) -> Void)? {
            get { nil }
            set {}
        }

        func start() {}
        func stop() {}
    }
    let suite = BrowserTestDefaults.suiteName("BatterySaver")
    let defaults = try #require(UserDefaults(suiteName: suite))
    defer { defaults.removePersistentDomain(forName: suite) }
    let preferences = BrowserUserPreferencesStore(userDefaults: defaults)
    preferences.batterySaverEnabled = false
    var limits = [Bool]()
    let controller = BrowserBatterySaverController(
        preferencesStore: preferences, stateProvider: PowerSource(), apply: { limits.append($0) },
    )
    var transitions = [Bool]()
    controller.onActiveChange = { transitions.append($0) }
    controller.start()
    #expect(transitions.isEmpty)
    preferences.batterySaverEnabled = true
    #expect(controller.isActive)
    preferences.batterySaverEnabled = true
    preferences.batterySaverEnabled = false
    #expect(!controller.isActive)
    preferences.batterySaverEnabled = true
    controller.stop()
    #expect(!controller.isActive)
    #expect(transitions == [true, false, true])
    #expect(limits == [true, false, true, false])
}

@Test @MainActor func shellBatterySaverAppliesOnlyRealTransitions() async {
    final class Source: BrowserBatteryStateProviding, @unchecked Sendable {
        var currentState = BrowserBatteryState(hasBattery: true, isUsingBatteryPower: true, batteryPercentage: 20)
        var onStateChange: ((BrowserBatteryState) -> Void)?
        func start() {}
        func stop() {}
    }
    let source = Source()
    var limits = [Bool]()
    let saver = BrowserBatterySaverController(enabled: true, stateProvider: source) { limits.append($0) }
    saver.start()
    saver.start()
    saver.setEnabled(true)
    #expect(limits == [true])
    saver.setEnabled(false)
    saver.setEnabled(false)
    saver.setEnabled(true)
    #expect(limits == [true, false, true])
    source.currentState = BrowserBatteryState(hasBattery: true, isUsingBatteryPower: false, batteryPercentage: 20)
    source.onStateChange?(source.currentState)
    await Task { @MainActor in }.value
    #expect(limits == [true, false, true, false])
    saver.stop()
    source.currentState = BrowserBatteryState(hasBattery: true, isUsingBatteryPower: true, batteryPercentage: 10)
    source.onStateChange?(source.currentState)
    await Task { @MainActor in }.value
    #expect(limits == [true, false, true, false])
}

@Test func batterySaverPolicyActivatesAtTwentyPercentOnBatteryPower() {
    let state = BrowserBatteryState(
        hasBattery: true,
        isUsingBatteryPower: true,
        batteryPercentage: 20,
    )

    #expect(BrowserBatterySaverPolicy.shouldActivate(
        for: state,
        isEnabledInPreferences: true,
    ))
}

@Test func batterySaverPolicyDoesNotActivateAboveThreshold() {
    let state = BrowserBatteryState(
        hasBattery: true,
        isUsingBatteryPower: true,
        batteryPercentage: 21,
    )

    #expect(!BrowserBatterySaverPolicy.shouldActivate(
        for: state,
        isEnabledInPreferences: true,
    ))
}

@Test func batterySaverPolicyRequiresBatteryPowerAndEnabledPreference() {
    let pluggedInState = BrowserBatteryState(
        hasBattery: true,
        isUsingBatteryPower: false,
        batteryPercentage: 10,
    )
    let noBatteryState = BrowserBatteryState(
        hasBattery: false,
        isUsingBatteryPower: true,
        batteryPercentage: 10,
    )
    let unknownPercentageState = BrowserBatteryState(
        hasBattery: true,
        isUsingBatteryPower: true,
        batteryPercentage: nil,
    )

    #expect(!BrowserBatterySaverPolicy.shouldActivate(
        for: pluggedInState,
        isEnabledInPreferences: true,
    ))
    #expect(!BrowserBatterySaverPolicy.shouldActivate(
        for: noBatteryState,
        isEnabledInPreferences: true,
    ))
    #expect(!BrowserBatterySaverPolicy.shouldActivate(
        for: unknownPercentageState,
        isEnabledInPreferences: true,
    ))
    #expect(!BrowserBatterySaverPolicy.shouldActivate(
        for: BrowserBatteryState(hasBattery: true, isUsingBatteryPower: true, batteryPercentage: 10),
        isEnabledInPreferences: false,
    ))
}
