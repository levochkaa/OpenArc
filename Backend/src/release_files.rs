//! The bucket with every release's files, filled by `script/release_files.py`: `<tag>/<file name>` each, public, and
//! listed without a key. S3-compatible (DigitalOcean Spaces in production).

use crate::updates::encode_uri_component;
use std::collections::HashMap;
use std::time::Duration;

/// Requests that wait for the release list wait for this one too, so it is short.
const TIMEOUT: Duration = Duration::from_secs(5);

/// The most listing pages read, of 1000 files each.
const MAXIMUM_PAGES: usize = 20;

#[derive(Clone, Debug, PartialEq)]
pub struct StoredFile {
    pub key: String,
    pub size: i64,
}

impl StoredFile {
    pub fn name(&self) -> &str {
        self.key.split_once('/').map_or("", |(_, name)| name)
    }

    /// A number for the release index, where GitHub's files have their ids: FNV-1a of the key, short enough for a
    /// JavaScript number and above any id GitHub gives.
    pub fn id(&self) -> i64 {
        let hash = self
            .key
            .bytes()
            .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3));
        ((hash >> 13) | (1 << 50)) as i64
    }
}

pub fn content_type(name: &str) -> &'static str {
    match name.rsplit_once('.').map(|(_, extension)| extension) {
        Some("dmg") => "application/x-apple-diskimage",
        Some("zip") => "application/zip",
        Some("deb") => "application/vnd.debian.binary-package",
        Some("rpm") => "application/x-rpm",
        Some("apk") => "application/vnd.android.package-archive",
        _ => "application/octet-stream",
    }
}

/// `<base>/<key>`, the key's parts percent-encoded.
pub fn file_url(base: &str, key: &str) -> String {
    let path: Vec<String> = key.split('/').map(encode_uri_component).collect();
    format!("{}/{}", base.trim_end_matches('/'), path.join("/"))
}

/// The bucket's files by release tag.
pub async fn list(http: &reqwest::Client, bucket_url: &str) -> anyhow::Result<HashMap<String, Vec<StoredFile>>> {
    let mut files: HashMap<String, Vec<StoredFile>> = HashMap::new();
    let mut continuation: Option<String> = None;
    for _ in 0..MAXIMUM_PAGES {
        let mut url = format!("{}/?list-type=2", bucket_url.trim_end_matches('/'));
        if let Some(token) = &continuation {
            url.push_str(&format!("&continuation-token={}", encode_uri_component(token)));
        }
        let response = http.get(url).timeout(TIMEOUT).send().await?.error_for_status()?;
        let page = response.text().await?;
        anyhow::ensure!(page.contains("<ListBucketResult"), "the bucket answered without a listing");
        for file in listed_files(&page) {
            let tag = file.key.split('/').next().unwrap_or_default().to_owned();
            files.entry(tag).or_default().push(file);
        }
        continuation = element(&page, "NextContinuationToken").map(str::to_owned);
        if continuation.is_none() || element(&page, "IsTruncated") != Some("true") {
            return Ok(files);
        }
    }
    anyhow::bail!("the bucket lists more than {MAXIMUM_PAGES} pages")
}

/// The files of one page of ListObjectsV2's answer. Keys other than `<tag>/<name>` of plain characters are not ours.
fn listed_files(page: &str) -> Vec<StoredFile> {
    let plain = |part: &str| {
        !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-_.+~".contains(&byte))
    };
    page.split("<Contents>")
        .skip(1)
        .filter_map(|entry| {
            let key = element(entry, "Key")?;
            let size = element(entry, "Size")?.parse().ok()?;
            let (tag, name) = key.split_once('/')?;
            (plain(tag) && plain(name)).then(|| StoredFile { key: key.to_owned(), size })
        })
        .collect()
}

fn element<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let (_, rest) = xml.split_once(&format!("<{name}>"))?;
    rest.split_once(&format!("</{name}>")).map(|(value, _)| value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_listing_names_the_files_of_each_release() {
        let page = "<ListBucketResult><IsTruncated>false</IsTruncated>\
            <Contents><Key>v0.6.6-52/OpenArc-Full-0.6.6-52-arm64.dmg</Key><Size>42</Size></Contents>\
            <Contents><Key>v0.6.6-52/</Key><Size>0</Size></Contents>\
            <Contents><Key>notes.txt</Key><Size>1</Size></Contents>\
            <Contents><Key>v0.6.6-52/a&amp;b</Key><Size>1</Size></Contents></ListBucketResult>";
        let files = listed_files(page);
        assert_eq!(files, [StoredFile { key: "v0.6.6-52/OpenArc-Full-0.6.6-52-arm64.dmg".to_owned(), size: 42 }]);
        assert_eq!(files[0].name(), "OpenArc-Full-0.6.6-52-arm64.dmg");
    }

    #[test]
    fn ids_stay_whole_in_javascript_and_apart_from_githubs() {
        let id = |key: &str| StoredFile { key: key.to_owned(), size: 1 }.id();
        assert_ne!(id("v1/a.dmg"), id("v2/a.dmg"));
        for key in ["v1/a.dmg", "v0.6.6-52/OpenArc-Chrome-arm64-52-51.delta"] {
            assert!((1 << 50..1 << 53).contains(&id(key)));
        }
    }

    #[test]
    fn addresses_keep_the_folder() {
        assert_eq!(file_url("https://files.example/", "v1/a+b.dmg"), "https://files.example/v1/a%2Bb.dmg");
    }
}
