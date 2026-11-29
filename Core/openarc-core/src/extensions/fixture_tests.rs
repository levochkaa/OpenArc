//! The Swift manifest reader's and package checks' answers for made-up manifests, worker scripts, sibling
//! files, permission lists, add-on checksums and CRX packages (`tests/fixtures/extension-package-cases.json.gz`).
//! Rewritten manifests compare as JSON values: `JSONSerialization` orders keys by collation and writes
//! numbers its own way. The recording counts a `//` comment as ending at a carriage return and line feed, which
//! the Swift reader missed.

use std::io::Read;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::manifest::{self, CoreExtensionBackgroundPlan, testing};
use super::package::{self, CoreExtensionPackageError, CoreSignatureVerifier};
use crate::base64;
use crate::bytes::Bytes;

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Numbers as doubles, so `2` and `2.0` compare equal.
fn normalized(value: Value) -> Value {
    match value {
        Value::Number(number) => json!(number.as_f64().unwrap()),
        Value::Array(items) => Value::Array(items.into_iter().map(normalized).collect()),
        Value::Object(map) => Value::Object(map.into_iter().map(|(key, value)| (key, normalized(value))).collect()),
        other => other,
    }
}

fn written(bytes: &[u8]) -> Value {
    normalized(serde_json::from_slice(bytes).unwrap())
}

fn swift_written(value: &Value) -> Value {
    written(value.as_str().unwrap().as_bytes())
}

fn strings(value: &Value) -> Vec<String> {
    value.as_array().unwrap().iter().map(|item| item.as_str().unwrap().to_owned()).collect()
}

fn error_value(error: &CoreExtensionPackageError) -> Value {
    match error {
        CoreExtensionPackageError::NotCrx => json!("notCRX"),
        CoreExtensionPackageError::UnsupportedCrxVersion { version } => json!(["unsupportedCRXVersion", version]),
        CoreExtensionPackageError::MalformedHeader => json!("malformedHeader"),
        CoreExtensionPackageError::MissingSignedData => json!("missingSignedData"),
        CoreExtensionPackageError::IdMismatch { expected, found } => json!(["idMismatch", expected, found]),
        CoreExtensionPackageError::MissingPublisherProof => json!("missingPublisherProof"),
        CoreExtensionPackageError::MissingStoreProof => json!("missingStoreProof"),
        CoreExtensionPackageError::BadSignature => json!("badSignature"),
        CoreExtensionPackageError::NotZip => json!("notZIP"),
        CoreExtensionPackageError::UnsupportedHash { algorithm } => json!(["unsupportedHash", algorithm]),
        CoreExtensionPackageError::HashMismatch => json!("hashMismatch"),
    }
}

/// Answers the checks the Swift code made, in its order, and notes any other.
struct Replay {
    calls: Mutex<Vec<Value>>,
    unexpected: Mutex<Vec<String>>,
}

impl Replay {
    /// The recording names each message by its SHA-256, which is the digest the core passes.
    fn answer(&self, kind: &str, key: &[u8], signature: &[u8], digest: &[u8]) -> bool {
        let mut calls = self.calls.lock().unwrap();
        let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
        let asked = json!([kind, sha(key), sha(signature), hex]);
        if calls.is_empty() {
            self.unexpected.lock().unwrap().push(format!("extra check {asked}"));
            return false;
        }
        let call = calls.remove(0);
        if call.as_array().unwrap()[..4] != asked.as_array().unwrap()[..] {
            self.unexpected.lock().unwrap().push(format!("check {asked} != {call}"));
        }
        call[4].as_bool().unwrap()
    }
}

impl CoreSignatureVerifier for Replay {
    fn verify_rsa(&self, key: Bytes, signature: Bytes, digest: Bytes) -> bool {
        self.answer("rsa", &key, &signature, &digest)
    }

    fn verify_ecdsa(&self, key: Bytes, signature: Bytes, digest: Bytes) -> bool {
        self.answer("ecdsa", &key, &signature, &digest)
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn extensions_match_the_swift_ones() {
    let path = std::env::var("OPENARC_EXTENSION_FIXTURE").map_or_else(
        |_| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/extension-package-cases.json.gz"),
        std::path::PathBuf::from,
    );
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut text).unwrap();
    let fixture: Value = serde_json::from_str(&text).unwrap();
    let (cases, want) = (&fixture["cases"], &fixture["expected"]);
    let mut failures = Vec::new();

    for (index, (case, expected)) in
        cases["manifests"].as_array().unwrap().iter().zip(want["manifests"].as_array().unwrap()).enumerate()
    {
        let data = Bytes(base64::decode(case["manifest"].as_str().unwrap()).unwrap());
        let source = case["source"].as_str().map(str::to_owned);
        let siblings = strings(&case["siblings"]);
        let label = format!("manifest {index}");
        let stripped = base64::encode(&manifest::stripping_comments(data.clone()));
        if stripped != expected["stripped"].as_str().unwrap() {
            failures.push(format!("{label} stripped differs"));
        }
        let parsed = manifest::manifest(data.clone()).map(|manifest| {
            json!({
                "name": manifest.name, "version": manifest.version, "manifestVersion": manifest.manifest_version,
                "geckoID": manifest.gecko_id, "permissions": manifest.permissions,
                "optionalPermissions": manifest.optional_permissions, "matchPatterns": manifest.match_patterns,
                "unsupportedKeys": manifest.unsupported_keys,
                "unsupportedPermissions": manifest.unsupported_permissions,
                "unsupportedFeatures": manifest.unsupported_features,
            })
        });
        if json!(parsed) != expected["parsed"] {
            failures.push(format!("{label} parsed: {} != {}", json!(parsed), expected["parsed"]));
        }
        if expected.get("nonPersistent").is_some() {
            let got = manifest::non_persistent_background(data.clone()).map(|bytes| written(&bytes));
            let wanted = expected["nonPersistent"].as_str().map(|_| swift_written(&expected["nonPersistent"]));
            if got != wanted {
                failures.push(format!("{label} nonPersistent: {got:?} != {wanted:?}"));
            }
            let got = manifest::service_worker_scripts_manifest(data.clone(), source.clone(), siblings.clone())
                .map(|bytes| written(&bytes));
            let wanted = expected["worker"].as_str().map(|_| swift_written(&expected["worker"]));
            if got != wanted {
                failures.push(format!("{label} worker ({source:?}, {siblings:?}): {got:?} != {wanted:?}"));
            }
        }
        let plan = match manifest::background_plan(data.clone()) {
            CoreExtensionBackgroundPlan::Invalid => json!("invalid"),
            CoreExtensionBackgroundPlan::Unchanged => json!("none"),
            CoreExtensionBackgroundPlan::RefreshShim => json!("refreshShim"),
            CoreExtensionBackgroundPlan::Rewrite { manifest } => json!(["rewrite", written(&manifest)]),
            CoreExtensionBackgroundPlan::ServiceWorker { path } => {
                match manifest::service_worker_scripts_manifest(data.clone(), source.clone(), siblings.clone()) {
                    Some(manifest) => json!(["worker", path, written(&manifest)]),
                    None => json!(["worker", path]),
                }
            }
        };
        let mut wanted = expected["plan"].clone();
        if let Some(items) = wanted.as_array_mut() {
            let last = items.len() - 1;
            if last > 0 && (items[0] == "rewrite" || last == 2) {
                items[last] = swift_written(&items[last]);
            }
        }
        if plan != wanted {
            failures.push(format!("{label} plan: {plan} != {wanted}"));
        }
    }

    for (source, expected) in cases["imports"].as_array().unwrap().iter().zip(want["imports"].as_array().unwrap()) {
        let got = manifest::literal_import_scripts(source.as_str().unwrap().to_owned());
        if json!(got) != *expected {
            failures.push(format!("imports {source}: {got:?} != {expected}"));
        }
    }
    for (name, expected) in cases["chunks"].as_array().unwrap().iter().zip(want["chunks"].as_array().unwrap()) {
        if json!(manifest::is_chunk_file(name.as_str().unwrap().to_owned())) != *expected {
            failures.push(format!("chunk {name} != {expected}"));
        }
    }
    for (path, expected) in cases["paths"].as_array().unwrap().iter().zip(want["paths"].as_array().unwrap()) {
        let got = testing::normalized_path(path.as_str().unwrap());
        if json!(got) != *expected {
            failures.push(format!("path {path}: {got} != {expected}"));
        }
    }
    for (pattern, expected) in cases["patterns"].as_array().unwrap().iter().zip(want["patterns"].as_array().unwrap()) {
        let pattern = pattern.as_str().unwrap();
        let got = json!([
            testing::pattern_host(pattern),
            testing::matches_all_sites(pattern),
            testing::is_match_pattern(pattern)
        ]);
        if got != *expected {
            failures.push(format!("pattern {pattern:?}: {got} != {expected}"));
        }
    }
    for (case, expected) in
        cases["permissionText"].as_array().unwrap().iter().zip(want["permissionText"].as_array().unwrap())
    {
        let (permissions, patterns) = (strings(&case["permissions"]), strings(&case["patterns"]));
        let got = json!([manifest::permission_lines(permissions, patterns.clone()), manifest::sites_line(patterns)]);
        if got != *expected {
            failures.push(format!("permission text {case}: {got} != {expected}"));
        }
    }
    for (case, expected) in cases["xpi"].as_array().unwrap().iter().zip(want["xpi"].as_array().unwrap()) {
        let digest = Bytes(Sha256::digest(base64::decode(case["data"].as_str().unwrap()).unwrap()).to_vec());
        let got = package::verify_checksum(digest, case["hash"].as_str().unwrap().to_owned())
            .map_or_else(|error| error_value(&error), |()| json!("ok"));
        if got != *expected {
            failures.push(format!("xpi {case}: {got} != {expected}"));
        }
    }
    for (index, (case, expected)) in
        cases["crx"].as_array().unwrap().iter().zip(want["crx"].as_array().unwrap()).enumerate()
    {
        let data = Bytes(base64::decode(case["crx"].as_str().unwrap()).unwrap());
        let store = if case.get("defaultStore").is_some() {
            Some(package::web_store_key_hash())
        } else {
            case["store"].as_str().map(|text| Bytes(base64::decode(text).unwrap()))
        };
        let replay = Arc::new(Replay {
            calls: Mutex::new(expected["calls"].as_array().unwrap().clone()),
            unexpected: Mutex::new(Vec::new()),
        });
        let got = package::verify(data.clone(), case["expected"].as_str().map(str::to_owned), store, replay.clone())
            .map_or_else(
                |error| error_value(&error),
                |package| {
                    let archive = &data[usize::try_from(package.archive_offset).unwrap()..];
                    json!({"id": package.extension_id, "archive": sha(archive)})
                },
            );
        if got != expected["result"] {
            failures.push(format!("crx {index}: {got} != {}", expected["result"]));
        }
        let unexpected = replay.unexpected.lock().unwrap();
        let left = replay.calls.lock().unwrap().len();
        if !unexpected.is_empty() || left > 0 {
            failures.push(format!("crx {index} checks: {unexpected:?}, {left} not asked"));
        }
    }
    for (case, expected) in cases["crx"].as_array().unwrap().iter().zip(want["ids"].as_array().unwrap()) {
        let got = package::extension_id(Bytes(base64::decode(case["crx"].as_str().unwrap()).unwrap()));
        if json!(got) != *expected {
            failures.push(format!("id: {got} != {expected}"));
        }
    }
    assert!(failures.is_empty(), "{} mismatches:\n{}", failures.len(), failures[..failures.len().min(25)].join("\n"));
}
