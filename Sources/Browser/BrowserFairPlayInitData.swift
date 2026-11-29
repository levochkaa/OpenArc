// BrowserFairPlayInitData.swift

import Foundation

// MARK: - BrowserFairPlayInitData

/// Reads the key IDs from the init data FairPlay players pass to EME. The
/// Rust core (`fairplay`) reads the boxes.
enum BrowserFairPlayInitData {
    /// FairPlay's DRM system ID in `pssh` boxes.
    static let fairPlaySystemID = Data([
        0x94, 0xCE, 0x86, 0xFB, 0x07, 0xFF, 0x4F, 0x43, 0xAD, 0xB8, 0x93, 0xD2, 0xFA, 0x96, 0x8C, 0xA2,
    ])

    /// The default key IDs of the `tenc` boxes in a `{"sinf": [base64…]}` init data.
    static func sinfKeyIDs(_ data: Data) -> [Data] {
        coreFairplaySinfKeyIds(data: data)
    }

    /// The FairPlay `pssh` box among `cenc` init data's boxes.
    static func fairPlayPssh(_ data: Data) -> Data? {
        coreFairplayPssh(data: data)
    }

    /// The key IDs of a FairPlay `pssh` box: the list of a version 1 box, else
    /// the `fkri` boxes of the `fpsd` data.
    static func psshKeyIDs(_ pssh: Data) -> [Data] {
        coreFairplayPsshKeyIds(pssh: pssh)
    }
}
