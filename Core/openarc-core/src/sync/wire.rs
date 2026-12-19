//! Sync requests and responses as bytes, for transports on any platform: the JSON bodies of pushes and
//! pulls, gzipped from 1 KiB as the server accepts them, and the server's answers.

use crate::bytes::Bytes;
use std::io::Write;

use flate2::Compression;
use flate2::write::GzEncoder;

use super::codec::{self, CoreSyncPullResponse, CoreSyncPushResponse};
use super::json::Format;
use super::model::CoreQueuedMutation;

/// Bodies from this size go out gzipped.
const GZIP_THRESHOLD: usize = 1024;

/// A request body, and whether it is gzipped (`Content-Encoding: gzip`).
#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreSyncRequestBody {
    pub body: Bytes,
    pub gzipped: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum CoreSyncWireError {
    #[error("unreadable response: {reason}")]
    InvalidResponse { reason: String },
    #[error("the request cannot be written")]
    InvalidRequest,
}

fn body(json: Vec<u8>) -> CoreSyncRequestBody {
    if json.len() < GZIP_THRESHOLD {
        return CoreSyncRequestBody { body: Bytes(json), gzipped: false };
    }
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    match encoder.write_all(&json).and_then(|()| encoder.finish()) {
        Ok(compressed) => CoreSyncRequestBody { body: Bytes(compressed), gzipped: true },
        Err(_) => CoreSyncRequestBody { body: Bytes(json), gzipped: false },
    }
}

/// The `POST /v1/sync/push` body of a queued row.
#[uniffi::export(name = "core_sync_push_body")]
pub fn sync_push_body(
    mutation: CoreQueuedMutation,
    device_id: String,
) -> Result<CoreSyncRequestBody, CoreSyncWireError> {
    let json = codec::push_request_json(&mutation, &device_id)
        .write(Format::DEFAULT)
        .map_err(|_| CoreSyncWireError::InvalidRequest)?;
    Ok(body(json))
}

/// The `POST /v1/sync/pull` body. Version 2 pulls leave the version out.
#[uniffi::export(name = "core_sync_pull_body")]
pub fn sync_pull_body(device_id: String, cursor: i64, limit: i64, protocol_version: i64) -> CoreSyncRequestBody {
    let version = (protocol_version != 2).then_some(protocol_version);
    let json = codec::pull_request_json(&device_id, cursor, limit, version).write(Format::DEFAULT).unwrap_or_default();
    body(json)
}

#[uniffi::export(name = "core_sync_decode_pull_response")]
pub fn sync_decode_pull_response(body: Bytes) -> Result<CoreSyncPullResponse, CoreSyncWireError> {
    codec::pull_response(&body).map_err(|error| CoreSyncWireError::InvalidResponse { reason: error.0 })
}

#[uniffi::export(name = "core_sync_decode_push_response")]
pub fn sync_decode_push_response(
    protocol_version: i64,
    body: Bytes,
) -> Result<CoreSyncPushResponse, CoreSyncWireError> {
    codec::push_response(protocol_version, &body)
        .map_err(|error| CoreSyncWireError::InvalidResponse { reason: error.0 })
}

/// The protocol version whose bootstrap a pull above cursor zero needs, from the server's 409 body.
#[uniffi::export(name = "core_sync_bootstrap_version")]
pub fn sync_bootstrap_version(body: Bytes) -> Option<i64> {
    match codec::error_message(&body)?.as_str() {
        "Protocol 4 bootstrap requires cursor 0" => Some(4),
        "Protocol 5 bootstrap requires cursor 0" => Some(5),
        "Protocol 6 bootstrap requires cursor 0" => Some(6),
        "Protocol 7 bootstrap requires cursor 0" => Some(7),
        _ => None,
    }
}

/// Whether a push's 409 body says the row's `mutationID` already has a receipt for other content.
#[uniffi::export(name = "core_sync_push_conflict")]
pub fn sync_push_conflict(body: Bytes) -> bool {
    codec::error_message(&body).is_some_and(|message| message == openarc_sync_protocol::MUTATION_ID_REUSED)
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use super::*;

    #[test]
    fn large_bodies_go_out_gzipped() {
        let small = sync_pull_body("device".into(), 0, 500, 7);
        assert!(!small.gzipped);
        assert_eq!(small.body.as_slice(), br#"{"deviceID":"device","cursor":0,"limit":500,"protocolVersion":7}"#);
        let legacy = sync_pull_body("device".into(), 3, 500, 2);
        assert_eq!(legacy.body.as_slice(), br#"{"deviceID":"device","cursor":3,"limit":500}"#);
        let mutation =
            CoreQueuedMutation::Legacy { id: "E621E1F8-C36C-495A-93FC-0C247A3E6E5F".into(), changes: Vec::new() };
        let large = sync_push_body(mutation, "d".repeat(2000)).unwrap();
        assert!(large.gzipped);
        let mut text = String::new();
        flate2::read::GzDecoder::new(large.body.as_slice()).read_to_string(&mut text).unwrap();
        assert!(text.starts_with(r#"{"protocolVersion":2,"mutationID":"E621E1F8-C36C-495A-93FC-0C247A3E6E5F","#));
        assert_eq!(
            sync_bootstrap_version(Bytes(br#"{"message":"Protocol 6 bootstrap requires cursor 0"}"#.to_vec())),
            Some(6)
        );
    }

    #[test]
    fn only_the_reused_identity_is_a_push_conflict() {
        let conflict = |body: &str| sync_push_conflict(Bytes(body.as_bytes().to_vec()));
        assert!(conflict(
            r#"{"message":"Mutation ID was already used for different content","error":"Conflict","statusCode":409}"#
        ));
        assert!(!conflict(
            r#"{"message":"Protocol 4 bootstrap requires cursor 0","error":"Conflict","statusCode":409}"#
        ));
        assert!(!conflict("<html>409</html>"));
    }
}
