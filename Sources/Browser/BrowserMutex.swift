// BrowserMutex.swift

import os

// MARK: - BrowserMutex

/// A value behind a lock, for state several threads share: the shape of `Synchronization.Mutex`, which needs
/// macOS 15, on the unfair lock macOS 13 has.
final class BrowserMutex<Value>: @unchecked Sendable {
    private let lock = OSAllocatedUnfairLock()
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
