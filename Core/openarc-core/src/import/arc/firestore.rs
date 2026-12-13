//! Documents from a Firestore client's local cache, which keeps the server's documents as protocol buffers in a
//! LevelDB folder (`MaybeDocument` holding a `google.firestore.v1.Document`). Each document's fields come out as
//! JSON values; only the newest write of a document counts, and a document deleted since is left out.

use std::collections::HashMap;
use std::path::Path;

use serde_json::{Map, Number, Value};

use super::leveldb;

/// A document of the cache: the last part of its name and its fields.
#[derive(Clone, Debug, PartialEq)]
pub struct Document {
    pub id: String,
    pub fields: Map<String, Value>,
}

/// The documents of `collection` (a top-level collection's name) in the cache at `folder`.
pub fn documents(folder: &Path, collection: &str) -> Vec<Document> {
    // The cache's keys spell out each document's path, so only keys naming the collection are kept.
    let needle = collection.as_bytes();
    let wanted = |key: &[u8]| key.windows(needle.len()).any(|window| window == needle);
    // The newest write of each document by its full name, as a document or a deletion.
    let mut newest: HashMap<String, (u64, Option<Map<String, Value>>)> = HashMap::new();
    for entry in leveldb::read_folder(folder, &wanted).into_values() {
        let Some(value) = entry.value else { continue };
        let Some((name, fields)) = maybe_document(&value) else { continue };
        if newest.get(&name).is_some_and(|(sequence, _)| *sequence >= entry.sequence) {
            continue;
        }
        newest.insert(name, (entry.sequence, fields));
    }
    let mut found: Vec<(String, Document)> = newest
        .into_iter()
        .filter_map(|(name, (_, fields))| {
            let path = name.split_once("/documents/")?.1;
            let (parent, id) = path.rsplit_once('/')?;
            if parent != collection {
                return None;
            }
            Some((name.clone(), Document { id: id.to_owned(), fields: fields? }))
        })
        .collect();
    found.sort_by(|left, right| left.0.cmp(&right.0));
    found.into_iter().map(|(_, document)| document).collect()
}

// MARK: - Protocol buffers

#[derive(Debug)]
enum Field<'a> {
    Varint(u64),
    Fixed64(u64),
    Bytes(&'a [u8]),
    Fixed32,
}

/// A message's fields in order, or `None` when the bytes are not a message.
fn fields(data: &[u8]) -> Option<Vec<(u64, Field<'_>)>> {
    let mut out = Vec::new();
    let mut position = 0;
    while position < data.len() {
        let key = varint(data, &mut position)?;
        let number = key >> 3;
        if number == 0 {
            return None;
        }
        let field = match key & 7 {
            0 => Field::Varint(varint(data, &mut position)?),
            1 => {
                let bytes = data.get(position..position + 8)?;
                position += 8;
                Field::Fixed64(u64::from_le_bytes(bytes.try_into().ok()?))
            }
            2 => {
                let length = usize::try_from(varint(data, &mut position)?).ok()?;
                let bytes = data.get(position..position.checked_add(length)?)?;
                position += length;
                Field::Bytes(bytes)
            }
            5 => {
                data.get(position..position + 4)?;
                position += 4;
                Field::Fixed32
            }
            _ => return None,
        };
        out.push((number, field));
    }
    Some(out)
}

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

fn bytes_field<'a>(fields: &[(u64, Field<'a>)], number: u64) -> Option<&'a [u8]> {
    fields.iter().rev().find_map(|(found, field)| match field {
        Field::Bytes(bytes) if *found == number => Some(*bytes),
        _ => None,
    })
}

fn text(bytes: &[u8]) -> Option<String> {
    String::from_utf8(bytes.to_vec()).ok()
}

/// `MaybeDocument`: a document (field 2) with its name and fields, or a deletion (field 1) with its name.
fn maybe_document(data: &[u8]) -> Option<(String, Option<Map<String, Value>>)> {
    let outer = fields(data)?;
    if let Some(document) = bytes_field(&outer, 2) {
        let document = fields(document)?;
        let name = text(bytes_field(&document, 1)?)?;
        if !name.starts_with("projects/") {
            return None;
        }
        return Some((name, Some(map_entries(&document, 2)?)));
    }
    let deleted = fields(bytes_field(&outer, 1)?)?;
    let name = text(bytes_field(&deleted, 1)?)?;
    name.starts_with("projects/").then_some((name, None))
}

/// The entries of a `map<string, Value>` field.
fn map_entries(message: &[(u64, Field<'_>)], number: u64) -> Option<Map<String, Value>> {
    let mut map = Map::new();
    for (found, field) in message {
        let Field::Bytes(entry) = field else { continue };
        if *found != number {
            continue;
        }
        let entry = fields(entry)?;
        let key = text(bytes_field(&entry, 1).unwrap_or_default())?;
        let value = bytes_field(&entry, 2).map_or(Some(Value::Null), value)?;
        map.insert(key, value);
    }
    Some(map)
}

/// A `google.firestore.v1.Value` as JSON: timestamps as seconds since 1970, references and bytes left out.
fn value(data: &[u8]) -> Option<Value> {
    let message = fields(data)?;
    let Some((number, field)) = message.last() else { return Some(Value::Null) };
    Some(match (number, field) {
        (1, Field::Varint(flag)) => Value::Bool(*flag != 0),
        (2, Field::Varint(number)) => Value::Number(Number::from(*number as i64)),
        (3, Field::Fixed64(bits)) => Number::from_f64(f64::from_bits(*bits)).map_or(Value::Null, Value::Number),
        (17, Field::Bytes(bytes)) => Value::String(text(bytes)?),
        (6, Field::Bytes(map)) => Value::Object(map_entries(&fields(map)?, 1)?),
        (9, Field::Bytes(array)) => Value::Array(
            fields(array)?
                .iter()
                .filter_map(|(found, field)| match field {
                    Field::Bytes(item) if *found == 1 => value(item),
                    _ => None,
                })
                .collect(),
        ),
        (10, Field::Bytes(timestamp)) => {
            let timestamp = fields(timestamp)?;
            let seconds = timestamp.iter().find_map(|(found, field)| match field {
                Field::Varint(seconds) if *found == 1 => Some(*seconds as i64),
                _ => None,
            });
            let nanos = timestamp.iter().find_map(|(found, field)| match field {
                Field::Varint(nanos) if *found == 2 => Some(*nanos as i64),
                _ => None,
            });
            let time = seconds.unwrap_or(0) as f64 + nanos.unwrap_or(0) as f64 / 1e9;
            Number::from_f64(time).map_or(Value::Null, Value::Number)
        }
        _ => Value::Null,
    })
}

// MARK: - Writing, for tests

#[cfg(test)]
pub mod writing {
    use serde_json::Value;

    fn varint(mut value: u64, out: &mut Vec<u8>) {
        while value >= 0x80 {
            out.push((value as u8) | 0x80);
            value >>= 7;
        }
        out.push(value as u8);
    }

    fn bytes(number: u64, bytes: &[u8], out: &mut Vec<u8>) {
        varint((number << 3) | 2, out);
        varint(bytes.len() as u64, out);
        out.extend_from_slice(bytes);
    }

    fn value(item: &Value) -> Vec<u8> {
        let mut out = Vec::new();
        match item {
            Value::Null => {
                varint(11 << 3, &mut out);
                varint(0, &mut out);
            }
            Value::Bool(flag) => {
                varint(1 << 3, &mut out);
                varint(u64::from(*flag), &mut out);
            }
            Value::Number(number) if number.is_i64() => {
                varint(2 << 3, &mut out);
                varint(number.as_i64().unwrap_or_default() as u64, &mut out);
            }
            Value::Number(number) => {
                varint((3 << 3) | 1, &mut out);
                out.extend_from_slice(&number.as_f64().unwrap_or_default().to_bits().to_le_bytes());
            }
            Value::String(text) => bytes(17, text.as_bytes(), &mut out),
            Value::Array(items) => {
                let mut array = Vec::new();
                for item in items {
                    bytes(1, &value(item), &mut array);
                }
                bytes(9, &array, &mut out);
            }
            Value::Object(map) => {
                let mut fields = Vec::new();
                for (key, item) in map {
                    bytes(1, &entry(key, item), &mut fields);
                }
                bytes(6, &fields, &mut out);
            }
        }
        out
    }

    fn entry(key: &str, item: &Value) -> Vec<u8> {
        let mut out = Vec::new();
        bytes(1, key.as_bytes(), &mut out);
        bytes(2, &value(item), &mut out);
        out
    }

    /// A cached document as the client stores it: `MaybeDocument { document: Document { name, fields } }`.
    pub fn document(name: &str, fields: &Value) -> Vec<u8> {
        let mut document = Vec::new();
        bytes(1, name.as_bytes(), &mut document);
        for (key, item) in fields.as_object().into_iter().flatten() {
            bytes(2, &entry(key, item), &mut document);
        }
        let mut out = Vec::new();
        bytes(2, &document, &mut out);
        out
    }

    /// A deleted document: `MaybeDocument { no_document: NoDocument { name } }`.
    pub fn deleted(name: &str) -> Vec<u8> {
        let mut inner = Vec::new();
        bytes(1, name.as_bytes(), &mut inner);
        let mut out = Vec::new();
        bytes(1, &inner, &mut out);
        out
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::leveldb::writing as level;
    use super::*;

    #[test]
    fn documents_of_a_collection_take_their_newest_write() {
        let nanos =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_nanos());
        let folder = std::env::temp_dir().join(format!("openarc-firestore-{nanos}"));
        std::fs::create_dir_all(&folder).unwrap();
        let name = |collection: &str, id: &str| format!("projects/p/databases/(default)/documents/{collection}/{id}");
        let fields = json!({"title": "Old", "count": 3, "ratio": 0.5, "on": true, "list": ["a"], "map": {"k": "v"}});
        let table = level::table(
            &[
                (b"remote_document/boosts/a".to_vec(), 1, Some(writing::document(&name("boosts", "A"), &fields))),
                (b"remote_document/boosts/b".to_vec(), 2, Some(writing::document(&name("boosts", "B"), &json!({})))),
                (b"remote_document/other/c".to_vec(), 3, Some(writing::document(&name("other", "C"), &json!({})))),
                (b"target/x".to_vec(), 4, Some(b"\xff\xfe not a message".to_vec())),
            ],
            false,
        );
        std::fs::write(folder.join("000001.ldb"), table).unwrap();
        let log = level::log(&[(
            9,
            vec![
                (
                    b"remote_document/boosts/a".to_vec(),
                    Some(writing::document(&name("boosts", "A"), &json!({"title": "New"}))),
                ),
                (b"remote_document/boosts/b".to_vec(), Some(writing::deleted(&name("boosts", "B")))),
            ],
        )]);
        std::fs::write(folder.join("000002.log"), log).unwrap();
        let found = documents(&folder, "boosts");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, "A");
        assert_eq!(found[0].fields.get("title"), Some(&json!("New")));
        std::fs::remove_dir_all(&folder).ok();
    }

    #[test]
    fn values_come_out_as_json() {
        let fields = json!({"count": 3, "ratio": 0.5, "on": true, "list": ["a", 2], "map": {"k": "v"}, "none": null});
        let (name, decoded) =
            maybe_document(&writing::document("projects/p/databases/d/documents/c/x", &fields)).expect("a document");
        assert_eq!(name, "projects/p/databases/d/documents/c/x");
        assert_eq!(Value::Object(decoded.expect("fields")), fields);
    }
}
