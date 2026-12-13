//! A read-only pass over a LevelDB folder: every table (`.ldb`, `.sst`) and write-ahead log (`.log`), each key's
//! newest value by sequence number, deletions applied. Nothing is opened for writing and no lock is taken, so a
//! running app that owns the folder is left alone. Blocks are plain or Snappy-compressed.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

/// The size of a write-ahead log's blocks.
const LOG_BLOCK: usize = 32 * 1024;
const LOG_HEADER: usize = 7;
const TABLE_MAGIC: u64 = 0xdb47_7524_8b80_fb57;
const FOOTER: usize = 48;
const BLOCK_TRAILER: usize = 5;

/// A key's newest value with its sequence number; `None` when it was deleted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub sequence: u64,
    pub value: Option<Vec<u8>>,
}

/// Every live key of the folder for which `wanted` holds, with its newest value and sequence number.
pub fn read_folder(folder: &Path, wanted: &dyn Fn(&[u8]) -> bool) -> HashMap<Vec<u8>, Entry> {
    let mut entries: HashMap<Vec<u8>, Entry> = HashMap::new();
    let mut add = |key: &[u8], sequence: u64, value: Option<&[u8]>| {
        if !wanted(key) || entries.get(key).is_some_and(|entry| entry.sequence >= sequence) {
            return;
        }
        entries.insert(key.to_vec(), Entry { sequence, value: value.map(<[u8]>::to_vec) });
    };
    let Ok(listing) = fs::read_dir(folder) else { return HashMap::new() };
    let mut files: Vec<_> = listing
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.path())
        .collect();
    files.sort();
    for file in files {
        let Some(extension) = file.extension().and_then(|extension| extension.to_str()) else { continue };
        if !matches!(extension, "ldb" | "sst" | "log") {
            continue;
        }
        let Ok(data) = fs::read(&file) else { continue };
        match extension {
            "ldb" | "sst" => read_table(&data, &mut add),
            "log" => read_log(&data, &mut add),
            _ => {}
        }
    }
    entries.retain(|_, entry| entry.value.is_some());
    entries
}

// MARK: - Varints

fn varint(data: &[u8], position: &mut usize) -> Option<u64> {
    let mut result = 0u64;
    for shift in (0..64).step_by(7) {
        let byte = *data.get(*position)?;
        *position += 1;
        result |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some(result);
        }
    }
    None
}

fn slice<'a>(data: &'a [u8], position: &mut usize, length: usize) -> Option<&'a [u8]> {
    let end = position.checked_add(length)?;
    let bytes = data.get(*position..end)?;
    *position = end;
    Some(bytes)
}

fn length_prefixed<'a>(data: &'a [u8], position: &mut usize) -> Option<&'a [u8]> {
    let length = usize::try_from(varint(data, position)?).ok()?;
    slice(data, position, length)
}

fn u32_at(data: &[u8], position: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(position..position + 4)?.try_into().ok()?))
}

fn u64_at(data: &[u8], position: usize) -> Option<u64> {
    Some(u64::from_le_bytes(data.get(position..position + 8)?.try_into().ok()?))
}

// MARK: - Write-ahead logs

fn read_log(data: &[u8], add: &mut impl FnMut(&[u8], u64, Option<&[u8]>)) {
    let mut record = Vec::new();
    let mut position = 0;
    while position < data.len() {
        let left_in_block = LOG_BLOCK - position % LOG_BLOCK;
        if left_in_block < LOG_HEADER {
            position += left_in_block;
            continue;
        }
        let Some(header) = data.get(position..position + LOG_HEADER) else { break };
        let length = usize::from(u16::from_le_bytes([header[4], header[5]]));
        let kind = header[6];
        let start = position + LOG_HEADER;
        let Some(payload) = data.get(start..start + length) else { break };
        position = start + length;
        match kind {
            1 => {
                read_batch(payload, add);
                record.clear();
            }
            2 => {
                record.clear();
                record.extend_from_slice(payload);
            }
            3 => record.extend_from_slice(payload),
            4 => {
                record.extend_from_slice(payload);
                read_batch(&record, add);
                record.clear();
            }
            // Zero-filled space a writer left before it stopped.
            _ => position += LOG_BLOCK - position % LOG_BLOCK,
        }
    }
}

fn read_batch(batch: &[u8], add: &mut impl FnMut(&[u8], u64, Option<&[u8]>)) {
    let (Some(first), Some(count)) = (u64_at(batch, 0), u32_at(batch, 8)) else { return };
    let mut position = 12;
    for index in 0..u64::from(count) {
        let Some(&tag) = batch.get(position) else { return };
        position += 1;
        let Some(key) = length_prefixed(batch, &mut position) else { return };
        let sequence = first.wrapping_add(index);
        match tag {
            1 => {
                let Some(value) = length_prefixed(batch, &mut position) else { return };
                add(key, sequence, Some(value));
            }
            0 => add(key, sequence, None),
            _ => return,
        }
    }
}

// MARK: - Tables

fn read_table(data: &[u8], add: &mut impl FnMut(&[u8], u64, Option<&[u8]>)) {
    let Some(footer_start) = data.len().checked_sub(FOOTER) else { return };
    if u64_at(data, data.len() - 8) != Some(TABLE_MAGIC) {
        return;
    }
    let footer = &data[footer_start..];
    let mut position = 0;
    // The meta-index handle comes first; only the index is needed.
    let (Some(_), Some(_)) = (varint(footer, &mut position), varint(footer, &mut position)) else { return };
    let (Some(offset), Some(size)) = (varint(footer, &mut position), varint(footer, &mut position)) else { return };
    let Some(index) = block(data, offset, size) else { return };
    for (_, handle) in block_entries(&index) {
        let mut position = 0;
        let (Some(offset), Some(size)) = (varint(&handle, &mut position), varint(&handle, &mut position)) else {
            continue;
        };
        let Some(contents) = block(data, offset, size) else { continue };
        for (internal_key, value) in block_entries(&contents) {
            let Some(split) = internal_key.len().checked_sub(8) else { continue };
            let Some(trailer) = u64_at(&internal_key, split) else { continue };
            let key = &internal_key[..split];
            match trailer & 0xff {
                1 => add(key, trailer >> 8, Some(&value)),
                0 => add(key, trailer >> 8, None),
                _ => {}
            }
        }
    }
}

/// A block's contents, uncompressed.
fn block(data: &[u8], offset: u64, size: u64) -> Option<Vec<u8>> {
    let start = usize::try_from(offset).ok()?;
    let size = usize::try_from(size).ok()?;
    let raw = data.get(start..start.checked_add(size)?)?;
    let kind = *data.get(start + size..start + size + BLOCK_TRAILER)?.first()?;
    match kind {
        0 => Some(raw.to_vec()),
        1 => snappy(raw),
        _ => None,
    }
}

/// A block's keys and values, with each key's shared prefix filled in.
fn block_entries(block: &[u8]) -> Vec<(Vec<u8>, Vec<u8>)> {
    let Some(count_position) = block.len().checked_sub(4) else { return Vec::new() };
    let Some(restarts) = u32_at(block, count_position) else { return Vec::new() };
    let Some(end) = count_position.checked_sub(restarts as usize * 4) else { return Vec::new() };
    let mut entries = Vec::new();
    let mut key: Vec<u8> = Vec::new();
    let mut position = 0;
    while position < end {
        let (Some(shared), Some(unshared), Some(value_length)) =
            (varint(block, &mut position), varint(block, &mut position), varint(block, &mut position))
        else {
            break;
        };
        let (Ok(shared), Ok(unshared), Ok(value_length)) =
            (usize::try_from(shared), usize::try_from(unshared), usize::try_from(value_length))
        else {
            break;
        };
        if shared > key.len() {
            break;
        }
        let Some(delta) = slice(block, &mut position, unshared) else { break };
        key.truncate(shared);
        key.extend_from_slice(delta);
        let Some(value) = slice(block, &mut position, value_length) else { break };
        entries.push((key.clone(), value.to_vec()));
    }
    entries
}

/// A Snappy block, decompressed; `None` when it is damaged.
pub fn snappy(input: &[u8]) -> Option<Vec<u8>> {
    let mut position = 0;
    let length = usize::try_from(varint(input, &mut position)?).ok()?;
    if length > 64 << 20 {
        return None;
    }
    let mut output = Vec::with_capacity(length.min(input.len()));
    while position < input.len() {
        let tag = input[position];
        position += 1;
        let (copy_length, offset) = match tag & 3 {
            0 => {
                let mut literal = usize::from(tag >> 2);
                if literal >= 60 {
                    let bytes = literal - 59;
                    let raw = slice(input, &mut position, bytes)?;
                    literal = raw.iter().rev().fold(0usize, |value, byte| (value << 8) | usize::from(*byte));
                }
                if literal >= length - output.len() {
                    return None;
                }
                output.extend_from_slice(slice(input, &mut position, literal + 1)?);
                continue;
            }
            1 => {
                let low = usize::from(*input.get(position)?);
                position += 1;
                (usize::from((tag >> 2) & 7) + 4, (usize::from(tag >> 5) << 8) | low)
            }
            2 => {
                let raw = slice(input, &mut position, 2)?;
                (usize::from(tag >> 2) + 1, usize::from(u16::from_le_bytes([raw[0], raw[1]])))
            }
            _ => {
                let offset = u32_at(input, position)? as usize;
                position += 4;
                (usize::from(tag >> 2) + 1, offset)
            }
        };
        if offset == 0 || offset > output.len() || copy_length > length - output.len() {
            return None;
        }
        let start = output.len() - offset;
        for index in 0..copy_length {
            let byte = output[start + index];
            output.push(byte);
        }
    }
    (output.len() == length).then_some(output)
}

// MARK: - Writing, for tests

/// Bytes in LevelDB's formats, for fixtures.
#[cfg(test)]
pub mod writing {
    fn varint(mut value: u64, out: &mut Vec<u8>) {
        while value >= 0x80 {
            out.push((value as u8) | 0x80);
            value >>= 7;
        }
        out.push(value as u8);
    }

    fn prefixed(bytes: &[u8], out: &mut Vec<u8>) {
        varint(bytes.len() as u64, out);
        out.extend_from_slice(bytes);
    }

    type WriteBatch = (u64, Vec<(Vec<u8>, Option<Vec<u8>>)>);
    type TableEntry = (Vec<u8>, u64, Option<Vec<u8>>);

    /// A write-ahead log of one batch per record: `(key, value)`, a missing value deleting the key.
    pub fn log(batches: &[WriteBatch]) -> Vec<u8> {
        let mut out = Vec::new();
        for (sequence, writes) in batches {
            let mut batch = Vec::new();
            batch.extend_from_slice(&sequence.to_le_bytes());
            batch.extend_from_slice(&(writes.len() as u32).to_le_bytes());
            for (key, value) in writes {
                match value {
                    Some(value) => {
                        batch.push(1);
                        prefixed(key, &mut batch);
                        prefixed(value, &mut batch);
                    }
                    None => {
                        batch.push(0);
                        prefixed(key, &mut batch);
                    }
                }
            }
            // Records split across blocks as the writer does it.
            let mut rest: &[u8] = &batch;
            let mut first = true;
            loop {
                let left = super::LOG_BLOCK - out.len() % super::LOG_BLOCK;
                if left < super::LOG_HEADER {
                    out.extend(std::iter::repeat_n(0, left));
                    continue;
                }
                let room = left - super::LOG_HEADER;
                let take = rest.len().min(room);
                let last = take == rest.len();
                let kind = match (first, last) {
                    (true, true) => 1,
                    (true, false) => 2,
                    (false, false) => 3,
                    (false, true) => 4,
                };
                out.extend_from_slice(&[0, 0, 0, 0]);
                out.extend_from_slice(&(take as u16).to_le_bytes());
                out.push(kind);
                out.extend_from_slice(&rest[..take]);
                rest = &rest[take..];
                first = false;
                if last {
                    break;
                }
            }
        }
        out
    }

    fn block(entries: &[(Vec<u8>, Vec<u8>)]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut previous: &[u8] = &[];
        for (key, value) in entries {
            let shared = key.iter().zip(previous).take_while(|(left, right)| left == right).count();
            varint(shared as u64, &mut out);
            varint((key.len() - shared) as u64, &mut out);
            varint(value.len() as u64, &mut out);
            out.extend_from_slice(&key[shared..]);
            out.extend_from_slice(value);
            previous = key;
        }
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&1u32.to_le_bytes());
        out
    }

    /// A table of one data block holding `(user key, sequence, value)`, in key order, its block stored as
    /// Snappy literals when `compressed`.
    pub fn table(entries: &[TableEntry], compressed: bool) -> Vec<u8> {
        let mut sorted: Vec<(Vec<u8>, Vec<u8>)> = entries
            .iter()
            .map(|(key, sequence, value)| {
                let mut internal = key.clone();
                let trailer = (sequence << 8) | u64::from(value.is_some());
                internal.extend_from_slice(&trailer.to_le_bytes());
                (internal, value.clone().unwrap_or_default())
            })
            .collect();
        sorted.sort();
        let mut out = Vec::new();
        let data = block(&sorted);
        let stored = if compressed { snappy_literals(&data) } else { data };
        let data_handle = (out.len() as u64, stored.len() as u64);
        out.extend_from_slice(&stored);
        out.push(u8::from(compressed));
        out.extend_from_slice(&[0; 4]);
        let mut handle = Vec::new();
        varint(data_handle.0, &mut handle);
        varint(data_handle.1, &mut handle);
        let last_key = sorted.last().map(|(key, _)| key.clone()).unwrap_or_default();
        let index = block(&[(last_key, handle)]);
        let index_handle = (out.len() as u64, index.len() as u64);
        out.extend_from_slice(&index);
        out.extend_from_slice(&[0; 5]);
        let meta = block(&[]);
        let meta_handle = (out.len() as u64, meta.len() as u64);
        out.extend_from_slice(&meta);
        out.extend_from_slice(&[0; 5]);
        let mut footer = Vec::new();
        varint(meta_handle.0, &mut footer);
        varint(meta_handle.1, &mut footer);
        varint(index_handle.0, &mut footer);
        varint(index_handle.1, &mut footer);
        footer.resize(40, 0);
        footer.extend_from_slice(&super::TABLE_MAGIC.to_le_bytes());
        out.extend_from_slice(&footer);
        out
    }

    /// Snappy of `data`: literals of up to 60 bytes, then one copy of the first byte when there is room for it.
    pub fn snappy_literals(data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        varint(data.len() as u64, &mut out);
        for chunk in data.chunks(60) {
            out.push(((chunk.len() - 1) as u8) << 2);
            out.extend_from_slice(chunk);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::writing;
    use super::*;

    fn folder(name: &str) -> std::path::PathBuf {
        let nanos =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_nanos());
        let folder = std::env::temp_dir().join(format!("openarc-leveldb-{name}-{nanos}"));
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn snappy_reads_literals_and_copies() {
        // "abcabcabcd": a literal "abc", a copy of 6 bytes at offset 3, a literal "d".
        let compressed = [10, 0b0000_1000, b'a', b'b', b'c', 0b0000_1001, 3, 0, b'd'];
        assert_eq!(snappy(&compressed).as_deref(), Some(&b"abcabcabcd"[..]));
        assert_eq!(snappy(&writing::snappy_literals(&[7; 200])), Some(vec![7; 200]));
        assert_eq!(snappy(&[4, 0b0000_1001, 9]), None);
    }

    #[test]
    fn the_newest_write_wins_across_tables_and_logs() {
        let folder = folder("newest");
        let table = writing::table(
            &[
                (b"a".to_vec(), 1, Some(b"old".to_vec())),
                (b"b".to_vec(), 2, Some(b"kept".to_vec())),
                (b"c".to_vec(), 3, Some(b"gone".to_vec())),
            ],
            true,
        );
        fs::write(folder.join("000005.ldb"), table).unwrap();
        let big = vec![b'x'; 70_000];
        let log = writing::log(&[
            (10, vec![(b"a".to_vec(), Some(b"new".to_vec())), (b"c".to_vec(), None)]),
            (12, vec![(b"d".to_vec(), Some(big.clone()))]),
        ]);
        fs::write(folder.join("000006.log"), log).unwrap();
        fs::write(folder.join("LOCK"), b"").unwrap();
        let entries = read_folder(&folder, &|key| key != b"b");
        assert!(!entries.contains_key(&b"b"[..]));
        let entries = read_folder(&folder, &|_| true);
        let value = |key: &[u8]| entries.get(key).and_then(|entry| entry.value.clone());
        assert_eq!(value(b"a").as_deref(), Some(&b"new"[..]));
        assert_eq!(value(b"b").as_deref(), Some(&b"kept"[..]));
        assert_eq!(value(b"c"), None);
        assert_eq!(value(b"d"), Some(big));
        fs::remove_dir_all(&folder).ok();
    }
}
