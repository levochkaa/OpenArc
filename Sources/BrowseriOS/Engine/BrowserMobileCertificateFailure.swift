// BrowserMobileCertificateFailure.swift

import Foundation
import Security

// MARK: - BrowserMobileCertificateFailure

/// What the server sent when a page failed over its certificate, a line each:
/// the site, the system's reason, whom the certificate is for and who issued
/// it. The system does not tell the server's address.
@MainActor enum BrowserMobileCertificateFailure {
    // MARK: Private

    private static let codes: Set = [
        NSURLErrorServerCertificateHasBadDate, NSURLErrorServerCertificateUntrusted,
        NSURLErrorServerCertificateHasUnknownRoot, NSURLErrorServerCertificateNotYetValid,
    ]
    private nonisolated static let longest = 120
    private nonisolated static let hidden: Set<Unicode.GeneralCategory> = [
        .control, .format, .lineSeparator, .paragraphSeparator,
    ]

    // MARK: Internal

    /// Calls back later, and only when the error carries a certificate.
    static func describe(_ error: NSError, completion: @escaping @MainActor (String) -> Void) {
        guard error.domain == NSURLErrorDomain, codes.contains(error.code),
              let value = error.userInfo[NSURLErrorFailingURLPeerTrustErrorKey] as CFTypeRef?,
              CFGetTypeID(value) == SecTrustGetTypeID()
        else { return }
        let trust = unsafeDowncast(value, to: SecTrust.self)
        let host = (error.userInfo[NSURLErrorFailingURLErrorKey] as? URL)?.host
        // The failure is known already: nothing is asked of the network again.
        SecTrustSetNetworkFetchAllowed(trust, false)
        SecTrustEvaluateAsyncWithError(trust, .main) { trust, _, reason in
            let chain = SecTrustCopyCertificateChain(trust) as? [SecCertificate] ?? []
            let names = chain.prefix(2).map { SecCertificateCopySubjectSummary($0) as String? ?? "" }
            let text = lines(
                host: host,
                reason: reason.map { CFErrorCopyDescription($0) as String },
                name: names.first,
                issuer: names.dropFirst().first,
            )
            MainActor.assumeIsolated { completion(text) }
        }
    }

    /// Whoever answered wrote the names, so they get no line breaks and no
    /// characters that turn or hide text.
    nonisolated static func lines(host: String?, reason: String?, name: String?, issuer: String?) -> String {
        var lines = [host, reason]
        // The reason often names the certificate already, but of an untrusted
        // chain it names the issuer alone.
        if let name, !name.isEmpty, reason?.contains(name) != true { lines.append("CN: " + name) }
        if let issuer, !issuer.isEmpty { lines.append("CA: " + issuer) }
        return lines.compactMap(\.self)
            .map { line in
                let plain = String(String.UnicodeScalarView(line.unicodeScalars.filter {
                    !hidden.contains($0.properties.generalCategory)
                }))
                return plain.count > longest ? plain.prefix(longest) + "…" : plain
            }
            .filter { !$0.isEmpty }
            .joined(separator: "\n")
    }
}
