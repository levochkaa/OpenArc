//! The key IDs in the init data FairPlay players hand to Encrypted Media Extensions: `sinf` JSON for `skd`
//! streams and `cenc` boxes holding a FairPlay `pssh`.

use crate::bytes::Bytes;

/// FairPlay's DRM system ID in `pssh` boxes.
const SYSTEM_ID: [u8; 16] =
    [0x94, 0xCE, 0x86, 0xFB, 0x07, 0xFF, 0x4F, 0x43, 0xAD, 0xB8, 0x93, 0xD2, 0xFA, 0x96, 0x8C, 0xA2];

fn be32(bytes: &[u8]) -> usize {
    (bytes[0] as usize) << 24 | (bytes[1] as usize) << 16 | (bytes[2] as usize) << 8 | bytes[3] as usize
}

/// `tenc`: version and flags (4), reserved (1), crypt and skip blocks (1), protected (1), IV size (1), then the
/// 16-byte default key ID. The first `tenc` from byte 4 on.
fn tenc_key_id(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.len() < 24 {
        return None;
    }
    let index = (4..=bytes.len() - 4).find(|&index| &bytes[index..index + 4] == b"tenc")?;
    let start = index + 12;
    (start + 16 <= bytes.len()).then(|| bytes[start..start + 16].to_vec())
}

/// The default key IDs of the `tenc` boxes in a `{"sinf": [base64…]}` init data, read as `JSONSerialization` reads it.
#[uniffi::export(name = "core_fairplay_sinf_key_ids")]
pub fn sinf_key_ids(data: Bytes) -> Vec<Bytes> {
    let Some(serde_json::Value::Object(object)) = crate::foundation_json::parse(&data, false) else {
        return Vec::new();
    };
    let Some(serde_json::Value::Array(boxes)) = object.get("sinf") else { return Vec::new() };
    let Some(boxes) = boxes.iter().map(serde_json::Value::as_str).collect::<Option<Vec<_>>>() else {
        return Vec::new();
    };
    boxes
        .into_iter()
        .filter_map(crate::base64::decode)
        .filter_map(|bytes| tenc_key_id(&bytes))
        .map(Into::into)
        .collect()
}

/// The FairPlay `pssh` box among `cenc` init data's boxes.
#[uniffi::export(name = "core_fairplay_pssh")]
pub fn fairplay_pssh(data: Bytes) -> Option<Bytes> {
    let bytes: &[u8] = &data;
    let mut offset = 0;
    while offset + 32 <= bytes.len() {
        let size = be32(&bytes[offset..]);
        if size < 32 || offset + size > bytes.len() {
            return None;
        }
        if &bytes[offset + 4..offset + 8] == b"pssh" && bytes[offset + 12..offset + 28] == SYSTEM_ID {
            return Some(bytes[offset..offset + size].to_vec().into());
        }
        offset += size;
    }
    None
}

/// The key IDs of a FairPlay `pssh` box: the list of a version 1 box, else the `fkri` boxes of the `fpsd` data,
/// each a header and a 16-byte key ID, each once.
#[uniffi::export(name = "core_fairplay_pssh_key_ids")]
pub fn pssh_key_ids(pssh: Bytes) -> Vec<Bytes> {
    let bytes: &[u8] = &pssh;
    if bytes.len() < 32 {
        return Vec::new();
    }
    if bytes[8] >= 1 {
        let count = be32(&bytes[28..]);
        if count > 0 && count < 64 && 32 + count * 16 <= bytes.len() {
            return (0..count).map(|key| bytes[32 + key * 16..48 + key * 16].to_vec().into()).collect();
        }
    }
    let mut key_ids: Vec<Vec<u8>> = Vec::new();
    let mut index = 28;
    while index + 24 <= bytes.len() {
        if &bytes[index..index + 4] == b"fkri" {
            let start = index + 8;
            let key_id = bytes[start..start + 16].to_vec();
            if !key_ids.contains(&key_id) {
                key_ids.push(key_id);
            }
            index = start + 16;
        } else {
            index += 1;
        }
    }
    key_ids.into_iter().map(Into::into).collect()
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use serde_json::{Value, json};

    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    fn unhex(text: &str) -> Bytes {
        (0..text.len())
            .step_by(2)
            .map(|index| u8::from_str_radix(&text[index..index + 2], 16).unwrap())
            .collect::<Vec<_>>()
            .into()
    }

    /// The Swift reader's answers (`tests/fixtures/fairplay-cases.json.gz`); `OPENARC_FAIRPLAY_FIXTURE` names a
    /// larger file.
    #[test]
    fn key_ids_match_the_swift_reader() {
        let path = std::env::var("OPENARC_FAIRPLAY_FIXTURE")
            .map_or_else(|_| crate::manifest_dir().join("tests/fixtures/fairplay-cases.json.gz"), Into::into);
        let mut raw = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut raw).unwrap();
        let fixture: Value = serde_json::from_str(&raw).unwrap();
        let mut failures = Vec::new();
        for (case, want) in
            fixture["input"]["cases"].as_array().unwrap().iter().zip(fixture["expected"].as_array().unwrap())
        {
            let field = |name: &str| unhex(case[name].as_str().unwrap());
            let got = json!({
                "found": fairplay_pssh(field("cenc")).map(|pssh| hex(&pssh)),
                "sinf": sinf_key_ids(field("sinf")).iter().map(|key| hex(key)).collect::<Vec<_>>(),
                "keys": pssh_key_ids(field("pssh")).iter().map(|key| hex(key)).collect::<Vec<_>>(),
            });
            if got != *want {
                failures.push(format!("{case}: {got}\n  != {want}"));
            }
        }
        assert!(
            failures.is_empty(),
            "{} mismatches:\n{}",
            failures.len(),
            failures[..failures.len().min(4)].join("\n")
        );
    }
}
