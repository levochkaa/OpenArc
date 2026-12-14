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
    struct Applier: BrowserBatterySaverApplying {
        func setBatterySaverActive(_: Bool) {}
    }
    let suite = BrowserTestDefaults.suiteName("BatterySaver")
    let defaults = try #require(UserDefaults(suiteName: suite))
    defer { defaults.removePersistentDomain(forName: suite) }
    let preferences = BrowserUserPreferencesStore(userDefaults: defaults)
    preferences.batterySaverEnabled = false
    let controller = BrowserBatterySaverController(
        preferencesStore: preferences, stateProvider: PowerSource(), applier: Applier(),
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
