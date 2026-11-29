// BrowserWebExtensionPackage.swift

import CryptoKit
import Foundation
import Security

// MARK: - BrowserWebExtensionPackageError

enum BrowserWebExtensionPackageError: Error, Equatable, LocalizedError {
    case notCRX
    case unsupportedCRXVersion(UInt32)
    case malformedHeader
    case missingSignedData
    case idMismatch(expected: String, found: String)
    case missingPublisherProof
    case missingStoreProof
    case badSignature
    case notZIP
    case unsupportedHash(String)
    case hashMismatch

    var errorDescription: String? {
        switch self {
        case .notCRX: "The download is not a Chrome extension package."
        case .unsupportedCRXVersion(let version): "The extension package uses format \(version), which is not supported."
        case .malformedHeader,
             .missingSignedData: "The extension package is damaged."
        case .idMismatch: "The extension package belongs to another extension."
        case .missingPublisherProof: "The extension package is not signed by its publisher."
        case .missingStoreProof: "The extension package is not signed by the Chrome Web Store."
        case .badSignature: "The extension package's signature is not valid."
        case .notZIP: "The extension package holds no archive."
        case .unsupportedHash(let algorithm): "The add-on's checksum uses \(algorithm), which is not supported."
        case .hashMismatch: "The add-on's download does not match its checksum."
        }
    }

    init(_ error: CoreExtensionPackageError) {
        self =
            switch error {
            case .NotCrx: .notCRX
            case .UnsupportedCrxVersion(let version): .unsupportedCRXVersion(version)
            case .MalformedHeader: .malformedHeader
            case .MissingSignedData: .missingSignedData
            case .IdMismatch(let expected, let found): .idMismatch(expected: expected, found: found)
            case .MissingPublisherProof: .missingPublisherProof
            case .MissingStoreProof: .missingStoreProof
            case .BadSignature: .badSignature
            case .NotZip: .notZIP
            case .UnsupportedHash(let algorithm): .unsupportedHash(algorithm)
            case .HashMismatch: .hashMismatch
            }
    }

    /// Runs a core check, throwing its error as this one.
    static func rethrowing<T>(_ body: () throws -> T) throws -> T {
        do {
            return try body()
        } catch let error as CoreExtensionPackageError {
            throw Self(error)
        }
    }
}

// MARK: - BrowserCRXPackage

/// A CRX3 file: a protobuf header with signatures, then a ZIP archive. The
/// Rust core reads and checks it (`Core/openarc-core/src/extensions/package.rs`);
/// Security and CryptoKit verify the signatures.
struct BrowserCRXPackage {
    /// SHA-256 of the Chrome Web Store's key, which signs every package the store serves.
    static let webStoreKeyHash = coreCrxWebStoreKeyHash()

    let extensionID: String
    let archive: Data

    /// Parses and verifies a package. The publisher's proof, whose key hashes
    /// to the ID in the signed data, must verify; so must the store's proof
    /// when `storeKeyHash` is set.
    static func verify(
        _ data: Data, expectedID: String?, storeKeyHash: Data? = webStoreKeyHash,
    ) throws -> BrowserCRXPackage {
        let package = try BrowserWebExtensionPackageError.rethrowing {
            try coreCrxVerify(
                data: data, expectedId: expectedID, storeKeyHash: storeKeyHash, verifier: BrowserCRXSignatureVerifier(),
            )
        }
        return BrowserCRXPackage(
            extensionID: package.extensionId, archive: Data(data[(data.startIndex + Int(package.archiveOffset))...]),
        )
    }

    /// The extension ID of a public key: the first 16 bytes of its SHA-256,
    /// each half byte written as a letter from `a` to `p`.
    static func extensionID(forPublicKey key: Data) -> String {
        coreCrxExtensionId(publicKey: key)
    }
}

// MARK: - BrowserCRXSignatureVerifier

/// The core's signature checks over a message's SHA-256 digest, with
/// Security for RSA and CryptoKit for ECDSA.
private final class BrowserCRXSignatureVerifier: CoreSignatureVerifier {
    func verifyRsa(key: Data, signature: Data, digest: Data) -> Bool {
        guard let pkcs1 = BrowserDERReader.subjectPublicKey(key) else { return false }
        let attributes: [CFString: Any] = [
            kSecAttrKeyType: kSecAttrKeyTypeRSA,
            kSecAttrKeyClass: kSecAttrKeyClassPublic,
        ]
        guard let secKey = SecKeyCreateWithData(pkcs1 as CFData, attributes as CFDictionary, nil) else { return false }
        return SecKeyVerifySignature(
            secKey, .rsaSignatureDigestPKCS1v15SHA256, digest as CFData, signature as CFData, nil,
        )
    }

    func verifyEcdsa(key: Data, signature: Data, digest: Data) -> Bool {
        guard let publicKey = try? P256.Signing.PublicKey(derRepresentation: key),
              let ecdsa = try? P256.Signing.ECDSASignature(derRepresentation: signature) else { return false }
        return publicKey.isValidSignature(ecdsa, for: BrowserSHA256Digest(bytes: digest))
    }
}

// MARK: - BrowserSHA256Digest

/// A SHA-256 digest computed elsewhere, for CryptoKit's digest checks.
private struct BrowserSHA256Digest: Digest {
    static var byteCount: Int { 32 }

    let bytes: Data

    var description: String { "SHA256 digest: " + bytes.map { String(format: "%02x", $0) }.joined() }

    func makeIterator() -> Data.Iterator { bytes.makeIterator() }

    func withUnsafeBytes<R>(_ body: (UnsafeRawBufferPointer) throws -> R) rethrows -> R {
        try bytes.withUnsafeBytes(body)
    }
}

// MARK: - BrowserXPIChecksum

/// AMO lists each file's checksum as `sha256:<hex>`.
enum BrowserXPIChecksum {
    static func verify(_ data: Data, hash: String) throws {
        try BrowserWebExtensionPackageError.rethrowing {
            try coreXpiVerifyChecksum(digest: Data(SHA256.hash(data: data)), hash: hash)
        }
    }
}

// MARK: - BrowserProtobufReader

/// Reads the fields of one protobuf message: varints and length-delimited values.
enum BrowserProtobufReader {
    enum Value: Equatable {
        case varint(UInt64)
        case bytes(Data)
    }

    struct Field: Equatable {
        let number: Int
        let value: Value
    }

    static func fields(_ bytes: [UInt8]) throws -> [Field] {
        try BrowserWebExtensionPackageError.rethrowing { try coreProtobufFields(bytes: Data(bytes)) }.map { field in
            let value: Value =
                switch field.value {
                case .varint(let value): .varint(value)
                case .bytes(let value): .bytes(value)
                }
            return Field(number: Int(clamping: field.number), value: value)
        }
    }
}

// MARK: - BrowserDERReader

/// Just enough DER to take the key out of a SubjectPublicKeyInfo, which
/// Security reads only as PKCS #1.
enum BrowserDERReader {
    /// The BIT STRING of `SEQUENCE { SEQUENCE { algorithm }, BIT STRING }`,
    /// without its unused-bits byte.
    static func subjectPublicKey(_ spki: Data) -> Data? {
        let bytes = [UInt8](spki)
        var index = 0
        guard let outer = element(bytes, &index), outer.tag == 0x30 else { return nil }
        var inner = outer.start
        guard let algorithm = element(bytes, &inner), algorithm.tag == 0x30 else { return nil }
        inner = algorithm.end
        guard let bitString = element(bytes, &inner), bitString.tag == 0x03,
              bitString.end > bitString.start, bytes[bitString.start] == 0 else { return nil }
        return Data(bytes[(bitString.start + 1)..<bitString.end])
    }

    private static func element(_ bytes: [UInt8], _ index: inout Int) -> (tag: UInt8, start: Int, end: Int)? {
        guard index + 2 <= bytes.count else { return nil }
        let tag = bytes[index]
        var length = Int(bytes[index + 1])
        index += 2
        if length & 0x80 != 0 {
            let count = length & 0x7F
            guard count > 0, count <= 4, index + count <= bytes.count else { return nil }
            length = 0
            for _ in 0..<count {
                length = length << 8 | Int(bytes[index])
                index += 1
            }
        }
        guard length <= bytes.count - index else { return nil }
        let start = index
        index += length
        return (tag, start, index)
    }
}
