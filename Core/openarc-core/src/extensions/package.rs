//! Checks of downloaded extension packages: a Chrome Web Store CRX3 and its signatures, and a Firefox
//! add-on's checksum. The platform verifies the signatures and hashes the add-on.
//!
//! A CRX3 file is a protobuf header with signatures, then a ZIP archive. Signatures cover
//! `"CRX3 SignedData\0"`, the length of the signed header data as a little-endian `u32`, the signed header
//! data and the archive. The signed header data holds the extension's ID: the first 16 bytes of the SHA-256 of
//! the publisher's public key.

use std::sync::Arc;

use sha2::{Digest, Sha256};

use crate::bytes::Bytes;
use crate::extensions::manifest::split_characters;
use crate::import::foundation::lowercased;
use crate::sync::text::same;

/// SHA-256 of the Chrome Web Store's key, which signs every package the store serves.
const WEB_STORE_KEY_HASH: [u8; 32] = [
    0x61, 0xF7, 0xF2, 0xA6, 0xBF, 0xCF, 0x74, 0xCD, 0x0B, 0xC1, 0xFE, 0x24, 0x97, 0xCC, 0x9B, 0x04, 0x25, 0x4C, 0x65,
    0x8F, 0x79, 0xF2, 0x14, 0x53, 0x92, 0x86, 0x7E, 0xA8, 0x36, 0x63, 0x67, 0xCF,
];

const MAGIC: &[u8] = b"Cr24";
const SIGNATURE_PREFIX: &[u8] = b"CRX3 SignedData\0";
const ZIP_MAGIC: &[u8] = &[0x50, 0x4B, 0x03, 0x04];

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum CoreExtensionPackageError {
    #[error("not a CRX package")]
    NotCrx,
    #[error("CRX format {version}")]
    UnsupportedCrxVersion { version: u32 },
    #[error("malformed header")]
    MalformedHeader,
    #[error("no signed data")]
    MissingSignedData,
    #[error("the package is {found}, not {expected}")]
    IdMismatch { expected: String, found: String },
    #[error("no publisher proof")]
    MissingPublisherProof,
    #[error("no store proof")]
    MissingStoreProof,
    #[error("bad signature")]
    BadSignature,
    #[error("no ZIP archive")]
    NotZip,
    #[error("unsupported hash {algorithm}")]
    UnsupportedHash { algorithm: String },
    #[error("hash mismatch")]
    HashMismatch,
}

/// Signature checks the platform makes with its own cryptography, given the SHA-256 digest of the signed
/// message. Keys are DER `SubjectPublicKeyInfo`; signatures are PKCS #1 v1.5 for RSA and DER ECDSA P-256.
#[uniffi::export(with_foreign)]
pub trait CoreSignatureVerifier: Send + Sync {
    fn verify_rsa(&self, key: Bytes, signature: Bytes, digest: Bytes) -> bool;
    fn verify_ecdsa(&self, key: Bytes, signature: Bytes, digest: Bytes) -> bool;
}

/// A verified package.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreCrxPackage {
    pub extension_id: String,
    /// Where the ZIP archive starts in the package; it runs to the end.
    pub archive_offset: u64,
}

#[uniffi::export(name = "core_crx_web_store_key_hash")]
pub fn web_store_key_hash() -> Bytes {
    Bytes(WEB_STORE_KEY_HASH.to_vec())
}

// MARK: - Protobuf

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreProtobufValue {
    Varint { value: u64 },
    Bytes { value: Bytes },
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreProtobufField {
    pub number: u64,
    pub value: CoreProtobufValue,
}

enum Value<'a> {
    Varint,
    Bytes(&'a [u8]),
}

fn varint(bytes: &[u8], index: &mut usize) -> Result<u64, CoreExtensionPackageError> {
    let (mut result, mut shift) = (0_u64, 0_u32);
    while *index < bytes.len() && shift < 64 {
        let byte = bytes[*index];
        *index += 1;
        result |= u64::from(byte & 0x7F) << shift;
        if byte < 0x80 {
            return Ok(result);
        }
        shift += 7;
    }
    Err(CoreExtensionPackageError::MalformedHeader)
}

/// The fields of one protobuf message: varints and length-delimited values; fixed-width ones are skipped.
fn fields(bytes: &[u8]) -> Result<Vec<(u64, Value<'_>, u64)>, CoreExtensionPackageError> {
    let mut index = 0;
    let mut fields = Vec::new();
    while index < bytes.len() {
        let key = varint(bytes, &mut index)?;
        let number = key >> 3;
        match key & 7 {
            0 => fields.push((number, Value::Varint, varint(bytes, &mut index)?)),
            2 => {
                let length = varint(bytes, &mut index)?;
                let end = usize::try_from(length)
                    .ok()
                    .filter(|length| *length <= bytes.len() - index)
                    .ok_or(CoreExtensionPackageError::MalformedHeader)?
                    + index;
                fields.push((number, Value::Bytes(&bytes[index..end]), 0));
                index = end;
            }
            1 if index + 8 <= bytes.len() => index += 8,
            5 if index + 4 <= bytes.len() => index += 4,
            _ => return Err(CoreExtensionPackageError::MalformedHeader),
        }
    }
    Ok(fields)
}

#[uniffi::export(name = "core_protobuf_fields")]
pub fn protobuf_fields(bytes: Bytes) -> Result<Vec<CoreProtobufField>, CoreExtensionPackageError> {
    Ok(fields(&bytes)?
        .into_iter()
        .map(|(number, value, varint)| CoreProtobufField {
            number,
            value: match value {
                Value::Varint => CoreProtobufValue::Varint { value: varint },
                Value::Bytes(bytes) => CoreProtobufValue::Bytes { value: Bytes(bytes.to_vec()) },
            },
        })
        .collect())
}

fn bytes_fields(bytes: &[u8]) -> Result<impl Iterator<Item = (u64, &[u8])>, CoreExtensionPackageError> {
    Ok(fields(bytes)?.into_iter().filter_map(|(number, value, _)| match value {
        Value::Bytes(bytes) => Some((number, bytes)),
        Value::Varint => None,
    }))
}

// MARK: - CRX

/// Each half byte of the bytes as a letter from `a` to `p`.
fn encoded_id(bytes: &[u8]) -> String {
    bytes.iter().flat_map(|byte| [byte >> 4, byte & 0x0F]).map(|half| char::from(b'a' + half)).collect()
}

/// The extension ID of a public key: the first 16 bytes of its SHA-256 as letters.
#[uniffi::export(name = "core_crx_extension_id")]
pub fn extension_id(public_key: Bytes) -> String {
    encoded_id(&Sha256::digest(&public_key)[..16])
}

struct Proof<'a> {
    key: &'a [u8],
    signature: &'a [u8],
    is_rsa: bool,
}

fn little_endian_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([bytes[offset], bytes[offset + 1], bytes[offset + 2], bytes[offset + 3]])
}

/// Parses and verifies a package. The publisher's proofs, whose keys hash to the ID in the signed data, must
/// all verify; so must the store's when `store_key_hash` is set.
#[uniffi::export(name = "core_crx_verify")]
pub fn verify(
    data: Bytes,
    expected_id: Option<String>,
    store_key_hash: Option<Bytes>,
    verifier: Arc<dyn CoreSignatureVerifier>,
) -> Result<CoreCrxPackage, CoreExtensionPackageError> {
    if data.len() < 12 || &data[..4] != MAGIC {
        return Err(CoreExtensionPackageError::NotCrx);
    }
    let version = little_endian_u32(&data, 4);
    if version != 3 {
        return Err(CoreExtensionPackageError::UnsupportedCrxVersion { version });
    }
    let header_size = little_endian_u32(&data, 8) as usize;
    if header_size > data.len() - 12 {
        return Err(CoreExtensionPackageError::MalformedHeader);
    }
    let header = &data[12..12 + header_size];
    let archive = &data[12 + header_size..];
    if !archive.starts_with(ZIP_MAGIC) {
        return Err(CoreExtensionPackageError::NotZip);
    }

    let mut rsa = Vec::new();
    let mut ecdsa = Vec::new();
    let mut signed_header_data = None;
    for (number, value) in bytes_fields(header)? {
        match number {
            2 | 3 => {
                let (mut key, mut signature) = (None, None);
                for (part, value) in bytes_fields(value)? {
                    match part {
                        1 => key = Some(value),
                        2 => signature = Some(value),
                        _ => {}
                    }
                }
                let (Some(key), Some(signature)) = (key, signature) else {
                    return Err(CoreExtensionPackageError::MalformedHeader);
                };
                let proof = Proof { key, signature, is_rsa: number == 2 };
                if number == 2 { rsa.push(proof) } else { ecdsa.push(proof) }
            }
            10000 => signed_header_data = Some(value),
            _ => {}
        }
    }
    let signed_header_data = signed_header_data.ok_or(CoreExtensionPackageError::MissingSignedData)?;
    let crx_id = bytes_fields(signed_header_data)?
        .filter(|(number, _)| *number == 1)
        .last()
        .map(|(_, value)| value)
        .filter(|id| id.len() == 16)
        .ok_or(CoreExtensionPackageError::MissingSignedData)?;
    let extension_id = encoded_id(crx_id);
    if let Some(expected) = expected_id
        && !same(&expected, &extension_id)
    {
        return Err(CoreExtensionPackageError::IdMismatch { expected, found: extension_id });
    }

    let digest = std::cell::OnceCell::new();
    let digest = || {
        digest
            .get_or_init(|| {
                let mut message = Sha256::new();
                message.update(SIGNATURE_PREFIX);
                message.update(u32::try_from(signed_header_data.len()).unwrap_or(u32::MAX).to_le_bytes());
                message.update(signed_header_data);
                message.update(archive);
                Bytes(message.finalize().to_vec())
            })
            .clone()
    };

    // An RSA proof whose key also signs an ECDSA proof is checked as RSA, as the key's first proof was.
    let proofs: Vec<&Proof> = rsa.iter().chain(&ecdsa).collect();
    let checks = |proofs: Vec<&&Proof>, missing: CoreExtensionPackageError| {
        if proofs.is_empty() {
            return Err(missing);
        }
        for proof in proofs {
            let is_rsa = proof.is_rsa || rsa.iter().any(|other| other.key == proof.key);
            let (key, signature) = (Bytes(proof.key.to_vec()), Bytes(proof.signature.to_vec()));
            let valid = if is_rsa {
                verifier.verify_rsa(key, signature, digest())
            } else {
                verifier.verify_ecdsa(key, signature, digest())
            };
            if !valid {
                return Err(CoreExtensionPackageError::BadSignature);
            }
        }
        Ok(())
    };
    checks(
        proofs.iter().filter(|proof| Sha256::digest(proof.key)[..16] == *crx_id).collect(),
        CoreExtensionPackageError::MissingPublisherProof,
    )?;
    if let Some(store_key_hash) = store_key_hash {
        checks(
            proofs.iter().filter(|proof| Sha256::digest(proof.key)[..] == store_key_hash[..]).collect(),
            CoreExtensionPackageError::MissingStoreProof,
        )?;
    }
    Ok(CoreCrxPackage { extension_id, archive_offset: 12 + header_size as u64 })
}

// MARK: - XPI

/// Checks a Firefox add-on against AMO's checksum of it, `sha256:<hex>`. `digest` is the download's SHA-256,
/// which the platform computes.
#[uniffi::export(name = "core_xpi_verify_checksum")]
pub fn verify_checksum(digest: Bytes, hash: String) -> Result<(), CoreExtensionPackageError> {
    let parts = split_characters(&hash, ":", 1, true);
    let [algorithm, expected] = parts.as_slice() else {
        return Err(CoreExtensionPackageError::UnsupportedHash { algorithm: hash });
    };
    if !same(&lowercased(algorithm), "sha256") {
        return Err(CoreExtensionPackageError::UnsupportedHash { algorithm: algorithm.clone() });
    }
    let digest: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    if !same(&digest, &lowercased(expected)) {
        return Err(CoreExtensionPackageError::HashMismatch);
    }
    Ok(())
}
