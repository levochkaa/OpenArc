// BrowserBatterySaverController.swift

import Foundation
import IOKit.ps

// MARK: - BrowserPowerSourceMonitor

final class BrowserPowerSourceMonitor: BrowserBatteryStateProviding, @unchecked Sendable {
    // MARK: Internal

    private(set) var currentState = BrowserBatteryState(
        hasBattery: false,
        isUsingBatteryPower: false,
        batteryPercentage: nil,
    )

    var onStateChange: ((BrowserBatteryState) -> Void)?

    // MARK: Private

    private var runLoopSource: CFRunLoopSource?

    deinit {
        stop()
    }

    private static func readCurrentState() -> BrowserBatteryState {
        #if DEBUG
        // An isolated window can exercise the real engine and settings without changing the Mac's power source.
        let arguments = ProcessInfo.processInfo.arguments
        if arguments.contains("--no-activate"), BrowserRuntimeIdentity.suffix(arguments: arguments) != nil,
           arguments.contains("--simulate-low-battery")
        {
            return BrowserBatteryState(hasBattery: true, isUsingBatteryPower: true, batteryPercentage: 20)
        }
        #endif
        guard let snapshot = IOPSCopyPowerSourcesInfo()?.takeRetainedValue() else {
            return BrowserBatteryState(hasBattery: false, isUsingBatteryPower: false, batteryPercentage: nil)
        }

        let sourceType = IOPSGetProvidingPowerSourceType(snapshot)?
            .takeUnretainedValue() as String?
        let isUsingBatteryPower = sourceType == kIOPSBatteryPowerValue as String
        guard
            let sources = IOPSCopyPowerSourcesList(snapshot)?.takeRetainedValue() as? [CFTypeRef],
            !sources.isEmpty
        else {
            return BrowserBatteryState(
                hasBattery: false,
                isUsingBatteryPower: isUsingBatteryPower,
                batteryPercentage: nil,
            )
        }

        var totalCurrentCapacity = 0
        var totalMaxCapacity = 0
        var hasBattery = false

        for source in sources {
            guard
                let description = IOPSGetPowerSourceDescription(snapshot, source)?
                    .takeUnretainedValue() as? [String: Any],
                boolValue(from: description[kIOPSIsPresentKey as String])
            else {
                continue
            }

            hasBattery = true
            if
                let currentCapacity = description[kIOPSCurrentCapacityKey as String] as? Int,
                let maxCapacity = description[kIOPSMaxCapacityKey as String] as? Int,
                maxCapacity > 0
            {
                totalCurrentCapacity += currentCapacity
                totalMaxCapacity += maxCapacity
            }
        }

        let batteryPercentage = totalMaxCapacity > 0
            ? Int((Double(totalCurrentCapacity) / Double(totalMaxCapacity) * 100).rounded(.down))
            : nil

        return BrowserBatteryState(
            hasBattery: hasBattery,
            isUsingBatteryPower: isUsingBatteryPower,
            batteryPercentage: batteryPercentage,
        )
    }

    private static func boolValue(from value: Any?) -> Bool {
        if let value = value as? Bool {
            return value
        }

        if let value = value as? NSNumber {
            return value.boolValue
        }

        return false
    }

    func start() {
        guard runLoopSource == nil else {
            refresh()
            return
        }

        let context = Unmanaged.passUnretained(self).toOpaque()
        guard let source = IOPSNotificationCreateRunLoopSource({ context in
            guard let context else {
                return
            }

            let monitor = Unmanaged<BrowserPowerSourceMonitor>
                .fromOpaque(context)
                .takeUnretainedValue()
            monitor.refresh()
        }, context)?.takeRetainedValue() else {
            refresh()
            return
        }

        runLoopSource = source
        CFRunLoopAddSource(CFRunLoopGetMain(), source, .defaultMode)
        refresh()
    }

    func stop() {
        guard let runLoopSource else {
            return
        }

        CFRunLoopRemoveSource(CFRunLoopGetMain(), runLoopSource, .defaultMode)
        self.runLoopSource = nil
    }

    private func refresh() {
        let nextState = Self.readCurrentState()
        guard nextState != currentState else {
            return
        }

        currentState = nextState
        onStateChange?(nextState)
    }
}

extension BrowserBatterySaverController {
    convenience init(preferencesStore: BrowserUserPreferencesStore) {
        self.init(
            preferencesStore: preferencesStore,
            stateProvider: BrowserPowerSourceMonitor(),
            apply: { BrowserSetBatterySaverModeEnabled($0) },
        )
    }
}

// MARK: - BrowserShellBatterySaver

/// The attached shell owns its Chrome instance. Only its shim can apply the limit to that instance.
@objc(BrowserShellBatterySaver) @MainActor final class BrowserShellBatterySaver: NSObject {
    private static var controller: BrowserBatterySaverController?

    @objc(startWithEnabled:apply:) static func start(enabled: Bool, apply: @escaping (Bool) -> Void) {
        guard controller == nil else { return }
        let saver = BrowserBatterySaverController(
            enabled: enabled,
            stateProvider: BrowserPowerSourceMonitor(),
            apply: apply,
        )
        controller = saver
        saver.start()
    }

    @objc static func setEnabled(_ enabled: Bool) {
        controller?.setEnabled(enabled)
    }

    @objc static func stop() {
        controller?.stop()
        controller = nil
    }
}
