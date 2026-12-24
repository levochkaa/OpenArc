//! Updates for the Windows and Linux builds, which have no Sparkle: the release feed the server serves for each
//! platform and channel, the download, its check against the release key, and the install.
//!
//! A release carries `desktop-<os>.json` ([`Feed`]) beside the Mac's appcasts; the server answers
//! `/v1/desktop/<os>/<channel>.json` with the newest one in the channel (docs/releasing.md). Every file the feed
//! lists is signed with the same Ed25519 key as the Mac's Sparkle archives (`OPENARC_SPARKLE_PUBLIC_KEY` in
//! `project.yml`), over the file's bytes, as `sparkle:edSignature` is: the app installs only a file that matches its
//! size, SHA-256 and signature.
//!
//! The crate does no networking and draws nothing: the shell hands it a [`Transport`] (WinHTTP, libcurl) and shows
//! what it finds. The platform modules put a downloaded update in place.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use sha2::Digest as _;

/// The version this build reports, `MARKETING_VERSION` in `project.yml` unless the build replaced it.
pub const VERSION: &str = env!("OPENARC_MARKETING_VERSION");
/// The build number updates compare, `CURRENT_PROJECT_VERSION` unless the build replaced it.
pub const BUILD: u64 = parse_build(env!("OPENARC_BUILD_NUMBER"));
/// The release key's public half, base64: Sparkle's EdDSA key.
pub const PUBLIC_KEY: &str = env!("OPENARC_UPDATE_PUBLIC_KEY");
/// The server that serves the feed.
pub const SERVER: &str = "https://api.openarcbrowser.app";
/// Replaces the feed's whole URL (`{os}` and `{channel}` filled in), for a test server.
pub const FEED_URL_VARIABLE: &str = "OPENARC_UPDATE_FEED_URL";
/// The switch of the launch that follows an update (the Windows installer's, the replaced AppImage's): where the
/// person already started the app again, that launch opens nothing more.
pub const RELAUNCH_SWITCH: &str = "--after-update";

const fn parse_build(text: &str) -> u64 {
    let bytes = text.as_bytes();
    let mut value = 0u64;
    let mut index = 0;
    while index < bytes.len() {
        let digit = bytes[index];
        if !digit.is_ascii_digit() {
            return 0;
        }
        value = value * 10 + (digit - b'0') as u64;
        index += 1;
    }
    value
}

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{asset_kinds, can_install_in_place, install, launch_after_install};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{asset_kinds, can_install_in_place, install, installed, set_arguments};

/// The Mac updates through Sparkle.
#[cfg(not(any(windows, target_os = "linux")))]
mod other {
    pub fn asset_kinds() -> &'static [&'static str] {
        &[]
    }

    pub fn can_install_in_place() -> bool {
        false
    }

    pub fn install(_staged: &super::Staged, _relaunch: bool, _without: &[&str]) -> anyhow::Result<()> {
        anyhow::bail!("this platform updates through Sparkle")
    }
}
#[cfg(not(any(windows, target_os = "linux")))]
pub use other::{asset_kinds, can_install_in_place, install};

mod edition;
pub use edition::{DEFAULT_EDITION, EDITIONS, edition_of, installed_edition, offered_editions, resolve_edition};

/// The platform's name in the feed's path: `windows`, `linux`.
pub const OS: &str = std::env::consts::OS;
/// The processor the files are for: `x86_64`, `aarch64`.
pub const ARCH: &str = std::env::consts::ARCH;

/// A release, as `desktop-<os>.json` describes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Feed {
    pub version: String,
    pub build: u64,
    /// RFC 3339.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published: Option<String>,
    /// The release notes, Markdown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    /// Where a person downloads the release by hand, when the app cannot install it itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<String>,
    pub assets: Vec<Asset>,
}

/// One file of a release.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asset {
    /// `exe` (the Windows installer), `appimage`, `deb`, `rpm`.
    pub kind: String,
    pub arch: String,
    /// The engines the file carries ([`EDITIONS`]). Releases from before editions name none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edition: Option<String>,
    /// The file's name, as the release and the download keep it.
    pub name: String,
    pub url: String,
    pub size: u64,
    /// Lowercase hex.
    pub sha256: String,
    /// Ed25519 over the file's bytes, base64.
    pub signature: String,
}

impl Asset {
    fn check_architecture(&self) -> Result<()> {
        ensure!(self.arch == ARCH, "update architecture {} does not match {ARCH}", self.arch);
        Ok(())
    }
}

impl Feed {
    /// The feed the server answered; `None` for a channel without a release for this platform yet, which the server
    /// answers with an empty body or `null`.
    pub fn parse(bytes: &[u8]) -> Result<Option<Self>> {
        let text = std::str::from_utf8(bytes).context("the feed is not UTF-8")?.trim();
        if text.is_empty() || text == "null" {
            return Ok(None);
        }
        let feed: Self = serde_json::from_str(text).context("cannot read the feed")?;
        Ok(Some(feed))
    }

    /// The first asset of `kinds`, in their order, built for `arch` and `edition`; one that names no edition (a
    /// release from before editions) serves them all.
    pub fn asset(&self, kinds: &[&str], arch: &str, edition: &str) -> Option<&Asset> {
        let find = |wanted: Option<&str>| {
            kinds.iter().find_map(|kind| {
                self.assets
                    .iter()
                    .find(|asset| asset.kind == *kind && asset.arch == arch && asset.edition.as_deref() == wanted)
            })
        };
        find(Some(edition)).or_else(|| find(None))
    }

    /// Where to send a person who downloads the update by hand: the feed's page, or the asset itself.
    pub fn download_page<'a>(&'a self, asset: Option<&'a Asset>) -> Option<&'a str> {
        self.page.as_deref().or(asset.map(|asset| asset.url.as_str()))
    }
}

/// The feed's URL for this platform and `channel` (`stable`, `beta`).
pub fn feed_url(os: &str, channel: &str) -> String {
    match std::env::var(FEED_URL_VARIABLE) {
        Ok(url) if !url.is_empty() => url.replace("{os}", os).replace("{channel}", channel),
        _ => format!("{SERVER}/v1/desktop/{os}/{channel}.json"),
    }
}

fn decode_key<const N: usize>(text: &str, what: &str) -> Result<[u8; N]> {
    let bytes =
        base64::engine::general_purpose::STANDARD.decode(text.trim()).with_context(|| format!("{what}: not base64"))?;
    bytes.try_into().map_err(|bytes: Vec<u8>| anyhow::anyhow!("{what}: {} bytes, not {N}", bytes.len()))
}

/// Whether `signature` (base64) is the release key's over `bytes`.
pub fn verify_signature(bytes: &[u8], signature: &str, public_key: &str) -> Result<()> {
    let key = ed25519_dalek::VerifyingKey::from_bytes(&decode_key::<32>(public_key, "the public key")?)
        .context("not an Ed25519 public key")?;
    let signature = ed25519_dalek::Signature::from_bytes(&decode_key::<64>(signature, "the signature")?);
    key.verify_strict(bytes, &signature).context("the signature does not match the release key")
}

/// Checks a downloaded file against its asset: size, SHA-256, and the signature with `public_key`.
pub fn verify_file(path: &Path, asset: &Asset, public_key: &str) -> Result<()> {
    ensure!(!public_key.is_empty(), "this build has no release key to check updates with");
    let bytes = std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
    ensure!(bytes.len() as u64 == asset.size, "{} is {} bytes, the feed says {}", asset.name, bytes.len(), asset.size);
    let digest = hex(&sha2::Sha256::digest(&bytes));
    ensure!(digest.eq_ignore_ascii_case(&asset.sha256), "{}'s SHA-256 does not match the feed", asset.name);
    verify_signature(&bytes, &asset.signature, public_key)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex(&sha2::Sha256::digest(bytes))
}

/// A private key, base64, as Sparkle's `generate_keys -x` exports it: the 32-byte seed, or the older 96 bytes (the
/// expanded secret, then the public key). Also takes seed and public key together (64 bytes).
pub struct SigningKey {
    expanded: ed25519_dalek::hazmat::ExpandedSecretKey,
    public: ed25519_dalek::VerifyingKey,
}

impl SigningKey {
    pub fn from_base64(text: &str) -> Result<Self> {
        let bytes =
            base64::engine::general_purpose::STANDARD.decode(text.trim()).context("the private key is not base64")?;
        match bytes.len() {
            32 | 64 => {
                let seed: [u8; 32] = bytes[..32].try_into()?;
                let key = ed25519_dalek::SigningKey::from_bytes(&seed);
                let public = key.verifying_key();
                if bytes.len() == 64 {
                    ensure!(bytes[32..] == public.to_bytes(), "the private key's public half does not match its seed");
                }
                Ok(Self { expanded: ed25519_dalek::hazmat::ExpandedSecretKey::from(&seed), public })
            }
            96 => {
                let secret: [u8; 64] = bytes[..64].try_into()?;
                let public = ed25519_dalek::VerifyingKey::from_bytes(&bytes[64..].try_into()?)
                    .context("not an Ed25519 public key")?;
                Ok(Self { expanded: ed25519_dalek::hazmat::ExpandedSecretKey::from_bytes(&secret), public })
            }
            length => bail!("the private key is {length} bytes; expected 32 or 96"),
        }
    }

    /// A new key's seed, base64, from the system's random source.
    pub fn generate_seed(random: [u8; 32]) -> String {
        base64::engine::general_purpose::STANDARD.encode(random)
    }

    pub fn public_key(&self) -> String {
        base64::engine::general_purpose::STANDARD.encode(self.public.to_bytes())
    }

    /// The signature of `bytes`, base64.
    pub fn sign(&self, bytes: &[u8]) -> String {
        let signature = ed25519_dalek::hazmat::raw_sign::<sha2::Sha512>(&self.expanded, bytes, &self.public);
        base64::engine::general_purpose::STANDARD.encode(signature.to_bytes())
    }
}

/// How the updater reaches the network: the shell's own HTTP (WinHTTP on Windows, libcurl on Linux).
pub trait Transport: Send + Sync {
    /// A small answer's body; an error for anything but 2xx (an empty body for 204).
    fn get(&self, url: &str) -> Result<Vec<u8>>;
    /// Saves a large answer to `destination`.
    fn download(&self, url: &str, destination: &Path) -> Result<()>;
}

/// A downloaded, checked update waiting to be installed. Kept in `staged.json` beside it, so a later launch or quit
/// installs it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Staged {
    pub version: String,
    pub build: u64,
    pub path: PathBuf,
    pub asset: Asset,
}

impl Staged {
    /// Checks the file again, right before it runs or replaces the app.
    pub fn verify(&self) -> Result<()> {
        self.asset.check_architecture()?;
        verify_file(&self.path, &self.asset, PUBLIC_KEY)
    }
}

const STAGED_FILE: &str = "staged.json";

/// Whether a file of `build` and `edition` updates an install: a newer build does, and so does the same build of
/// another edition, which is how a change of edition installs without waiting for the next release.
fn updates(build: u64, edition: Option<&str>, current_build: u64, installed: &str) -> bool {
    build > current_build || (build == current_build && edition.is_some_and(|edition| edition != installed))
}

/// Checks the feed and downloads updates into a folder of the app's data.
pub struct Updater<T: Transport> {
    transport: T,
    directory: PathBuf,
    current_build: u64,
    installed_edition: String,
    public_key: String,
}

impl<T: Transport> Updater<T> {
    /// Updates of this build (`BUILD`, `PUBLIC_KEY`), downloaded into `directory`.
    pub fn new(transport: T, directory: PathBuf) -> Self {
        Self::with_build(transport, directory, BUILD, installed_edition(), PUBLIC_KEY.to_owned())
    }

    pub fn with_build(
        transport: T,
        directory: PathBuf,
        current_build: u64,
        installed_edition: &str,
        public_key: String,
    ) -> Self {
        Self { transport, directory, current_build, installed_edition: installed_edition.to_owned(), public_key }
    }

    pub fn directory(&self) -> &Path {
        &self.directory
    }

    /// The channel's release, if it is newer than this build, or is this build and carries the chosen `edition`,
    /// which is not the installed one.
    pub fn check(&self, channel: &str, edition: &str) -> Result<Option<Feed>> {
        let url = feed_url(OS, channel);
        let body = self.transport.get(&url).with_context(|| format!("cannot load {url}"))?;
        Ok(Feed::parse(&body)?.filter(|feed| {
            let carried = feed.assets.iter().any(|asset| asset.edition.as_deref() == Some(edition));
            updates(feed.build, carried.then_some(edition), self.current_build, &self.installed_edition)
        }))
    }

    /// Downloads `asset` of `feed` and checks it; a file already downloaded and checked is kept.
    pub fn download(&self, feed: &Feed, asset: &Asset) -> Result<Staged> {
        asset.check_architecture()?;
        ensure!(
            !asset.name.is_empty() && !asset.name.contains(['/', '\\']) && asset.name != "." && asset.name != "..",
            "the asset's name is not a file name: {:?}",
            asset.name
        );
        std::fs::create_dir_all(&self.directory)
            .with_context(|| format!("cannot create {}", self.directory.display()))?;
        let path = self.directory.join(&asset.name);
        let staged =
            Staged { version: feed.version.clone(), build: feed.build, path: path.clone(), asset: asset.clone() };
        if self.staged().as_ref() == Some(&staged) && verify_file(&path, asset, &self.public_key).is_ok() {
            return Ok(staged);
        }
        self.clear_staged();
        let partial = self.directory.join(format!("{}.part", asset.name));
        std::fs::remove_file(&partial).ok();
        self.transport.download(&asset.url, &partial).with_context(|| format!("cannot download {}", asset.url))?;
        if let Err(error) = verify_file(&partial, asset, &self.public_key) {
            std::fs::remove_file(&partial).ok();
            return Err(error);
        }
        std::fs::rename(&partial, &path).with_context(|| format!("cannot move the download to {}", path.display()))?;
        let record = serde_json::to_vec_pretty(&staged)?;
        std::fs::write(self.directory.join(STAGED_FILE), record).context("cannot record the download")?;
        Ok(staged)
    }

    /// The profile survives a change of processor. Only resume a newer update for this binary.
    pub fn staged(&self) -> Option<Staged> {
        let record = std::fs::read(self.directory.join(STAGED_FILE)).ok()?;
        let staged: Staged = serde_json::from_slice(&record).ok()?;
        staged.asset.check_architecture().ok()?;
        let edition = staged.asset.edition.as_deref();
        (updates(staged.build, edition, self.current_build, &self.installed_edition)
            && staged.path.starts_with(&self.directory)
            && staged.path.is_file())
        .then_some(staged)
    }

    /// Forgets the downloaded update and deletes the folder's files (an installed update's installer too).
    pub fn clear_staged(&self) {
        if let Ok(entries) = std::fs::read_dir(&self.directory) {
            for entry in entries.flatten() {
                if entry.file_type().is_ok_and(|kind| kind.is_file()) {
                    std::fs::remove_file(entry.path()).ok();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{collections::HashMap, sync::Mutex};

    use super::*;

    struct Files(Mutex<HashMap<String, Vec<u8>>>);

    impl Transport for Files {
        fn get(&self, url: &str) -> Result<Vec<u8>> {
            self.0.lock().unwrap().get(url).cloned().context("404")
        }

        fn download(&self, url: &str, destination: &Path) -> Result<()> {
            Ok(std::fs::write(destination, self.get(url)?)?)
        }
    }

    fn key() -> SigningKey {
        let mut seed = [0u8; 32];
        getrandom::fill(&mut seed).unwrap();
        SigningKey::from_base64(&SigningKey::generate_seed(seed)).unwrap()
    }

    fn release(key: &SigningKey, build: u64, installer: &[u8]) -> Feed {
        Feed {
            version: "0.5.10".into(),
            build,
            published: None,
            notes: Some("Notes".into()),
            page: None,
            assets: vec![Asset {
                kind: "exe".into(),
                arch: ARCH.into(),
                edition: None,
                name: format!("OpenArc-{build}-setup.exe"),
                url: format!("https://example.test/OpenArc-{build}-setup.exe"),
                size: installer.len() as u64,
                sha256: sha256_hex(installer),
                signature: key.sign(installer),
            }],
        }
    }

    fn temporary_directory(name: &str) -> PathBuf {
        let directory = std::env::temp_dir().join(format!("openarc-update-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&directory).ok();
        directory
    }

    #[test]
    fn a_signature_checks_only_with_its_key_and_bytes() {
        let (key, other) = (key(), key());
        let signature = key.sign(b"installer");
        assert!(verify_signature(b"installer", &signature, &key.public_key()).is_ok());
        assert!(verify_signature(b"installer!", &signature, &key.public_key()).is_err());
        assert!(verify_signature(b"installer", &signature, &other.public_key()).is_err());
    }

    #[test]
    fn sparkles_older_96_byte_keys_sign_as_their_seed_does() {
        // The seed's SHA-512, its lower half clamped, then the public key: keys as Sparkle kept them before 2.0.
        let mut seed = [7u8; 32];
        getrandom::fill(&mut seed).unwrap();
        let modern = SigningKey::from_base64(&SigningKey::generate_seed(seed)).unwrap();
        let hash = sha2::Sha512::digest(seed);
        let mut legacy = hash.to_vec();
        legacy[0] &= 248;
        legacy[31] &= 127;
        legacy[31] |= 64;
        legacy.extend(modern.public.to_bytes());
        let legacy = SigningKey::from_base64(&base64::engine::general_purpose::STANDARD.encode(legacy)).unwrap();
        assert_eq!(legacy.public_key(), modern.public_key());
        assert_eq!(legacy.sign(b"bytes"), modern.sign(b"bytes"));
    }

    #[test]
    fn the_feed_reads_back_and_picks_the_platforms_asset() {
        let key = key();
        let mut feed = release(&key, 30, b"setup");
        feed.assets[0].arch = "x86_64".into();
        let text = serde_json::to_vec(&feed).unwrap();
        assert_eq!(Feed::parse(&text).unwrap(), Some(feed.clone()));
        assert_eq!(Feed::parse(b"").unwrap(), None);
        assert_eq!(Feed::parse(b" null\n").unwrap(), None);
        assert!(Feed::parse(b"{\"version\":1}").is_err());
        assert!(feed.asset(&["appimage", "exe"], "x86_64", "chrome").is_some());
        assert!(feed.asset(&["exe"], "aarch64", "chrome").is_none());
        assert_eq!(feed.download_page(feed.assets.first()), Some("https://example.test/OpenArc-30-setup.exe"));
    }

    #[test]
    fn a_windows_feed_gives_each_processor_its_own_installer() {
        let key = key();
        let mut feed = release(&key, 32, b"x64 setup");
        feed.assets[0].arch = "x86_64".into();
        let mut arm = release(&key, 32, b"arm64 setup").assets.remove(0);
        arm.arch = "aarch64".into();
        arm.name = "OpenArc-Windows-0.5.10-32-arm64-setup.exe".into();
        arm.url = format!("https://example.test/{}", arm.name);
        feed.assets.push(arm);
        let feed = Feed::parse(&serde_json::to_vec(&feed).unwrap()).unwrap().unwrap();
        let x64 = feed.asset(&["exe"], "x86_64", "chrome").unwrap();
        let arm64 = feed.asset(&["exe"], "aarch64", "chrome").unwrap();
        assert_eq!(x64.name, "OpenArc-32-setup.exe");
        assert_eq!(arm64.name, "OpenArc-Windows-0.5.10-32-arm64-setup.exe");
        assert_ne!(arm64.url, x64.url);
        assert!(verify_signature(b"x64 setup", &x64.signature, &key.public_key()).is_ok());
        assert!(verify_signature(b"arm64 setup", &arm64.signature, &key.public_key()).is_ok());
        assert!(verify_signature(b"x64 setup", &arm64.signature, &key.public_key()).is_err());
    }

    #[test]
    fn an_edition_updates_within_itself_and_another_installs_from_the_same_build() {
        let key = key();
        let directory = temporary_directory("editions");
        let mut feed = release(&key, 40, b"full setup");
        feed.assets[0].edition = Some("full".into());
        let mut chrome = release(&key, 40, b"chrome setup").assets.remove(0);
        chrome.edition = Some("chrome".into());
        chrome.name = "OpenArc-40-chrome-setup.exe".into();
        chrome.url = format!("https://example.test/{}", chrome.name);
        feed.assets.push(chrome.clone());
        // An app from before editions takes the first file, whose engines include all it had.
        assert_eq!(feed.assets[0].edition.as_deref(), Some("full"));
        assert_eq!(feed.asset(&["exe"], ARCH, "chrome"), Some(&chrome));
        assert_eq!(feed.asset(&["exe"], ARCH, "webkit"), None);

        let files = || {
            Files(Mutex::new(HashMap::from([
                (feed_url(OS, "stable"), serde_json::to_vec(&feed).unwrap()),
                (chrome.url.clone(), b"chrome setup".to_vec()),
            ])))
        };
        let updater =
            |build, edition| Updater::with_build(files(), directory.clone(), build, edition, key.public_key());
        assert!(updater(39, "full").check("stable", "full").unwrap().is_some());
        assert!(updater(40, "full").check("stable", "full").unwrap().is_none());
        assert!(updater(40, "full").check("stable", "chrome").unwrap().is_some());
        // Not this release's edition, and never an older build.
        assert!(updater(40, "full").check("stable", "webkit").unwrap().is_none());
        assert!(updater(41, "full").check("stable", "chrome").unwrap().is_none());

        let switching = updater(40, "full");
        let staged = switching.download(&feed, &chrome).unwrap();
        assert_eq!(switching.staged(), Some(staged));
        assert_eq!(updater(40, "chrome").staged(), None, "installed already");
        std::fs::remove_dir_all(directory).ok();
    }

    #[test]
    fn an_update_downloads_once_checks_and_stays_staged() {
        let key = key();
        let directory = temporary_directory("download");
        let feed = release(&key, 31, b"new installer");
        let files = Files(Mutex::new(HashMap::from([
            (feed_url(OS, "beta"), serde_json::to_vec(&feed).unwrap()),
            (feed.assets[0].url.clone(), b"new installer".to_vec()),
        ])));
        let updater = Updater::with_build(files, directory.clone(), 30, "chrome", key.public_key());
        let found = updater.check("beta", "chrome").unwrap().expect("a newer build");
        let staged = updater.download(&found, &found.assets[0]).unwrap();
        assert_eq!(std::fs::read(&staged.path).unwrap(), b"new installer");
        assert_eq!(updater.staged(), Some(staged.clone()));
        // A second download keeps the checked file instead of fetching it again.
        updater.transport.0.lock().unwrap().clear();
        assert_eq!(updater.download(&found, &found.assets[0]).unwrap(), staged);
        // The same build installed: nothing to offer or install.
        let installed = Updater::with_build(Files(Mutex::default()), directory.clone(), 31, "chrome", key.public_key());
        assert_eq!(installed.staged(), None);
        std::fs::remove_dir_all(directory).ok();
    }

    #[test]
    fn a_signed_update_for_another_architecture_cannot_resume_or_replace_a_local_download() {
        let key = key();
        let directory = temporary_directory("changed-architecture");
        std::fs::create_dir_all(&directory).unwrap();
        let mut feed = release(&key, 32, b"other setup");
        let foreign = &mut feed.assets[0];
        foreign.arch = if ARCH == "aarch64" { "x86_64" } else { "aarch64" }.into();
        let staged = Staged {
            version: feed.version.clone(),
            build: feed.build,
            path: directory.join(&foreign.name),
            asset: foreign.clone(),
        };
        std::fs::write(&staged.path, b"other setup").unwrap();
        verify_file(&staged.path, &staged.asset, &key.public_key()).unwrap();
        let record = directory.join(STAGED_FILE);
        std::fs::write(&record, serde_json::to_vec(&staged).unwrap()).unwrap();
        let files = Files(Mutex::new(HashMap::from([(foreign.url.clone(), b"other setup".to_vec())])));
        let updater = Updater::with_build(files, directory.clone(), 30, "chrome", key.public_key());
        assert!(updater.staged().is_none(), "resumed a valid installer for the previous architecture");
        assert!(staged.verify().unwrap_err().to_string().contains("architecture"));
        std::fs::remove_file(&record).unwrap();
        let local = release(&key, 31, b"local setup");
        updater.transport.0.lock().unwrap().insert(local.assets[0].url.clone(), b"local setup".to_vec());
        let valid = updater.download(&local, &local.assets[0]).unwrap();
        assert!(updater.download(&feed, &feed.assets[0]).is_err());
        assert_eq!(updater.staged(), Some(valid));
        std::fs::remove_dir_all(directory).ok();
    }

    #[test]
    fn a_tampered_download_is_deleted() {
        let key = key();
        let directory = temporary_directory("tampered");
        let mut feed = release(&key, 32, b"real installer");
        let files = Files(Mutex::new(HashMap::from([(feed.assets[0].url.clone(), b"evil installer".to_vec())])));
        let updater = Updater::with_build(files, directory.clone(), 30, "chrome", key.public_key());
        let error = updater.download(&feed, &feed.assets[0]).unwrap_err();
        assert!(format!("{error:#}").contains("SHA-256"), "{error:#}");
        // A matching hash with another key's signature fails too.
        feed.assets[0].sha256 = sha256_hex(b"evil installer");
        feed.assets[0].signature = self::key().sign(b"evil installer");
        let error = updater.download(&feed, &feed.assets[0]).unwrap_err();
        assert!(format!("{error:#}").contains("signature"), "{error:#}");
        assert!(updater.staged().is_none());
        assert_eq!(std::fs::read_dir(&directory).unwrap().count(), 0);
        std::fs::remove_dir_all(directory).ok();
    }

    #[test]
    fn an_asset_name_cannot_leave_the_folder() {
        let key = key();
        let mut feed = release(&key, 33, b"x");
        feed.assets[0].name = "..\\evil.exe".into();
        let updater =
            Updater::with_build(Files(Mutex::default()), temporary_directory("name"), 30, "chrome", key.public_key());
        assert!(updater.download(&feed, &feed.assets[0]).is_err());
    }
}
