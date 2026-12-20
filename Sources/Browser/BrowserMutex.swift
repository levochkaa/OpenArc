// BrowserMutex.swift

import Foundation

// MARK: - BrowserMutex

/// A value behind a lock, for state several threads share: the shape of `Synchronization.Mutex`, which needs
/// macOS 15, on platforms without it.
final class BrowserMutex<Value>: @unchecked Sendable {
    private let lock = NSLock()
    private var value: Value

    init(_ value: Value) {
        self.value = value
    }

    func withLock<Result>(_ body: (inout Value) throws -> Result) rethrows -> Result {
        lock.lock()
        defer { lock.unlock() }
        return try body(&value)
    }
}

#if os(iOS)
/// A delay usable before Swift's Clock and Duration became available in iOS 16.
struct BrowserDelay: Comparable {
    static let zero = Self(nanoseconds: 0)

    let nanoseconds: UInt64

    static func seconds(_ value: Double) -> Self { Self(nanoseconds: UInt64(max(0, value) * 1_000_000_000)) }
    static func seconds(_ value: Int) -> Self { seconds(Double(value)) }
    static func milliseconds(_ value: Int) -> Self { Self(nanoseconds: UInt64(max(0, value)) * 1_000_000) }
    static func < (lhs: Self, rhs: Self) -> Bool { lhs.nanoseconds < rhs.nanoseconds }
    static func * (lhs: Self, rhs: Int) -> Self { Self(nanoseconds: lhs.nanoseconds * UInt64(rhs)) }
}

extension Task where Success == Never, Failure == Never {
    static func browserSleep(for delay: BrowserDelay) async throws { try await sleep(nanoseconds: delay.nanoseconds) }
}
#else
typealias BrowserDelay = Duration
extension Task where Success == Never, Failure == Never {
    static func browserSleep(for delay: Duration) async throws { try await sleep(for: delay) }
}
#endif
