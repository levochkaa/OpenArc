//! Sparkle appcasts, release downloads and the public release index. GitHub
//! Releases say which releases there are; their files come from the bucket
//! `script/release_files.py` fills (`crate::release_files`), or from GitHub,
//! which keeps a copy of the default edition's installers.

use crate::config::{Config, js_number};
use crate::error::{ApiError, ApiResult};
use crate::release_files::{self, StoredFile};
use axum::http::HeaderMap;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

pub const GITHUB_API_URL: &str = "https://api.github.com";
pub const APP_STORE_LOOKUP_URL: &str = "https://itunes.apple.com/lookup?id=6832347016&country=us";

/// How long the release list and appcasts read from GitHub stay fresh. Every
/// update check and download reads the list, and the release token allows
/// 5000 GitHub requests an hour.
const CACHE_TTL: Duration = Duration::from_secs(60);

/// Requests made while others wait for the cache give up after this long.
const GITHUB_TIMEOUT: Duration = Duration::from_secs(20);

/// How long a stale release list still answers while GitHub fails.
const STALE_TTL: Duration = Duration::from_secs(60 * 60);

#[derive(Clone, Debug, Deserialize)]
pub struct ReleaseAsset {
    pub id: i64,
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub content_type: Option<String>,
    #[serde(default)]
    pub size: Option<i64>,
    #[serde(default)]
    pub download_count: Option<i64>,
    /// The file's key in the bucket, when it comes from there.
    #[serde(skip)]
    pub stored: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
struct Release {
    id: i64,
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    body: Option<String>,
    html_url: String,
    draft: bool,
    prerelease: bool,
    created_at: String,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<ReleaseAsset>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Channel {
    Stable,
    Beta,
}

impl Channel {
    fn name(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Beta => "beta",
        }
    }
}

/// Release editions, each a bundle with its own engines (docs/releasing.md),
/// and each with an appcast of its own, `appcast-<edition>.xml`, which apps
/// name with `edition=<edition>`. `chrome` is the default one.
pub const EDITIONS: [&str; 4] = ["chrome", "full", "ladybird", "webkit"];

/// The edition names that file names carry: `OpenArc-<title>-<version>-<build>.dmg`.
/// `cef` names the archives of releases from before the Chrome engine
/// replaced CEF. Windows' and Linux's files name the system's web view by its
/// own name.
const EDITION_TITLES: [(&str, &str); 7] = [
    ("chrome", "Chrome"),
    ("full", "Full"),
    ("ladybird", "Ladybird"),
    ("webkit", "WebKit"),
    ("webkit", "WebView2"),
    ("webkit", "WebKitGTK"),
    ("cef", "CEF"),
];

pub const EDITION_ERROR: &str = "Release edition must be chrome, full, ladybird or webkit";

/// An edition with an appcast of its own. No edition, and `cef`, are what
/// apps from before the Chrome engine replaced CEF send (the cef edition,
/// and builds from before editions): they read the release's main appcast,
/// which a release with the cef edition filled with its appcast, and a later
/// one fills with the default edition's, without deltas, so those apps move
/// to it with a full download.
pub fn parse_edition(value: Option<&str>) -> ApiResult<Option<&'static str>> {
    match value {
        None | Some("cef") => Ok(None),
        Some(value) => EDITIONS
            .iter()
            .find(|edition| **edition == value)
            .map(|edition| Some(*edition))
            .ok_or_else(|| ApiError::status(400, EDITION_ERROR)),
    }
}

/// Platforms whose apps update from a feed of their own rather than Sparkle:
/// each release carries `desktop-<platform>.json`, which the Windows and
/// Linux updater (`Desktop/openarc-update`) reads.
pub const DESKTOP_PLATFORMS: [&str; 2] = ["windows", "linux"];

pub const DESKTOP_PLATFORM_ERROR: &str = "Desktop platform must be windows or linux";

pub fn parse_desktop_platform(value: &str) -> ApiResult<&'static str> {
    DESKTOP_PLATFORMS
        .iter()
        .find(|platform| **platform == value)
        .copied()
        .ok_or_else(|| ApiError::status(400, DESKTOP_PLATFORM_ERROR))
}

/// The platform a release file is for: `OpenArc-Windows-…` and the installer
/// formats of Linux; the rest (disk images, archives) are the Mac's.
fn asset_platform(asset_name: &str) -> &'static str {
    let name = asset_name.to_lowercase();
    if name.starts_with("openarc-windows-") || name.ends_with(".exe") || name.ends_with(".msi") {
        "windows"
    } else if name.starts_with("openarc-linux-")
        || name.ends_with(".appimage")
        || name.ends_with(".deb")
        || name.ends_with(".rpm")
    {
        "linux"
    } else if name.ends_with(".apk") {
        "android"
    } else {
        "macos"
    }
}

/// The edition of `OpenArc-Linux-<title>-<version>-<build>-x86_64.AppImage.zsync`,
/// as `script/release_linux.sh` names it; one without a title is from before
/// editions, with every engine.
fn appimage_zsync_edition(asset_name: &str) -> Option<&'static str> {
    if !asset_name.starts_with("OpenArc-Linux-") || !asset_name.ends_with("-x86_64.AppImage.zsync") {
        return None;
    }
    Some(asset_edition(asset_name).unwrap_or("full"))
}

/// The edition whose update information leads to `file`:
/// `OpenArc-<title>-x86_64.AppImage.zsync`, and `OpenArc-x86_64.AppImage.zsync`
/// of the images from before editions, which go on with every engine.
pub fn parse_appimage_zsync(file: &str) -> Option<&'static str> {
    let name = file.strip_prefix("OpenArc-")?.strip_suffix("x86_64.AppImage.zsync")?;
    if name.is_empty() {
        return Some("full");
    }
    let title = name.strip_suffix('-')?;
    EDITION_TITLES
        .iter()
        .find(|(edition, known)| *known == title && EDITIONS.contains(edition))
        .map(|(edition, _)| *edition)
}

/// The appcast without its `<sparkle:deltas>` blocks, so Sparkle downloads
/// the full archive.
pub fn without_deltas(appcast: &str) -> String {
    const OPEN: &str = "<sparkle:deltas>";
    const CLOSE: &str = "</sparkle:deltas>";
    let mut result = String::with_capacity(appcast.len());
    let mut rest = appcast;
    while let Some(start) = rest.find(OPEN) {
        let Some(length) = rest[start..].find(CLOSE) else { break };
        result.push_str(rest[..start].trim_end_matches([' ', '\t']));
        rest = &rest[start + length + CLOSE.len()..];
        rest = rest.strip_prefix("\r\n").or_else(|| rest.strip_prefix('\n')).unwrap_or(rest);
    }
    result.push_str(rest);
    result
}

/// The appcast with its items in reverse order. A release holds one item per
/// Mac architecture, Apple silicon first, and Sparkle takes the first of equal
/// versions the Mac can run. But while the app moves to another edition, its
/// version comparator calls equal versions ascending
/// (`BrowserEditionVersionComparator`), so Sparkle takes the last one, which
/// on Apple silicon would be the Intel build.
pub fn with_items_reversed(appcast: &str) -> String {
    const OPEN: &str = "<item>";
    const CLOSE: &str = "</item>";
    let mut items = Vec::new();
    let mut between = Vec::new();
    let mut rest = appcast;
    while let Some(start) = rest.find(OPEN) {
        let Some(length) = rest[start..].find(CLOSE) else { break };
        let end = start + length + CLOSE.len();
        between.push(&rest[..start]);
        items.push(&rest[start..end]);
        rest = &rest[end..];
    }
    let mut result = String::with_capacity(appcast.len());
    for (text, item) in between.iter().zip(items.iter().rev()) {
        result.push_str(text);
        result.push_str(item);
    }
    result.push_str(rest);
    result
}

/// `appcast.xml` → `appcast-webkit.xml`.
fn edition_appcast_asset(main_asset: &str, edition: &str) -> String {
    match main_asset.strip_suffix(".xml") {
        Some(stem) => format!("{stem}-{edition}.xml"),
        None => format!("{main_asset}-{edition}"),
    }
}

/// The edition an archive or disk image holds, from its name:
/// `OpenArc-WebKit-0.5.8-21.dmg` is WebKit's, and `OpenArc-0.5.7-20.dmg`,
/// from before editions, full. Windows' and Linux's name the system first
/// (`OpenArc-Windows-Full-…`), and packages end their own name with the edition
/// (`openarc-full_…`); a name without one there tells nothing.
fn asset_edition(asset_name: &str) -> Option<&'static str> {
    if let Some(package) = asset_name.strip_prefix("openarc-") {
        let (title, _) = package.split_once(['-', '_'])?;
        return title_edition(title);
    }
    let rest = asset_name.strip_prefix("OpenArc-")?;
    if let Some(desktop) = rest.strip_prefix("Windows-").or_else(|| rest.strip_prefix("Linux-")) {
        return title_edition(desktop.split_once('-')?.0);
    }
    if rest.starts_with(|character: char| character.is_ascii_digit()) {
        return Some("full");
    }
    let (title, version) = rest.split_once('-')?;
    if !version.starts_with(|character: char| character.is_ascii_digit()) {
        return None;
    }
    title_edition(title)
}

fn title_edition(title: &str) -> Option<&'static str> {
    EDITION_TITLES.iter().find(|(_, known)| known.eq_ignore_ascii_case(title)).map(|(edition, _)| *edition)
}

pub enum Download {
    /// Where the client downloads the file from, so it never passes through
    /// this server.
    Redirect(String),
    /// The asset body, when GitHub serves it without a redirect.
    Stream { asset: Box<ReleaseAsset>, response: Box<reqwest::Response> },
}

struct Cached<T> {
    fetched: Instant,
    value: T,
}

impl<T> Cached<T> {
    fn fresh(&self) -> bool {
        self.fetched.elapsed() < CACHE_TTL
    }
}

#[derive(Default)]
struct Cache {
    releases: Mutex<Option<Cached<Arc<Vec<Release>>>>>,
    /// The bucket's last answer, which stands in while the bucket gives none.
    stored_files: Mutex<HashMap<String, Vec<StoredFile>>>,
    app_store: Mutex<Option<Cached<Value>>>,
    /// Appcast texts by address.
    appcasts: Mutex<HashMap<String, Cached<String>>>,
}

#[derive(Clone)]
pub struct UpdatesService {
    http: reqwest::Client,
    /// Stops at GitHub's redirect to the signed asset URL.
    redirects: reqwest::Client,
    config: Arc<Config>,
    api_url: String,
    app_store_url: String,
    cache: Arc<Cache>,
}

impl UpdatesService {
    pub fn new(config: Arc<Config>, http: reqwest::Client, api_url: &str, app_store_url: &str) -> Self {
        let redirects = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(10))
            .read_timeout(Duration::from_secs(300))
            .build()
            .unwrap_or_else(|_| http.clone());
        Self {
            http,
            redirects,
            config,
            api_url: api_url.trim_end_matches('/').to_string(),
            app_store_url: app_store_url.to_string(),
            cache: Arc::default(),
        }
    }

    /// The newest release in the channel that carries the edition's appcast
    /// answers with it, so each edition keeps updating within itself; no
    /// edition reads the main appcast the same way. A channel without such a
    /// release yet serves an empty appcast, which Sparkle reads as up to date
    /// rather than as a failed check.
    pub async fn sparkle_appcast(&self, channel: Channel, edition: Option<&str>) -> ApiResult<String> {
        let releases = public_releases(self.fetch_releases().await?);
        let main = &self.config.update_appcast_asset;
        let name = edition.map_or_else(|| main.clone(), |edition| edition_appcast_asset(main, edition));
        let asset = releases
            .iter()
            .filter(|release| in_channel(release, channel))
            .find_map(|release| release.assets.iter().find(|asset| asset.name == name));
        match asset {
            Some(asset) => self.appcast_text(asset).await,
            None => Ok(EMPTY_APPCAST.to_string()),
        }
    }

    /// The newest release in the channel with a feed for `platform` answers
    /// with that feed; none yet answers `null`, which the updater reads as up
    /// to date. Beta reads the newest release of either kind, as for appcasts.
    pub async fn desktop_feed(&self, channel: Channel, platform: &str) -> ApiResult<String> {
        let name = format!("desktop-{platform}.json");
        let releases = public_releases(self.fetch_releases().await?);
        let asset = releases
            .iter()
            .filter(|release| in_channel(release, channel))
            .find_map(|release| release.assets.iter().find(|asset| asset.name == name));
        match asset {
            Some(asset) => self.appcast_text(asset).await,
            None => Ok("null".to_string()),
        }
    }

    /// The name of the edition's AppImage's `.zsync` in the newest release of
    /// the channel that carries one: AppImageUpdate and other tools follow the
    /// update information the image carries to it, then to the image the
    /// `.zsync` names beside itself.
    pub async fn newest_appimage_zsync(&self, channel: Channel, edition: &str) -> ApiResult<Option<String>> {
        let releases = public_releases(self.fetch_releases().await?);
        Ok(releases
            .iter()
            .filter(|release| in_channel(release, channel))
            .find_map(|release| {
                release.assets.iter().find(|asset| appimage_zsync_edition(&asset.name) == Some(edition))
            })
            .map(|asset| asset.name.clone()))
    }

    /// `relayed` is a client whose requests come over the Moscow relay, where
    /// the bucket's own address does not open.
    pub async fn sparkle_download(&self, asset_name: &str, relayed: bool) -> ApiResult<Download> {
        let releases = public_releases(self.fetch_releases().await?);
        let asset = releases
            .iter()
            .find_map(|release| release.assets.iter().find(|asset| asset.name == asset_name))
            .cloned()
            .ok_or_else(|| ApiError::status(404, format!("Release asset '{asset_name}' was not found")))?;
        self.download(asset, relayed).await
    }

    /// Only assets of published releases in the list download, so a request
    /// for any other id costs no GitHub request.
    pub async fn release_asset_download(&self, asset_id: &str, asset_name: &str, relayed: bool) -> ApiResult<Download> {
        let Some(asset_id) =
            asset_id.parse::<i64>().ok().filter(|_| asset_id.bytes().all(|byte| byte.is_ascii_digit()))
        else {
            return Err(ApiError::status(400, "Invalid release asset id"));
        };
        let releases = public_releases(self.fetch_releases().await?);
        let asset = releases
            .iter()
            .find_map(|release| release.assets.iter().find(|asset| asset.id == asset_id))
            // A mismatched name never fetches the asset body.
            .filter(|asset| asset.name == asset_name)
            .cloned()
            .ok_or_else(|| ApiError::status(404, format!("Release asset '{asset_name}' was not found")))?;
        self.download(asset, relayed).await
    }

    pub async fn release_index(
        &self,
        channel: Option<&str>,
        limit: Option<&str>,
        headers: &HeaderMap,
    ) -> ApiResult<Value> {
        let channel = match channel.unwrap_or("all") {
            "all" => None,
            other => Some(parse_channel(other)?),
        };
        let limit = match limit {
            None | Some("") => 20,
            Some(text) => match js_number(text) {
                Some(value) if value.fract() == 0.0 && (1.0..=100.0).contains(&value) => value as usize,
                _ => return Err(ApiError::status(400, "Release limit must be an integer from 1 to 100")),
            },
        };
        let releases = public_releases(self.fetch_releases().await?);
        let latest_stable = releases.iter().find(|release| !release.prerelease).map(|release| release.id);
        let base_url = self.public_base_url(headers);
        let serialized: Vec<Value> = releases
            .iter()
            .filter(|release| channel.is_none_or(|channel| release_channel(release) == channel))
            .take(limit)
            .map(|release| serialize_release(release, &base_url, latest_stable))
            .collect();
        Ok(json!({"releases": serialized}))
    }

    /// The release list, fetched at most once a minute: concurrent requests
    /// wait for one GitHub request. While GitHub fails, a list up to an hour
    /// old still answers.
    async fn fetch_releases(&self) -> ApiResult<Vec<Release>> {
        let mut cached = self.cache.releases.lock().await;
        if let Some(entry) = cached.as_ref().filter(|entry| entry.fresh()) {
            return Ok(entry.value.as_ref().clone());
        }
        match self.fetch_releases_from_github().await {
            Ok(mut releases) => {
                self.add_stored_files(&mut releases).await;
                let releases = Arc::new(releases);
                *cached = Some(Cached { fetched: Instant::now(), value: releases.clone() });
                Ok(releases.as_ref().clone())
            }
            Err(error) => match cached.as_ref().filter(|entry| entry.fetched.elapsed() < STALE_TTL) {
                Some(entry) => {
                    tracing::warn!(error = ?error, "GitHub releases lookup failed; serving the cached list");
                    Ok(entry.value.as_ref().clone())
                }
                None => Err(error),
            },
        }
    }

    /// Adds the bucket's files to their releases. While the bucket does not
    /// answer, files GitHub has too come from there.
    async fn add_stored_files(&self, releases: &mut [Release]) {
        let Some(storage) = &self.config.release_storage else { return };
        let mut known = self.cache.stored_files.lock().await;
        let reachable = match release_files::list(&self.http, &storage.bucket_url).await {
            Ok(files) => {
                *known = files;
                true
            }
            Err(error) => {
                tracing::warn!(error = ?error, "Release bucket listing failed; downloads fall back to GitHub");
                false
            }
        };
        for release in releases {
            for file in known.get(&release.tag_name).into_iter().flatten() {
                match release.assets.iter_mut().find(|asset| asset.name == file.name()) {
                    Some(asset) if reachable => asset.stored = Some(file.key.clone()),
                    Some(_) => {}
                    None => release.assets.push(ReleaseAsset {
                        id: file.id(),
                        name: file.name().to_owned(),
                        url: String::new(),
                        content_type: Some(release_files::content_type(file.name()).to_owned()),
                        size: Some(file.size),
                        download_count: None,
                        stored: Some(file.key.clone()),
                    }),
                }
            }
        }
    }

    /// The version of the iPhone and iPad app that the App Store has now, in the form the website's build reads the
    /// older ones in. Cached as the GitHub list is.
    pub async fn app_store_index(&self) -> ApiResult<Value> {
        let mut cached = self.cache.app_store.lock().await;
        if let Some(entry) = cached.as_ref().filter(|entry| entry.fresh()) {
            return Ok(entry.value.clone());
        }
        match self.fetch_app_store_index().await {
            Ok(index) => {
                *cached = Some(Cached { fetched: Instant::now(), value: index.clone() });
                Ok(index)
            }
            Err(error) => match cached.as_ref().filter(|entry| entry.fetched.elapsed() < STALE_TTL) {
                Some(entry) => {
                    tracing::warn!(error = ?error, "App Store lookup failed; serving the cached version");
                    Ok(entry.value.clone())
                }
                None => Err(error),
            },
        }
    }

    async fn fetch_app_store_index(&self) -> ApiResult<Value> {
        #[derive(Deserialize)]
        struct Lookup {
            results: Vec<App>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct App {
            version: String,
            current_version_release_date: String,
            #[serde(default)]
            release_notes: String,
        }
        let response = self.http.get(&self.app_store_url).timeout(GITHUB_TIMEOUT).send().await?;
        if !response.status().is_success() {
            return Err(ApiError::status(502, format!("App Store lookup failed with {}", response.status().as_u16())));
        }
        let lookup: Lookup = response.json().await?;
        let releases: Vec<Value> = lookup
            .results
            .iter()
            .map(|app| {
                json!({
                    "version": app.version,
                    "publishedAt": app.current_version_release_date,
                    "notes": app.release_notes,
                })
            })
            .collect();
        Ok(json!({"releases": releases}))
    }

    async fn fetch_releases_from_github(&self) -> ApiResult<Vec<Release>> {
        let repository = self.repository()?;
        let response = self
            .github(
                &format!("{}/repos/{repository}/releases?per_page=100", self.api_url),
                "application/vnd.github+json",
            )
            .timeout(GITHUB_TIMEOUT)
            .send()
            .await?;
        if !response.status().is_success() {
            let status = response.status().as_u16();
            return Err(ApiError::status(status, format!("GitHub releases lookup failed with {status}")));
        }
        Ok(response.json().await?)
    }

    async fn appcast_text(&self, asset: &ReleaseAsset) -> ApiResult<String> {
        let mut cached = self.cache.appcasts.lock().await;
        let address = asset.stored.as_ref().unwrap_or(&asset.url).clone();
        if let Some(entry) = cached.get(&address).filter(|entry| entry.fresh()) {
            return Ok(entry.value.clone());
        }
        let text = self.fetch_asset(asset).await?.text().await?;
        let text = canonical_feed_urls(text);
        cached.retain(|_, entry| entry.fresh());
        cached.insert(address, Cached { fetched: Instant::now(), value: text.clone() });
        Ok(text)
    }

    /// A stored file is the CDN's to send, or the reverse proxy's under
    /// `/files/` to a relayed client. GitHub answers an asset request with a
    /// redirect to a short-lived signed URL, which the client follows itself.
    async fn download(&self, asset: ReleaseAsset, relayed: bool) -> ApiResult<Download> {
        if let (Some(key), Some(storage)) = (&asset.stored, &self.config.release_storage) {
            let base = if relayed { "/files" } else { &storage.cdn_url };
            return Ok(Download::Redirect(release_files::file_url(base, key)));
        }
        let response = self.github_with(&self.redirects, &asset.url, "application/octet-stream").send().await?;
        if response.status().is_redirection() {
            let location = response
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|value| value.to_str().ok())
                .and_then(|location| url::Url::parse(&asset.url).ok()?.join(location).ok())
                .ok_or_else(|| ApiError::status(502, "GitHub asset redirect has no location"))?;
            return Ok(Download::Redirect(location.to_string()));
        }
        if !response.status().is_success() {
            let status = response.status().as_u16();
            return Err(ApiError::status(status, format!("GitHub asset download failed with {status}")));
        }
        Ok(Download::Stream { asset: Box::new(asset), response: Box::new(response) })
    }

    async fn fetch_asset(&self, asset: &ReleaseAsset) -> ApiResult<reqwest::Response> {
        let request = match (&asset.stored, &self.config.release_storage) {
            (Some(key), Some(storage)) => self.http.get(release_files::file_url(&storage.bucket_url, key)),
            _ => self.github(&asset.url, "application/octet-stream"),
        };
        let response = request.timeout(GITHUB_TIMEOUT).send().await?;
        if !response.status().is_success() {
            let status = response.status().as_u16();
            return Err(ApiError::status(status, format!("Release asset download failed with {status}")));
        }
        Ok(response)
    }

    fn repository(&self) -> ApiResult<&str> {
        self.config
            .github_release_repository
            .as_deref()
            .filter(|repository| !repository.is_empty())
            .ok_or_else(|| ApiError::status(503, "GITHUB_RELEASE_REPOSITORY is not configured"))
    }

    fn github(&self, url: &str, accept: &str) -> reqwest::RequestBuilder {
        self.github_with(&self.http, url, accept)
    }

    fn github_with(&self, client: &reqwest::Client, url: &str, accept: &str) -> reqwest::RequestBuilder {
        let mut request = client
            .get(url)
            .header("Accept", accept)
            .header("User-Agent", "OpenArc Update Server")
            .header("X-GitHub-Api-Version", "2026-03-10");
        if !self.config.github_release_token.is_empty() {
            request = request.bearer_auth(&self.config.github_release_token);
        }
        request
    }

    fn public_base_url(&self, headers: &HeaderMap) -> String {
        if let Some(url) = &self.config.public_base_url {
            return url.clone();
        }
        let first = |name: &str| {
            headers
                .get(name)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.split(',').next())
                .map(|value| value.trim().to_string())
        };
        let host = first("x-forwarded-host")
            .or_else(|| headers.get("host").and_then(|value| value.to_str().ok()).map(str::to_string))
            .unwrap_or_else(|| format!("{}:{}", self.config.host, self.config.port));
        let protocol = first("x-forwarded-proto").unwrap_or_else(|| {
            if host.starts_with("localhost") || host.starts_with("127.0.0.1") { "http" } else { "https" }.to_string()
        });
        format!("{protocol}://{host}")
    }
}

pub fn parse_channel(value: &str) -> ApiResult<Channel> {
    match value {
        "stable" => Ok(Channel::Stable),
        "beta" => Ok(Channel::Beta),
        _ => Err(ApiError::status(400, "Release channel must be stable or beta")),
    }
}

/// `attachment` with the asset name, without quotes or line breaks that could
/// end the header.
pub fn content_disposition(asset_name: &str) -> String {
    let name: String = asset_name.chars().filter(|character| !matches!(character, '"' | '\r' | '\n')).collect();
    format!("attachment; filename=\"{name}\"")
}

const EMPTY_APPCAST: &str = concat!(
    r#"<?xml version="1.0" encoding="utf-8"?>"#,
    "\n",
    r#"<rss version="2.0" xmlns:sparkle="http://www.andymatuschak.org/xml-namespaces/sparkle">"#,
    "<channel><title>OpenArc</title></channel></rss>\n",
);

fn release_channel(release: &Release) -> Channel {
    if release.prerelease { Channel::Beta } else { Channel::Stable }
}

/// Whether a channel serves a release. Beta serves releases of either kind,
/// so a stable release newer than the last pre-release reaches beta users too.
fn in_channel(release: &Release, channel: Channel) -> bool {
    channel == Channel::Beta || release_channel(release) == Channel::Stable
}

/// Published releases, newest first.
fn public_releases(releases: Vec<Release>) -> Vec<Release> {
    let mut releases: Vec<Release> = releases.into_iter().filter(|release| !release.draft).collect();
    let date = |release: &Release| {
        let text = release.published_at.as_deref().unwrap_or(&release.created_at);
        chrono::DateTime::parse_from_rfc3339(text).map(|date| date.timestamp_millis()).unwrap_or(i64::MIN)
    };
    releases.sort_by_key(|release| std::cmp::Reverse(date(release)));
    releases
}

fn serialize_release(release: &Release, base_url: &str, latest_stable: Option<i64>) -> Value {
    let name = release.name.as_deref().map(str::trim).filter(|name| !name.is_empty()).unwrap_or(&release.tag_name);
    let published = release.published_at.as_deref().unwrap_or(&release.created_at);
    let assets: Vec<Value> = release
        .assets
        .iter()
        .filter(|asset| {
            let name = asset.name.to_lowercase();
            !name.ends_with(".xml") && !name.ends_with(".md") && !name.ends_with(".delta") && !name.ends_with(".json")
        })
        .map(|asset| {
            let path = format!("/v1/releases/assets/{}/{}", asset.id, encode_uri_component(&asset.name));
            let download_url = url::Url::parse(base_url)
                .and_then(|base| base.join(&path))
                .map(|url| url.to_string())
                .unwrap_or_else(|_| format!("{}{path}", base_url.trim_end_matches('/')));
            json!({
                "id": asset.id,
                "name": asset.name,
                "contentType": asset.content_type.as_deref().unwrap_or("application/octet-stream"),
                "size": asset.size,
                "downloadCount": asset.download_count,
                "downloadURL": download_url,
                "edition": asset_edition(&asset.name),
                "platform": asset_platform(&asset.name),
            })
        })
        .collect();
    json!({
        "id": release.id,
        "tagName": release.tag_name,
        "name": name,
        "channel": release_channel(release).name(),
        "isLatestStable": Some(release.id) == latest_stable,
        "publishedAt": if published.is_empty() { Value::Null } else { json!(published) },
        "htmlURL": release.html_url,
        "notes": release.body.as_deref().unwrap_or(""),
        "assets": assets,
    })
}

/// JavaScript's `encodeURIComponent`.
pub(crate) fn encode_uri_component(text: &str) -> String {
    let mut output = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            output.push(byte as char);
        } else {
            output.push_str(&format!("%{byte:02X}"));
        }
    }
    output
}

// Published Sparkle and desktop feeds embed the old URLs. The signatures cover
// the downloaded files. Keep the archived manifests and their assets intact.
fn canonical_feed_urls(text: String) -> String {
    text.replace("https://api.openarc.su/downloads/", "https://api.openarcbrowser.app/downloads/")
        .replace("https://openarc.su/", "https://openarcbrowser.app/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_normal_filenames_in_content_disposition() {
        assert_eq!(content_disposition("OpenArc-1.2.3.dmg"), "attachment; filename=\"OpenArc-1.2.3.dmg\"");
    }

    #[test]
    fn removes_header_injection_characters_from_content_disposition_filenames() {
        let header = content_disposition("OpenArc\r\nX-Injected: yes \"Beta\".dmg");
        assert_eq!(header, "attachment; filename=\"OpenArcX-Injected: yes Beta.dmg\"");
        assert!(!header.contains(['\r', '\n']));
    }

    fn release(id: i64, prerelease: bool, published_at: &str) -> Release {
        Release {
            id,
            tag_name: format!("v{id}"),
            name: None,
            body: None,
            html_url: String::new(),
            draft: false,
            prerelease,
            created_at: published_at.to_string(),
            published_at: Some(published_at.to_string()),
            assets: Vec::new(),
        }
    }

    #[test]
    fn beta_follows_the_newest_release_and_stable_skips_pre_releases() {
        let stable = release(1, false, "2026-10-01T00:00:00Z");
        let beta = release(2, true, "2026-10-02T00:00:00Z");
        let newer_stable = release(3, false, "2026-10-03T00:00:00Z");
        let newest = |releases: &[&Release], channel| {
            public_releases(releases.iter().map(|release| (*release).clone()).collect())
                .into_iter()
                .find(|release| in_channel(release, channel))
                .map(|release| release.id)
        };

        assert_eq!(newest(&[&stable, &beta], Channel::Stable), Some(1));
        assert_eq!(newest(&[&stable, &beta], Channel::Beta), Some(2));
        assert_eq!(newest(&[&stable, &beta, &newer_stable], Channel::Beta), Some(3));
        assert_eq!(newest(&[&beta], Channel::Stable), None);
    }

    #[test]
    fn editions_parse_and_name_their_appcasts() {
        assert_eq!(parse_edition(None).unwrap(), None);
        assert_eq!(parse_edition(Some("cef")).unwrap(), None);
        assert_eq!(parse_edition(Some("full")).unwrap(), Some("full"));
        assert_eq!(parse_edition(Some("ladybird")).unwrap(), Some("ladybird"));
        assert_eq!(parse_edition(Some("chrome")).unwrap(), Some("chrome"));
        assert_eq!(parse_edition(Some("webkit")).unwrap(), Some("webkit"));
        assert!(parse_edition(Some("chromium")).is_err());
        assert!(parse_edition(Some("WebKit")).is_err());
        assert!(parse_edition(Some("")).is_err());
        assert_eq!(edition_appcast_asset("appcast.xml", "ladybird"), "appcast-ladybird.xml");
    }

    #[test]
    fn archived_feeds_use_the_current_download_and_website_hosts() {
        let xml = r#"<enclosure url="https://api.openarc.su/downloads/x.zip" sparkle:edSignature="abc"/>"#;
        assert_eq!(
            canonical_feed_urls(xml.to_string()),
            r#"<enclosure url="https://api.openarcbrowser.app/downloads/x.zip" sparkle:edSignature="abc"/>"#
        );
        let feed = r#"{"page":"https://openarc.su/download","url":"https://api.openarc.su/downloads/x.exe"}"#;
        assert_eq!(
            canonical_feed_urls(feed.to_string()),
            r#"{"page":"https://openarcbrowser.app/download","url":"https://api.openarcbrowser.app/downloads/x.exe"}"#
        );
        let other = "https://openarc.su.example.com/ https://api.openarc.su/custom/";
        assert_eq!(canonical_feed_urls(other.to_string()), other);
    }

    #[test]
    fn deltas_leave_the_appcast() {
        let appcast = "<item>\n  <enclosure url=\"a.zip\"/>\n  <sparkle:deltas>\n    <enclosure url=\"a.delta\"/>\n  </sparkle:deltas>\n</item>\n<item><sparkle:deltas><x/></sparkle:deltas></item>";
        assert_eq!(without_deltas(appcast), "<item>\n  <enclosure url=\"a.zip\"/>\n</item>\n<item></item>");
        assert_eq!(without_deltas("<item><sparkle:deltas>"), "<item><sparkle:deltas>");
    }

    #[test]
    fn items_of_an_appcast_change_places() {
        let appcast = "<channel>\n  <item>arm64</item>\n  <item>x64</item>\n</channel>";
        assert_eq!(with_items_reversed(appcast), "<channel>\n  <item>x64</item>\n  <item>arm64</item>\n</channel>");
        for unchanged in ["<channel><item>one</item></channel>", "<channel><item>cut", EMPTY_APPCAST] {
            assert_eq!(with_items_reversed(unchanged), unchanged);
        }
    }

    #[test]
    fn asset_names_tell_their_edition() {
        assert_eq!(asset_edition("OpenArc-Chrome-0.6.1-41-arm64.dmg"), Some("chrome"));
        assert_eq!(asset_edition("OpenArc-Full-0.6.1-41-x64.zip"), Some("full"));
        assert_eq!(asset_edition("OpenArc-Chrome-arm64-41-40.delta"), None);
        assert_eq!(asset_edition("OpenArc-0.5.7-20.dmg"), Some("full"));
        assert_eq!(asset_edition("OpenArc-0.5.7-20.zip"), Some("full"));
        assert_eq!(asset_edition("OpenArc-Full-0.5.8-21.dmg"), Some("full"));
        assert_eq!(asset_edition("OpenArc-WebKit-0.5.8-21.dmg"), Some("webkit"));
        assert_eq!(asset_edition("OpenArc-CEF-0.5.8-21.zip"), Some("cef"));
        assert_eq!(asset_edition("OpenArc-Chrome-0.5.8-21.dmg"), Some("chrome"));
        assert_eq!(asset_edition("OpenArc-Chromium-0.5.8-21.dmg"), None);
        assert_eq!(asset_edition("OpenArc-Ladybird-0.5.8-21.dmg"), Some("ladybird"));
        assert_eq!(asset_edition("OpenArc-Nightly-0.5.8-21.dmg"), None);
        assert_eq!(asset_edition("OpenArc-WebKit.dmg"), None);
        assert_eq!(asset_edition("Notes.txt"), None);
        assert_eq!(asset_edition("OpenArc-Windows-Chrome-0.6.1-41-x64-setup.exe"), Some("chrome"));
        assert_eq!(asset_edition("OpenArc-Windows-WebView2-0.6.1-41-arm64-setup.exe"), Some("webkit"));
        assert_eq!(asset_edition("OpenArc-Linux-WebKitGTK-0.6.1-41-x86_64.AppImage"), Some("webkit"));
        assert_eq!(asset_edition("OpenArc-Windows-0.6.0-40-x64-setup.exe"), None);
        assert_eq!(asset_edition("openarc-full_0.6.1.41-1_amd64.deb"), Some("full"));
        assert_eq!(asset_edition("openarc-ladybird-0.6.1.41-1.x86_64.rpm"), Some("ladybird"));
        assert_eq!(asset_edition("openarc_0.6.1.41-1_amd64.deb"), None);
        assert_eq!(asset_edition("openarc-0.6.1.41-1.x86_64.rpm"), None);
    }

    #[test]
    fn asset_names_tell_their_platform() {
        assert_eq!(asset_platform("OpenArc-CEF-0.5.8-21.dmg"), "macos");
        assert_eq!(asset_platform("OpenArc-0.5.7-20.zip"), "macos");
        assert_eq!(asset_platform("OpenArc-Windows-0.5.10-27-x64-setup.exe"), "windows");
        assert_eq!(asset_platform("OpenArc-0.5.10-27-x86_64.AppImage"), "linux");
        assert_eq!(asset_platform("openarc_0.5.10-27_amd64.deb"), "linux");
        assert_eq!(asset_platform("OpenArc-Linux-0.5.10-27-x86_64.AppImage.zsync"), "linux");
        assert_eq!(asset_platform("OpenArc-Android-0.6.2-42-arm64.apk"), "android");
        assert_eq!(asset_platform("openarc-0.5.10.27-1.x86_64.rpm"), "linux");
        assert_eq!(appimage_zsync_edition("OpenArc-Linux-0.5.10-27-x86_64.AppImage.zsync"), Some("full"));
        assert_eq!(appimage_zsync_edition("OpenArc-Linux-Chrome-0.6.1-41-x86_64.AppImage.zsync"), Some("chrome"));
        assert_eq!(appimage_zsync_edition("OpenArc-Linux-0.5.10-27-x86_64.AppImage"), None);
        assert_eq!(parse_appimage_zsync("OpenArc-x86_64.AppImage.zsync"), Some("full"));
        assert_eq!(parse_appimage_zsync("OpenArc-Chrome-x86_64.AppImage.zsync"), Some("chrome"));
        assert_eq!(parse_appimage_zsync("OpenArc-WebKitGTK-x86_64.AppImage.zsync"), Some("webkit"));
        assert_eq!(parse_appimage_zsync("OpenArc-CEF-x86_64.AppImage.zsync"), None);
        assert_eq!(parse_appimage_zsync("OpenArc-aarch64.AppImage.zsync"), None);
        assert!(parse_desktop_platform("windows").is_ok() && parse_desktop_platform("linux").is_ok());
        assert!(parse_desktop_platform("macos").is_err() && parse_desktop_platform("Windows").is_err());
    }

    #[test]
    fn encodes_asset_names_like_encode_uri_component() {
        assert_eq!(encode_uri_component("OpenArc Beta (1).dmg"), "OpenArc%20Beta%20(1).dmg");
        assert_eq!(encode_uri_component("ü/?#"), "%C3%BC%2F%3F%23");
    }
}
