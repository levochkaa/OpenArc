//! ICC profiles can name a person, device, file or location. Rebuild matrix profiles from numeric color
//! tags only. Omit unsupported profiles rather than publishing arbitrary strings or vendor data.

use std::io::{Read, Write};

use flate2::{Compression, read::ZlibDecoder, write::ZlibEncoder};

const LIMIT: usize = 1024 * 1024;

pub(super) fn png(body: &[u8]) -> Option<Vec<u8>> {
    let name = body.iter().position(|byte| *byte == 0)?;
    let compressed = body.get(name + 1..)?.strip_prefix(&[0])?;
    let mut profile = Vec::new();
    ZlibDecoder::new(compressed).take(LIMIT as u64 + 1).read_to_end(&mut profile).ok()?;
    let mut encoder = ZlibEncoder::new(b"ICC\0\0".to_vec(), Compression::fast());
    encoder.write_all(&matrix(&profile)?).ok()?;
    encoder.finish().ok()
}

fn number(bytes: &[u8]) -> Option<usize> {
    Some(u32::from_be_bytes(bytes.get(..4)?.try_into().ok()?) as usize)
}

fn tag_size(tag: &[u8], data: &[u8]) -> Option<usize> {
    match (tag, data.get(..4)?) {
        (b"rXYZ" | b"gXYZ" | b"bXYZ" | b"wtpt" | b"bkpt", b"XYZ ") => Some(20),
        (b"chad", b"sf32") => Some(44),
        (b"rTRC" | b"gTRC" | b"bTRC" | b"kTRC", b"curv") => {
            let count = number(data.get(8..)?)?;
            (count <= 65536).then(|| 12 + count * 2)
        }
        (b"rTRC" | b"gTRC" | b"bTRC" | b"kTRC", b"para") => {
            let kind = u16::from_be_bytes(data.get(8..10)?.try_into().ok()?);
            Some(12 + 4 * [1, 3, 4, 5, 7].get(kind as usize)?)
        }
        _ => None,
    }
}

pub(super) fn matrix(profile: &[u8]) -> Option<Vec<u8>> {
    if profile.len() > LIMIT
        || number(profile)? != profile.len()
        || profile.get(36..40)? != b"acsp"
        || profile.get(20..24)? != b"XYZ "
    {
        return None;
    }
    let required: &[&[u8; 4]] = match &profile[16..20] {
        b"RGB " => &[b"rXYZ", b"gXYZ", b"bXYZ", b"rTRC", b"gTRC", b"bTRC", b"wtpt"],
        b"GRAY" => &[b"kTRC", b"wtpt"],
        _ => return None,
    };
    let count = number(profile.get(128..)?)?;
    if count > 256 {
        return None;
    }
    let mut tags = Vec::new();
    for entry in profile.get(132..132 + count * 12)?.as_chunks::<12>().0 {
        let tag = &entry[..4];
        let offset = number(&entry[4..])?;
        let size = number(&entry[8..])?;
        let data = profile.get(offset..offset.checked_add(size)?)?;
        if let Some(length) = tag_size(tag, data) {
            if tags.iter().any(|(key, _)| *key == tag) {
                return None;
            }
            tags.push((tag, data.get(..length)?));
        }
    }
    if !required.iter().all(|key| tags.iter().any(|(tag, _)| tag == key)) {
        return None;
    }

    let mut out = vec![0; 132 + tags.len() * 12];
    out[8..10].copy_from_slice(&profile[8..10]); // ICC version
    out[12..16].copy_from_slice(b"mntr");
    out[16..24].copy_from_slice(&profile[16..24]);
    out[24..30].copy_from_slice(&[7, 208, 0, 1, 0, 1]);
    out[36..40].copy_from_slice(b"acsp");
    out[67] = profile[67] & 3;
    out[68..80].copy_from_slice(&profile[68..80]); // PCS illuminant
    out[128..132].copy_from_slice(&(tags.len() as u32).to_be_bytes());
    for (index, (tag, data)) in tags.iter().enumerate() {
        let offset = out.len();
        let entry = &mut out[132 + index * 12..][..12];
        entry[..4].copy_from_slice(tag);
        entry[4..8].copy_from_slice(&(offset as u32).to_be_bytes());
        entry[8..].copy_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend(*data);
        out[offset + 4..offset + 8].fill(0);
        if &data[..4] == b"para" {
            out[offset + 10..offset + 12].fill(0);
        }
        out.resize(out.len().next_multiple_of(4), 0);
    }
    let length = out.len() as u32;
    out[..4].copy_from_slice(&length.to_be_bytes());
    Some(out)
}
