// BrowserSystemVersion.swift

import Foundation

// MARK: - BrowserSystemVersion

/// The macOS version the app's features check, beside the compiler's `#available`, which picks the code a system can
/// run. `OPENARC_SYSTEM_VERSION=13.0` in the environment makes the app behave as on that older system (the GPUI shell
/// reads the same variable), so the paths for older systems can be checked on a newer Mac; it never raises the version.
enum BrowserSystemVersion {
    static let environmentKey = "OPENARC_SYSTEM_VERSION"

    static let current: OperatingSystemVersion = resolved(
        actual: ProcessInfo.processInfo.operatingSystemVersion,
        override: ProcessInfo.processInfo.environment[environmentKey],
    )

    /// The version features check: the system's own, or an older one the environment names.
    static func resolved(actual: OperatingSystemVersion, override: String?) -> OperatingSystemVersion {
        guard let override, let pretended = parse(override), isOlder(pretended, than: actual) else { return actual }
        return pretended
    }

    /// Whether features may use what macOS `major.minor` brought. Call it beside `#available` for the same version:
    /// `if #available(macOS 15.4, *), BrowserSystemVersion.isAtLeast(15, 4)`.
    static func isAtLeast(_ major: Int, _ minor: Int = 0, _ patch: Int = 0) -> Bool {
        !isOlder(current, than: OperatingSystemVersion(majorVersion: major, minorVersion: minor, patchVersion: patch))
    }

    /// The version a Mach-O binary of the bundle needs (an engine's framework, the GPUI shell's library) is met.
    static func canLoad(binaryAt path: String) -> Bool {
        coreMachoRunsOn(
            path: path,
            system: CoreSystemVersion(
                major: UInt32(clamping: current.majorVersion),
                minor: UInt32(clamping: current.minorVersion),
                patch: UInt32(clamping: current.patchVersion),
            ),
        )
    }

    static func parse(_ text: String) -> OperatingSystemVersion? {
        let parts = text.trimmingCharacters(in: .whitespaces).split(separator: ".", omittingEmptySubsequences: false)
        guard (1...3).contains(parts.count) else { return nil }
        let numbers = parts.compactMap { Int($0) }
        guard numbers.count == parts.count, numbers.allSatisfy({ $0 >= 0 }) else { return nil }
        return OperatingSystemVersion(
            majorVersion: numbers[0],
            minorVersion: numbers.count > 1 ? numbers[1] : 0,
            patchVersion: numbers.count > 2 ? numbers[2] : 0,
        )
    }

    private static func isOlder(_ version: OperatingSystemVersion, than other: OperatingSystemVersion) -> Bool {
        (version.majorVersion, version.minorVersion, version.patchVersion)
            < (other.majorVersion, other.minorVersion, other.patchVersion)
    }
}
