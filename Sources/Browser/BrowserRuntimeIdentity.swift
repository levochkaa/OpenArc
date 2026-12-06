// BrowserRuntimeIdentity.swift

import Foundation

enum BrowserRuntimeIdentity {
    // MARK: Private

    private static let runtimeSuffixArgumentPrefix = "--runtime-suffix="

    // MARK: Internal

    static func suffix(arguments: [String]) -> String? {
        for argument in arguments {
            guard argument.hasPrefix(runtimeSuffixArgumentPrefix) else {
                continue
            }

            let rawSuffix = String(argument.dropFirst(runtimeSuffixArgumentPrefix.count))
            return sanitize(rawSuffix)
        }

        return nil
    }

    static func rootCacheDirectoryName(suffix: String?) -> String {
        suffix.map { "CEF-\($0)" } ?? "CEF"
    }

    static func sessionDirectoryName(suffix: String?) -> String {
        suffix.map { "Session-\($0)" } ?? "Session"
    }

    /// The keychain service a copy started with `--runtime-suffix` keeps its own items under, so a check's copy
    /// never reads the person's saved passwords, addresses or cards (which would ask for the keychain password).
    static func keychainService(
        _ service: String,
        suffix: String? = BrowserRuntimeIdentity.suffix(arguments: ProcessInfo.processInfo.arguments),
    ) -> String {
        suffix.map { "\(service).runtime-\($0)" } ?? service
    }

    private static func sanitize(_ rawSuffix: String) -> String? {
        let allowedCharacters =
            CharacterSet(charactersIn: "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_.")
        let trimmedRawSuffix = rawSuffix.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedRawSuffix.isEmpty else {
            return nil
        }

        var sanitizedSuffix = ""
        sanitizedSuffix.reserveCapacity(trimmedRawSuffix.count)
        var lastCharacterWasSeparator = false

        for scalar in trimmedRawSuffix.unicodeScalars {
            if allowedCharacters.contains(scalar) {
                sanitizedSuffix.append(Character(scalar))
                lastCharacterWasSeparator = false
                continue
            }

            guard !lastCharacterWasSeparator else {
                continue
            }

            sanitizedSuffix.append("-")
            lastCharacterWasSeparator = true
        }

        sanitizedSuffix = sanitizedSuffix.trimmingCharacters(in: CharacterSet(charactersIn: "-."))
        return sanitizedSuffix.isEmpty ? nil : sanitizedSuffix
    }
}
