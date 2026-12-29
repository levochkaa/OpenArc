// BrowserMobileCertificateFailureTests.swift

import BrowserMobileTestHost
import Foundation
import Security
import Testing

// MARK: - BrowserMobileCertificateFailureTests

@MainActor struct BrowserMobileCertificateFailureTests {
    // MARK: Private

    /// For other.example, by the issuer below. Whether it is still in date does not matter.
    private static let leaf = """
    MIIBejCCAR+gAwIBAgIUV0o8DrfZ11ZOPw/6bf7EjwLKuhswCgYIKoZIzj0EAwIwLjEWMBQGA1UECgwNT3BlbkFyYyBUZXN0czEU
    MBIGA1UEAwwLVGVzdCBJc3N1ZXIwHhcNMjYxMjI5MDY1NDI3WhcNMjgwMTIzMDY1NDI3WjAYMRYwFAYDVQQDDA1vdGhlci5leGFt
    cGxlMFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAE8ZM6X0xFj/1YGwP239ARj3uE42TnqLHG5GJhbHxwE6NdRhNe79DQqUuqU81c
    o2M+EOVhE/4qfE4Mgh0jYWzvhKMxMC8wGAYDVR0RBBEwD4INb3RoZXIuZXhhbXBsZTATBgNVHSUEDDAKBggrBgEFBQcDATAKBggq
    hkjOPQQDAgNJADBGAiEA50ZcdD1arkyz+jpsyIIxiVx141uXhdQqbEqdUl1jZssCIQDmWxNDPO5Mop7eLEhnJfd1oXThKYgDbndm
    2C8D3R4ojw==
    """

    private static let issuer = """
    MIIBkDCCATagAwIBAgIUOIkpOWRJG19lFW8km9/GZ7Caz8gwCgYIKoZIzj0EAwIwLjEWMBQGA1UECgwNT3BlbkFyYyBUZXN0czEU
    MBIGA1UEAwwLVGVzdCBJc3N1ZXIwHhcNMjYxMjI5MDY1NDI3WhcNNDYxMjI0MDY1NDI3WjAuMRYwFAYDVQQKDA1PcGVuQXJjIFRl
    c3RzMRQwEgYDVQQDDAtUZXN0IElzc3VlcjBZMBMGByqGSM49AgEGCCqGSM49AwEHA0IABG5fvNuhThjVeWbFFldw7GrNm8QXvkJe
    nc4JVA7BcYo6rYt3JZvSldwuPOd67x1lWibqK7t6wB8FeOXPIwV5vB+jMjAwMB0GA1UdDgQWBBTVdTgLtsDMu4G4CwfUmlV1XVt/
    PzAPBgNVHRMBAf8EBTADAQH/MAoGCCqGSM49BAMCA0gAMEUCIQDTfTVTC5PsvJ6kbvF3MrCrUjgXk8uJZxBuCbmFbu60XAIgZJaH
    VhhIylN7Zgq3vyZwXGBU8OmjmaMzN7K9Dwh5xjI=
    """

    // MARK: Internal

    @Test func aFailedCertificateIsNamedWithItsIssuer() async throws {
        let certificates = try [Self.leaf, Self.issuer].map { text in
            let data = try #require(Data(base64Encoded: text, options: .ignoreUnknownCharacters))
            return try #require(SecCertificateCreateWithData(nil, data as CFData))
        }
        var trust: SecTrust?
        SecTrustCreateWithCertificates(
            certificates as CFArray, SecPolicyCreateSSL(true, "www.example.com" as CFString), &trust,
        )
        let error = try NSError(domain: NSURLErrorDomain, code: NSURLErrorServerCertificateUntrusted, userInfo: [
            NSURLErrorFailingURLErrorKey: #require(URL(string: "https://www.example.com:8443/path?token=1")),
            NSURLErrorFailingURLPeerTrustErrorKey: #require(trust),
        ])
        let details = await withCheckedContinuation { continuation in
            BrowserMobileCertificateFailure.describe(error) { continuation.resume(returning: $0) }
        }
        let lines = details.split(separator: "\n")
        #expect(lines.count == 4)
        #expect(lines.first == "www.example.com")
        #expect(lines.suffix(2) == ["CN: other.example", "CA: Test Issuer"])
    }

    @Test func aServersNamesCannotBreakTheLinesOrTurnTheText() {
        let turned = BrowserMobileCertificateFailure.lines(
            host: "a.example", reason: nil, name: nil, issuer: "x\n\u{202E}y\u{2028}z",
        )
        #expect(turned == "a.example\nCA: xyz")
        let long = BrowserMobileCertificateFailure.lines(
            host: nil, reason: String(repeating: "r", count: 200), name: "", issuer: "",
        )
        #expect(long == String(repeating: "r", count: 120) + "…")
    }

    @Test func aCertificateTheReasonNamesIsNotNamedTwice() {
        let reason = "“*.example” certificate name does not match input"
        let lines = BrowserMobileCertificateFailure.lines(
            host: "a.test", reason: reason, name: "*.example", issuer: "R12",
        )
        #expect(lines == "a.test\n" + reason + "\nCA: R12")
    }

    @Test func aNewErrorDropsTheDetailsOfTheLastOne() {
        var state = BrowserMobilePageState()
        state.error = "certificate"
        state.errorDetails = "www.example.com"
        state.error = "timeout"
        #expect(state.errorDetails == nil)
    }
}
