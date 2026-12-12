//! Where a shared Easel's pictures live: objects in an S3-compatible bucket (DigitalOcean Spaces in production),
//! private, addressed path-style (`<endpoint>/<bucket>/<key>`) and signed with AWS Signature Version 4. The API
//! streams them to the page from `/s/<id>/images/<name>`, so the bucket stays private and the page loads nothing
//! from another origin. Postgres keeps only each picture's name, type, size and key.

use chrono::{DateTime, Utc};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use sha2::{Digest, Sha256};

use crate::config::SharesStorageConfig;

#[derive(Clone)]
pub struct ObjectStore {
    http: reqwest::Client,
    endpoint: url::Url,
    bucket: String,
    region: String,
    key_id: String,
    secret: String,
}

fn hex_sha256(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// HMAC-SHA256 (RFC 2104).
fn hmac(key: &[u8], message: &[u8]) -> [u8; 32] {
    const BLOCK: usize = 64;
    let mut block = [0u8; BLOCK];
    if key.len() > BLOCK {
        block[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let pad = |byte: u8| block.iter().map(|value| value ^ byte).collect::<Vec<u8>>();
    let inner = Sha256::new().chain_update(pad(0x36)).chain_update(message).finalize();
    Sha256::new().chain_update(pad(0x5c)).chain_update(inner).finalize().into()
}

/// A path as SigV4 canonicalizes it: every byte but unreserved characters and `/` percent-encoded.
fn canonical_path(path: &str) -> String {
    let mut encoded = String::with_capacity(path.len());
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~' | b'/') {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// The headers that sign a request: `host`, `x-amz-content-sha256`, `x-amz-date` and `extra`, with
/// `Authorization` from them (SigV4, service `s3`, no query string).
pub fn signed_headers(
    method: &str,
    host: &str,
    path: &str,
    payload_hash: &str,
    extra: &[(&str, &str)],
    region: &str,
    key_id: &str,
    secret: &str,
    now: DateTime<Utc>,
) -> Vec<(String, String)> {
    let amz_date = now.format("%Y%m%dT%H%M%SZ").to_string();
    let date = now.format("%Y%m%d").to_string();
    let mut headers: Vec<(String, String)> = vec![
        ("host".to_owned(), host.to_owned()),
        ("x-amz-content-sha256".to_owned(), payload_hash.to_owned()),
        ("x-amz-date".to_owned(), amz_date.clone()),
    ];
    headers.extend(extra.iter().map(|(name, value)| (name.to_lowercase(), value.trim().to_owned())));
    headers.sort();
    let names = headers.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>().join(";");
    let canonical_headers: String = headers.iter().map(|(name, value)| format!("{name}:{value}\n")).collect();
    let request = format!("{method}\n{}\n\n{canonical_headers}\n{names}\n{payload_hash}", canonical_path(path));
    let scope = format!("{date}/{region}/s3/aws4_request");
    let to_sign = format!("AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{}", hex_sha256(request.as_bytes()));
    let mut key = hmac(format!("AWS4{secret}").as_bytes(), date.as_bytes());
    for part in [region, "s3", "aws4_request"] {
        key = hmac(&key, part.as_bytes());
    }
    let signature = hex::encode(hmac(&key, to_sign.as_bytes()));
    headers.push((
        "authorization".to_owned(),
        format!("AWS4-HMAC-SHA256 Credential={key_id}/{scope}, SignedHeaders={names}, Signature={signature}"),
    ));
    headers
}

impl ObjectStore {
    pub fn new(config: &SharesStorageConfig) -> anyhow::Result<Self> {
        let http = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(20))
            .build()?;
        Ok(Self {
            http,
            endpoint: config.endpoint.clone(),
            bucket: config.bucket.clone(),
            region: config.region.clone(),
            key_id: config.key_id.clone(),
            secret: config.secret.clone(),
        })
    }

    fn request(
        &self,
        method: reqwest::Method,
        key: &str,
        body: Option<(Vec<u8>, &str)>,
    ) -> anyhow::Result<reqwest::RequestBuilder> {
        let base = self.endpoint.path().trim_end_matches('/');
        let path = format!("{base}/{}/{key}", self.bucket);
        let mut url = self.endpoint.clone();
        url.set_path(&path);
        let host = match url.port() {
            Some(port) => format!("{}:{port}", url.host_str().unwrap_or_default()),
            None => url.host_str().unwrap_or_default().to_owned(),
        };
        let payload_hash = hex_sha256(body.as_ref().map_or(&[][..], |(bytes, _)| bytes.as_slice()));
        let extra =
            body.as_ref().map(|(_, kind)| vec![("content-type", *kind), ("x-amz-acl", "private")]).unwrap_or_default();
        let signed = signed_headers(
            method.as_str(),
            &host,
            &path,
            &payload_hash,
            &extra,
            &self.region,
            &self.key_id,
            &self.secret,
            Utc::now(),
        );
        let mut headers = HeaderMap::new();
        for (name, value) in signed {
            // reqwest sets Host itself from the URL, which signed the same value.
            if name == "host" {
                continue;
            }
            headers.insert(HeaderName::try_from(name)?, HeaderValue::from_str(&value)?);
        }
        let builder = self.http.request(method, url).headers(headers);
        Ok(match body {
            Some((bytes, _)) => builder.body(bytes),
            None => builder,
        })
    }

    pub async fn put(&self, key: &str, bytes: Vec<u8>, content_type: &str) -> anyhow::Result<()> {
        let response = self
            .request(reqwest::Method::PUT, key, Some((bytes, content_type)))?
            .send()
            .await
            .map_err(reqwest::Error::without_url)?;
        anyhow::ensure!(response.status().is_success(), "storing a shared picture answered {}", response.status());
        Ok(())
    }

    /// The object, `None` when the bucket has none under `key`.
    pub async fn get(&self, key: &str, size: u64) -> anyhow::Result<Option<reqwest::Response>> {
        let response =
            self.request(reqwest::Method::GET, key, None)?.send().await.map_err(reqwest::Error::without_url)?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        anyhow::ensure!(
            response.status() == reqwest::StatusCode::OK && response.content_length() == Some(size),
            "unexpected storage response for a shared picture"
        );
        Ok(Some(response))
    }

    /// Removes the object; one already gone counts as removed.
    pub async fn delete(&self, key: &str) -> anyhow::Result<()> {
        let response =
            self.request(reqwest::Method::DELETE, key, None)?.send().await.map_err(reqwest::Error::without_url)?;
        let status = response.status();
        anyhow::ensure!(
            status.is_success() || status == reqwest::StatusCode::NOT_FOUND,
            "removing a shared picture answered {status}"
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    /// The GET Object example of AWS's Signature Version 4 documentation for S3.
    #[test]
    fn signatures_match_the_documented_example() {
        let headers = signed_headers(
            "GET",
            "examplebucket.s3.amazonaws.com",
            "/test.txt",
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            &[("Range", "bytes=0-9")],
            "us-east-1",
            "AKIAIOSFODNN7EXAMPLE",
            "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
            Utc.with_ymd_and_hms(2013, 5, 24, 0, 0, 0).unwrap(),
        );
        let authorization = headers.iter().find(|(name, _)| name == "authorization").unwrap();
        assert_eq!(
            authorization.1,
            "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20130524/us-east-1/s3/aws4_request, \
             SignedHeaders=host;range;x-amz-content-sha256;x-amz-date, \
             Signature=f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41"
        );
    }

    #[test]
    fn hmac_matches_rfc_4231() {
        // Test case 2.
        assert_eq!(
            hex::encode(hmac(b"Jefe", b"what do ya want for nothing?")),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        assert_eq!(canonical_path("/b/shares/a b+c"), "/b/shares/a%20b%2Bc");
    }
}
