//! The OpenArc account, as the Mac app's `BrowserAccountStore` keeps it: the signed-in session in the keychain, the
//! server's sign-in methods and email codes (`BrowserRemoteSyncClient`), and whether this profile syncs with the
//! account, which the core's sync service decides from the profile's database. No GPUI here.
//!
//! Two traits keep the panel apart from where its answers come from: [`AccountServer`] for the server's account API
//! and [`SyncBinding`] for the profile's sync state. The pulls and pushes themselves run in `ui::sync`, over the same
//! service as [`CoreSyncBinding`].

use std::sync::{Arc, Mutex};

use openarc_core::{
    store::CoreSessionStore,
    sync::service::{CoreAuthSession, CoreSyncBindingState, CoreSyncService, CoreSyncServiceError},
};
use serde_json::{Value, json};

/// The keychain account of the window profile's session (`BrowserAuthSessionNamespace.defaultProfile`).
const SESSION_ACCOUNT: &str = "auth-session";

/// A signed-in session (`BrowserAuthSession`), stored as the Mac app's `JSONEncoder` writes it.
#[derive(Clone, Debug, PartialEq)]
pub struct AuthSession {
    pub access_token: String,
    pub user_id: String,
    pub user_email: Option<String>,
    pub device_id: String,
    pub server_url: Option<String>,
}

impl AuthSession {
    fn json(&self) -> Value {
        let mut value = json!({
            "accessToken": self.access_token,
            "userID": self.user_id,
            "deviceID": self.device_id,
        });
        if let Some(email) = &self.user_email {
            value["userEmail"] = email.clone().into();
        }
        if let Some(server) = &self.server_url {
            value["serverURL"] = server.clone().into();
        }
        value
    }

    fn from_json(value: &Value) -> Option<Self> {
        let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_owned);
        Some(Self {
            access_token: text("accessToken")?,
            user_id: text("userID")?,
            user_email: text("userEmail"),
            device_id: text("deviceID")?,
            server_url: text("serverURL"),
        })
    }

    pub fn core(&self) -> CoreAuthSession {
        CoreAuthSession {
            access_token: self.access_token.clone(),
            user_id: self.user_id.clone(),
            user_email: self.user_email.clone(),
            device_id: self.device_id.clone(),
            server_url: self.server_url.clone(),
        }
    }

    /// Whether the session came from the server at `base_url` (`BrowserAuthSession.belongs(to:)`).
    pub fn belongs_to(&self, base_url: &str) -> bool {
        self.server_url.as_deref().is_some_and(|server| openarc_core::web::owner::same_server(server, base_url))
    }
}

/// The sync server this build talks to (`BrowserSyncConfiguration.current`): `OPENARC_SYNC_BASE_URL`, else the
/// packaged one, which a copy with a runtime suffix leaves out.
pub fn base_url() -> Option<String> {
    let isolated = crate::session::runtime_suffix(crate::launch::args()).is_some();
    chosen_base_url(std::env::var("OPENARC_SYNC_BASE_URL").ok(), isolated, packaged_base_url)
}

/// The environment's server wins, and an empty one there turns accounts and sync off; a copy with a profile of its
/// own takes no other.
fn chosen_base_url(
    environment: Option<String>,
    isolated: bool,
    packaged: impl FnOnce() -> Option<String>,
) -> Option<String> {
    let url = match environment {
        Some(url) => url,
        None if isolated => return None,
        None => packaged()?,
    };
    let url = url.trim_end_matches('/');
    (!url.is_empty()).then(|| url.to_owned())
}

/// The server the build ships with: the Mac app's Info.plist has it, from the `OPENARC_SYNC_BASE_URL` build setting;
/// Windows and Linux builds compile the same setting in (`build.rs`). A check's copy there runs in the background on
/// a data folder of its own, with no suffix, and leaves it out too; the headless browser also starts in the
/// background, and is the person's own, with their account.
fn packaged_base_url() -> Option<String> {
    #[cfg(target_os = "macos")]
    return openarc_native::settings::info_string("OpenArcSyncBaseURL");
    #[cfg(not(target_os = "macos"))]
    {
        let arguments = crate::launch::args();
        let background = arguments.iter().any(|argument| argument == "--no-activate");
        let headless = arguments.iter().any(|argument| argument == crate::headless::SWITCH);
        packaged_for(background, headless).then(|| env!("OPENARC_PACKAGED_SYNC_BASE_URL").to_owned())
    }
}

/// Whether a launch talks to the packaged server: one a person starts, in a window or headless, and no check's copy.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn packaged_for(background: bool, headless: bool) -> bool {
    !background || headless
}

/// The keychain service of the session: the app's bundle identifier with `.sync` (`BrowserAuthSessionStore`).
fn keychain_service() -> String {
    let bundle =
        openarc_native::settings::info_string("CFBundleIdentifier").unwrap_or_else(|| "com.levochkaa.OpenArc".into());
    format!("{bundle}.sync")
}

/// The session as last read from or written to the keychain: `None` until it is read, `Some(None)` when there is none.
/// Sync checks the session before and after every request, so it is read once (`BrowserAuthSessionStore`).
static SESSION: Mutex<Option<Option<AuthSession>>> = Mutex::new(None);

fn cached_session() -> std::sync::MutexGuard<'static, Option<Option<AuthSession>>> {
    SESSION.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Outside macOS: keeps the session in the system's credential store (Credential Manager, the Secret Service), which
/// the interface reaches and which answers later. `None` removes it.
type Persistence = Box<dyn Fn(Option<Vec<u8>>) + Send + Sync>;
static PERSISTENCE: std::sync::OnceLock<Persistence> = std::sync::OnceLock::new();

/// A file-backed session, even an empty one, never reads or writes a desktop account.
/// It loads synchronously through load_session, like the Mac keychain.
pub fn credential_key() -> Option<String> {
    desktop_credential_key(cfg!(target_os = "macos"), session_file().as_deref(), &keychain_service())
}

fn desktop_credential_key(mac: bool, file: Option<&std::path::Path>, service: &str) -> Option<String> {
    (!mac && file.is_none()).then(|| format!("openarc-account://{service}/{SESSION_ACCOUNT}"))
}

/// Outside macOS: how the session reaches the credential store from here on.
pub fn set_persistence(persist: impl Fn(Option<Vec<u8>>) + Send + Sync + 'static) {
    PERSISTENCE.set(Box::new(persist)).ok();
}

/// Outside macOS: the session the credential store held at launch, read before anything asks for it.
pub fn restore_session(data: Option<&[u8]>) {
    *cached_session() = Some(data.and_then(|data| AuthSession::from_json(&serde_json::from_slice(data).ok()?)));
}

/// `OPENARC_PARITY_ACCOUNT_DIR`: the session is a file in that folder instead of the keychain or the credential store.
/// The parity check's copies (docs/gpui-parity.md) keep it there, so they never write to the person's keychain and
/// start signed out once the run clears the folder (`BrowserAuthSessionStore`'s `sessionFile`).
fn session_file() -> Option<std::path::PathBuf> {
    let folder = std::env::var_os("OPENARC_PARITY_ACCOUNT_DIR").filter(|folder| !folder.is_empty())?;
    Some(std::path::PathBuf::from(folder).join(format!("{}.{SESSION_ACCOUNT}.json", keychain_service())))
}

/// The session saved in the keychain (macOS), or restored from the credential store at launch.
pub fn load_session() -> Option<AuthSession> {
    if let Some(session) = cached_session().clone() {
        return session;
    }
    if let Some(file) = session_file() {
        let session =
            std::fs::read(file).ok().and_then(|data| AuthSession::from_json(&serde_json::from_slice(&data).ok()?));
        *cached_session() = Some(session.clone());
        return session;
    }
    if !cfg!(target_os = "macos") {
        return None;
    }
    let session = openarc_native::settings::keychain_data(&keychain_service(), SESSION_ACCOUNT)
        .and_then(|data| AuthSession::from_json(&serde_json::from_slice(&data).ok()?));
    *cached_session() = Some(session.clone());
    session
}

/// Saves the session. Outside macOS the credential store takes it a moment later.
pub fn save_session(session: &AuthSession) -> bool {
    let data = session.json().to_string();
    *cached_session() = None;
    let file = session_file();
    let saved = match PERSISTENCE.get().filter(|_| !cfg!(target_os = "macos")) {
        _ if file.is_some() => file.as_deref().is_some_and(|file| {
            file.parent().is_some_and(|folder| std::fs::create_dir_all(folder).is_ok())
                && std::fs::write(file, data.as_bytes()).is_ok()
        }),
        Some(persist) => {
            persist(Some(data.into_bytes()));
            true
        }
        None => {
            openarc_native::settings::set_keychain_data(&keychain_service(), SESSION_ACCOUNT, "", Some(data.as_bytes()))
        }
    };
    if saved {
        *cached_session() = Some(Some(session.clone()));
    }
    saved
}

pub fn clear_session() -> bool {
    *cached_session() = None;
    let file = session_file();
    let cleared = match PERSISTENCE.get().filter(|_| !cfg!(target_os = "macos")) {
        _ if file.is_some() => file.as_deref().is_some_and(|file| match std::fs::remove_file(file) {
            Ok(()) => true,
            Err(error) => error.kind() == std::io::ErrorKind::NotFound,
        }),
        Some(persist) => {
            persist(None);
            true
        }
        None => openarc_native::settings::set_keychain_data(&keychain_service(), SESSION_ACCOUNT, "", None),
    };
    if cleared {
        *cached_session() = Some(None);
    }
    cleared
}

/// Why a sign-in step failed (`BrowserAccountSignInError`), as a localization key, or the server's own message.
#[derive(Clone, Debug, PartialEq)]
pub enum AccountError {
    Key(&'static str),
    Message(String),
}

/// A link the account shared (`BrowserSharedLink`).
#[derive(Clone, Debug, PartialEq)]
pub struct SharedLink {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub share_url: String,
    pub item_count: i64,
    /// The Space or folder it shares.
    pub source_id: String,
    /// A quote's opening words.
    pub excerpt: Option<String>,
    /// When it was last shared, in seconds since 1970.
    pub updated_at: Option<f64>,
}

impl SharedLink {
    pub(crate) const LIST_PATH: &'static str = "/v1/shares?shareVersion=2&includeSplits=true";

    /// A link as the server lists it (`ShareSummary`).
    pub(crate) fn from_json(share: &Value) -> Option<Self> {
        let text = |key: &str| share.get(key).and_then(Value::as_str).map(str::to_owned);
        Some(Self {
            id: text("id")?,
            kind: text("kind")?,
            title: text("title").unwrap_or_default(),
            share_url: text("url")?,
            item_count: share.get("itemCount").and_then(Value::as_i64).unwrap_or(0),
            source_id: text("sourceID").unwrap_or_default(),
            excerpt: text("excerpt"),
            updated_at: text("updatedAt").as_deref().and_then(parse_date),
        })
    }
}

/// An ISO 8601 date from the server, with or without fractions of a second.
pub(crate) fn parse_date(text: &str) -> Option<f64> {
    use openarc_core::sync::dates::parse;
    parse(text).or_else(|| {
        // `2026-12-07T10:00:00.123Z`: the whole seconds, then the fraction.
        let (whole, rest) = text.split_once('.')?;
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let fraction: f64 = format!("0.{}", &rest[..digits]).parse().ok()?;
        Some(parse(&format!("{whole}{}", &rest[digits..]))? + fraction)
    })
}

/// A provider that signs in to the account (`AccountIdentity`).
#[derive(Clone, Debug, PartialEq)]
pub struct LinkedProvider {
    pub provider: String,
    pub email: Option<String>,
    /// Another way to sign in stays without it.
    pub can_unlink: bool,
}

/// The ways to sign in to the account (`AccountIdentitiesResponse`), and the providers this server can add.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SignInMethods {
    /// The address a code signs in with.
    pub email: Option<String>,
    pub linked: Vec<LinkedProvider>,
    pub offered: Vec<String>,
}

impl SignInMethods {
    fn from_json(body: &Value) -> Option<Self> {
        let text = |value: &Value, key: &str| value.get(key).and_then(Value::as_str).map(str::to_owned);
        let linked = body.get("identities")?.as_array()?.iter().filter_map(|identity| {
            Some(LinkedProvider {
                provider: text(identity, "provider")?,
                email: text(identity, "email"),
                can_unlink: identity.get("canUnlink").and_then(Value::as_bool).unwrap_or(false),
            })
        });
        Some(Self { email: text(body, "email"), linked: linked.collect(), offered: Vec::new() })
    }

    /// The providers to show, each with its sign-in when it has one: those the account uses stay listed on a server
    /// that no longer offers them.
    pub fn providers(&self) -> Vec<(&'static str, Option<&LinkedProvider>)> {
        ["apple", "google", "github"]
            .into_iter()
            .filter_map(|provider| {
                let linked = self.linked.iter().find(|linked| linked.provider == provider);
                (linked.is_some() || self.offered.iter().any(|offered| offered == provider))
                    .then_some((provider, linked))
            })
            .collect()
    }
}

/// The server's account API the panel uses.
pub trait AccountServer: Send + Sync {
    /// The sign-in methods, in the server's order (`apple`, `google`, `github`, `email`).
    fn providers(&self) -> Result<Vec<String>, AccountError>;
    /// Sends a code to `email`; the seconds before another can be sent.
    fn start_email_sign_in(&self, email: &str) -> Result<i64, AccountError>;
    fn verify_email_sign_in(&self, email: &str, code: &str) -> Result<AuthSession, AccountError>;
    /// Redeems the code a provider's page ended with, with the verifier whose challenge started that sign-in.
    fn exchange_web_sign_in(&self, code: &str, verifier: &str) -> Result<AuthSession, AccountError>;
    /// The ways to sign in to the account; none from a server that cannot change them.
    fn sign_in_methods(&self, session: &AuthSession) -> Result<Option<SignInMethods>, AccountError>;
    /// Adds the provider whose page, started for linking, ended with this code.
    fn link_provider(&self, session: &AuthSession, code: &str, verifier: &str) -> Result<SignInMethods, AccountError>;
    fn unlink_provider(&self, session: &AuthSession, provider: &str) -> Result<SignInMethods, AccountError>;
    fn shared_links(&self, session: &AuthSession) -> Result<Vec<SharedLink>, AccountError>;
    /// Deletes the account on the server, with what it synced there.
    fn delete_account(&self, session: &AuthSession) -> Result<(), AccountError>;
}

/// The windowless check's server: it offers every way to sign in, sends a code and takes none, so no session is kept.
#[cfg(feature = "ui-check")]
pub struct StandInServer;

#[cfg(feature = "ui-check")]
impl AccountServer for StandInServer {
    fn providers(&self) -> Result<Vec<String>, AccountError> {
        Ok(["apple", "google", "github", "email"].map(str::to_owned).into())
    }

    fn start_email_sign_in(&self, _email: &str) -> Result<i64, AccountError> {
        Ok(60)
    }

    fn verify_email_sign_in(&self, _email: &str, _code: &str) -> Result<AuthSession, AccountError> {
        Err(AccountError::Key("browser.sync.account.invalid_code"))
    }

    fn exchange_web_sign_in(&self, _code: &str, _verifier: &str) -> Result<AuthSession, AccountError> {
        Err(AccountError::Key("browser.sync.account.provider_failed"))
    }

    fn sign_in_methods(&self, _session: &AuthSession) -> Result<Option<SignInMethods>, AccountError> {
        Ok(None)
    }

    fn link_provider(
        &self,
        _session: &AuthSession,
        _code: &str,
        _verifier: &str,
    ) -> Result<SignInMethods, AccountError> {
        Err(AccountError::Key("browser.sync.account.provider_failed"))
    }

    fn unlink_provider(&self, _session: &AuthSession, _provider: &str) -> Result<SignInMethods, AccountError> {
        Err(AccountError::Key("browser.sync.account.provider_failed"))
    }

    fn shared_links(&self, _session: &AuthSession) -> Result<Vec<SharedLink>, AccountError> {
        Ok(Vec::new())
    }

    fn delete_account(&self, _session: &AuthSession) -> Result<(), AccountError> {
        Ok(())
    }
}

/// The account API over HTTP (`BrowserRemoteSyncClient`).
pub struct HttpAccountServer {
    pub base_url: String,
}

impl HttpAccountServer {
    pub(crate) fn send(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
        token: Option<&str>,
    ) -> Option<(u16, Value)> {
        let url = format!("{}{path}", self.base_url);
        let authorization = token.map(|token| format!("Bearer {token}"));
        let mut headers = vec![("Accept", "application/json")];
        if body.is_some() {
            headers.push(("Content-Type", "application/json"));
        }
        if let Some(authorization) = &authorization {
            headers.push(("Authorization", authorization.as_str()));
        }
        let data = body.map(|body| body.to_string().into_bytes());
        let (status, answer) = openarc_native::request(method, &url, &headers, data.as_deref())?;
        Some((status, serde_json::from_slice(&answer).unwrap_or(Value::Null)))
    }

    /// A sign-in answer's error (`signInError(statusCode:body:rejectedCode:)`).
    fn sign_in_error(status: u16, body: &Value, rejected: &'static str) -> AccountError {
        match status {
            401 => AccountError::Key(rejected),
            404 | 501 | 503 => AccountError::Key("browser.sync.account.method_unavailable"),
            429 => AccountError::Key("browser.sync.account.too_many_requests"),
            _ => body
                .get("message")
                .and_then(Value::as_str)
                .map_or(AccountError::Key("browser.sync.account.provider_failed"), |message| {
                    AccountError::Message(message.to_owned())
                }),
        }
    }

    /// A sign-in step that answers with a session (`AuthSessionResponse`), and its refusal's error.
    fn session(&self, path: &str, request: Value, rejected: &'static str) -> Result<AuthSession, AccountError> {
        let (status, body) = self.send("POST", path, Some(request), None).ok_or_else(Self::unreachable)?;
        if status != 201 {
            return Err(Self::sign_in_error(status, &body, rejected));
        }
        let text = |path: &[&str]| {
            path.iter().try_fold(&body, |value, key| value.get(key)).and_then(Value::as_str).map(str::to_owned)
        };
        Ok(AuthSession {
            access_token: text(&["accessToken"]).ok_or_else(Self::unreachable)?,
            user_id: text(&["user", "id"]).ok_or_else(Self::unreachable)?,
            user_email: text(&["user", "email"]),
            device_id: text(&["device", "id"]).ok_or_else(Self::unreachable)?,
            server_url: Some(self.base_url.clone()),
        })
    }

    /// What a request about the account's sign-in methods answered; `conflict` says what a 409 means for it.
    fn methods(status: u16, body: &Value, conflict: &'static str) -> Result<SignInMethods, AccountError> {
        match status {
            200 | 201 => SignInMethods::from_json(body).ok_or_else(Self::unreachable),
            409 => Err(AccountError::Key(conflict)),
            410 => Err(AccountError::Key("browser.sync.account.sign_in_expired")),
            _ => Err(Self::sign_in_error(status, body, "browser.sync.account.sign_in_again")),
        }
    }

    fn unreachable() -> AccountError {
        AccountError::Key("browser.sync.account.provider_failed")
    }
}

/// This computer's name and platform, as the server lists the device (`BrowserSyncDeviceIdentity`).
fn device_identity() -> (String, String) {
    let named = |name: Option<String>, fallback: &str| {
        name.map(|name| name.trim().to_owned()).filter(|name| !name.is_empty()).unwrap_or_else(|| fallback.to_owned())
    };
    if cfg!(target_os = "macos") {
        let name = std::process::Command::new("/usr/sbin/scutil")
            .args(["--get", "ComputerName"])
            .output()
            .ok()
            .and_then(|output| String::from_utf8(output.stdout).ok());
        (named(name, "Mac"), "macOS".to_owned())
    } else if cfg!(windows) {
        (named(std::env::var("COMPUTERNAME").ok(), "Windows PC"), "Windows".to_owned())
    } else {
        (named(std::fs::read_to_string("/etc/hostname").ok(), "Linux PC"), "Linux".to_owned())
    }
}

impl AccountServer for HttpAccountServer {
    fn delete_account(&self, session: &AuthSession) -> Result<(), AccountError> {
        let (status, _) =
            self.send("DELETE", "/v1/account", None, Some(&session.access_token)).ok_or_else(Self::unreachable)?;
        match status {
            204 => Ok(()),
            401 => Err(AccountError::Key("browser.sync.account.delete_sign_in_again")),
            _ => Err(AccountError::Key("browser.sync.account.delete_failed")),
        }
    }

    fn providers(&self) -> Result<Vec<String>, AccountError> {
        let (status, body) = self.send("GET", "/v1/auth/providers", None, None).ok_or_else(Self::unreachable)?;
        if status != 200 {
            return Err(Self::sign_in_error(status, &body, "browser.sync.account.sign_in_expired"));
        }
        Ok(body
            .get("providers")
            .and_then(Value::as_array)
            .map(|providers| providers.iter().filter_map(Value::as_str).map(str::to_owned).collect())
            .unwrap_or_default())
    }

    fn start_email_sign_in(&self, email: &str) -> Result<i64, AccountError> {
        let (status, body) = self
            .send("POST", "/v1/auth/email/start", Some(json!({ "email": email })), None)
            .ok_or_else(Self::unreachable)?;
        if status != 202 {
            return Err(Self::sign_in_error(status, &body, "browser.sync.account.invalid_email"));
        }
        Ok(body.get("resendIn").and_then(Value::as_i64).unwrap_or(60))
    }

    fn verify_email_sign_in(&self, email: &str, code: &str) -> Result<AuthSession, AccountError> {
        let (name, platform) = device_identity();
        let request = json!({ "email": email, "code": code, "deviceName": name, "devicePlatform": platform });
        self.session("/v1/auth/email/verify", request, "browser.sync.account.invalid_code")
    }

    fn exchange_web_sign_in(&self, code: &str, verifier: &str) -> Result<AuthSession, AccountError> {
        let (name, platform) = device_identity();
        let request = json!({ "code": code, "codeVerifier": verifier, "deviceName": name, "devicePlatform": platform });
        self.session("/v1/auth/web/exchange", request, "browser.sync.account.sign_in_expired")
    }

    fn sign_in_methods(&self, session: &AuthSession) -> Result<Option<SignInMethods>, AccountError> {
        let (status, body) = self
            .send("GET", "/v1/account/identities", None, Some(&session.access_token))
            .ok_or_else(Self::unreachable)?;
        if status == 404 {
            return Ok(None);
        }
        let methods = Self::methods(status, &body, "browser.sync.account.provider_failed")?;
        Ok(Some(SignInMethods { offered: self.providers()?, ..methods }))
    }

    fn link_provider(&self, session: &AuthSession, code: &str, verifier: &str) -> Result<SignInMethods, AccountError> {
        let request = json!({ "code": code, "codeVerifier": verifier });
        let (status, body) = self
            .send("POST", "/v1/account/identities", Some(request), Some(&session.access_token))
            .ok_or_else(Self::unreachable)?;
        Self::methods(status, &body, "browser.sync.account.method.taken")
    }

    fn unlink_provider(&self, session: &AuthSession, provider: &str) -> Result<SignInMethods, AccountError> {
        let (status, body) = self
            .send("DELETE", &format!("/v1/account/identities/{provider}"), None, Some(&session.access_token))
            .ok_or_else(Self::unreachable)?;
        Self::methods(status, &body, "browser.sync.account.method.last_way")
    }

    fn shared_links(&self, session: &AuthSession) -> Result<Vec<SharedLink>, AccountError> {
        let (status, body) =
            self.send("GET", SharedLink::LIST_PATH, None, Some(&session.access_token)).ok_or_else(Self::unreachable)?;
        if status != 200 {
            return Err(Self::sign_in_error(status, &body, "browser.sync.account.sign_in_again"));
        }
        Ok(body
            .get("shares")
            .and_then(Value::as_array)
            .map(|shares| shares.iter().filter_map(SharedLink::from_json).collect())
            .unwrap_or_default())
    }
}

/// Whether this profile syncs with the signed-in account (`BrowserAccountSyncControlling`).
pub trait SyncBinding {
    /// A sign-out happened here, and only a new sign-in may sync again.
    fn requires_sign_in(&self) -> bool;
    fn binding_state(&self, session: &AuthSession) -> Result<CoreSyncBindingState, AccountError>;
    fn complete_authentication(&self, session: &AuthSession) -> Result<(), AccountError>;
    fn enable(&self, session: &AuthSession) -> Result<(), AccountError>;
    fn resume(&self, session: &AuthSession) -> Result<(), AccountError>;
    fn suspend(&self) -> Result<(), AccountError>;
    fn sign_out(&self) -> Result<(), AccountError>;
    fn session_did_change(&self, session: Option<&AuthSession>);
    /// The account is gone from the server: the profile stops syncing and forgets it, keeping its Spaces and tabs.
    /// Sign-in stays required until `remove_credentials` took the session out of the keychain.
    fn forget_account(&self, remove_credentials: &dyn Fn() -> bool) -> Result<(), AccountError>;
}

/// The profile's binding through the core's sync service (`BrowserSyncService`), over the profile's database: the
/// service `ui::sync` runs the pulls and pushes of.
pub struct CoreSyncBinding {
    service: Arc<CoreSyncService>,
    store: Arc<CoreSessionStore>,
}

impl CoreSyncBinding {
    pub fn new(service: Arc<CoreSyncService>, store: Arc<CoreSessionStore>) -> Self {
        Self { service, store }
    }

    fn error(error: CoreSyncServiceError) -> AccountError {
        AccountError::Key(match error {
            CoreSyncServiceError::DifferentAccount => "browser.sync.account.different_owner",
            CoreSyncServiceError::ServerChanged | CoreSyncServiceError::SignInRequired => {
                "browser.sync.account.sign_in_again"
            }
            CoreSyncServiceError::LocalPersistenceBlocked => "browser.session.recovery.retry_message",
            _ => "browser.sync.account.unavailable",
        })
    }

    fn stored(result: impl FnOnce() -> Result<(), openarc_core::store::CoreStoreError>) -> Result<(), AccountError> {
        result().map_err(|_| AccountError::Key("browser.sync.account.unavailable"))
    }
}

impl SyncBinding for CoreSyncBinding {
    fn requires_sign_in(&self) -> bool {
        self.service.requires_sign_in().unwrap_or(false)
    }

    fn binding_state(&self, session: &AuthSession) -> Result<CoreSyncBindingState, AccountError> {
        self.service.binding_state(session.core()).map_err(Self::error)
    }

    fn complete_authentication(&self, session: &AuthSession) -> Result<(), AccountError> {
        self.service.complete_authentication(session.core()).map_err(Self::error)
    }

    fn enable(&self, session: &AuthSession) -> Result<(), AccountError> {
        self.service.enable_sync(session.core()).map_err(Self::error)
    }

    fn resume(&self, session: &AuthSession) -> Result<(), AccountError> {
        self.service.resume_sync(session.core()).map_err(Self::error)
    }

    fn suspend(&self) -> Result<(), AccountError> {
        self.service.account_session_did_change(None);
        Self::stored(|| self.store.pause_sync())
    }

    fn sign_out(&self) -> Result<(), AccountError> {
        self.service.account_session_did_change(None);
        Self::stored(|| self.store.require_sync_sign_in())
    }

    fn session_did_change(&self, session: Option<&AuthSession>) {
        self.service.account_session_did_change(session.map(AuthSession::core));
    }

    fn forget_account(&self, remove_credentials: &dyn Fn() -> bool) -> Result<(), AccountError> {
        self.service.account_session_did_change(None);
        Self::stored(|| self.store.forget_sync_account())?;
        if !remove_credentials() {
            return Err(AccountError::Key("browser.sync.account.unavailable"));
        }
        Self::stored(|| self.store.allow_sync_sign_in())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_environment_names_the_server_before_the_packaged_one() {
        let packaged = || Some("https://packaged.example/".to_owned());
        let environment = |url: &str| Some(url.to_owned());
        assert_eq!(chosen_base_url(None, false, packaged).as_deref(), Some("https://packaged.example"));
        assert_eq!(
            chosen_base_url(environment("http://127.0.0.1:8080/"), false, packaged).as_deref(),
            Some("http://127.0.0.1:8080")
        );
        // An empty variable turns accounts off, and so does a build packaged without a server.
        assert_eq!(chosen_base_url(environment(""), false, packaged), None);
        assert_eq!(chosen_base_url(None, false, || Some(String::new())), None);
        assert_eq!(chosen_base_url(None, false, || None), None);
        // A copy with a runtime suffix syncs only with a server of its own.
        assert_eq!(chosen_base_url(None, true, packaged), None);
        assert_eq!(
            chosen_base_url(environment("http://127.0.0.1:8080"), true, packaged).as_deref(),
            Some("http://127.0.0.1:8080")
        );
    }

    #[test]
    fn a_check_in_the_background_has_no_server_and_the_headless_browser_has() {
        assert!(packaged_for(false, false));
        assert!(!packaged_for(true, false));
        assert!(packaged_for(true, true));
    }

    /// The server compiled in is the one `project.yml` gives the Mac app.
    #[cfg(not(target_os = "macos"))]
    #[test]
    fn windows_and_linux_builds_carry_the_packaged_server() {
        let project = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../project.yml");
        let text = std::fs::read_to_string(project).unwrap();
        let setting = text.lines().find_map(|line| line.trim().strip_prefix("OPENARC_SYNC_BASE_URL:")).unwrap();
        assert_eq!(env!("OPENARC_PACKAGED_SYNC_BASE_URL"), setting.trim().trim_matches('"'));
    }

    #[test]
    fn a_session_file_has_no_desktop_credential_key_even_before_it_exists() {
        let file = Some(std::path::Path::new("isolated/session.json"));
        for mac in [false, true] {
            assert_eq!(desktop_credential_key(mac, file, "fixture.sync"), None);
        }
        assert_eq!(desktop_credential_key(true, None, "fixture.sync"), None);
        assert_eq!(
            desktop_credential_key(false, None, "fixture.sync").as_deref(),
            Some("openarc-account://fixture.sync/auth-session")
        );
    }

    #[test]
    fn a_session_reads_back_as_the_mac_app_stores_it() {
        let session = AuthSession {
            access_token: "token".into(),
            user_id: "user".into(),
            user_email: Some("a@example.com".into()),
            device_id: "device".into(),
            server_url: Some("http://127.0.0.1:47750".into()),
        };
        let stored = r#"{"accessToken":"token","userID":"user","userEmail":"a@example.com","deviceID":"device","serverURL":"http:\/\/127.0.0.1:47750"}"#;
        assert_eq!(AuthSession::from_json(&serde_json::from_str(stored).unwrap()), Some(session.clone()));
        assert_eq!(AuthSession::from_json(&session.json()), Some(session.clone()));
        assert!(session.belongs_to("http://127.0.0.1:47750/"));
        assert!(!session.belongs_to("https://api.openarcbrowser.app"));
    }

    #[test]
    fn sign_in_methods_list_the_linked_and_the_offered_providers() {
        let body = json!({ "email": "a@example.com", "identities": [
            { "provider": "github", "email": null, "canUnlink": true },
            { "provider": "apple", "email": "a@example.com", "canUnlink": false },
        ] });
        let mut methods = HttpAccountServer::methods(200, &body, "x").unwrap();
        methods.offered = vec!["google".into(), "github".into(), "email".into()];
        assert_eq!(methods.email.as_deref(), Some("a@example.com"));
        let listed = methods.providers();
        assert_eq!(listed.iter().map(|(provider, _)| *provider).collect::<Vec<_>>(), ["apple", "google", "github"]);
        assert_eq!(listed[0].1.map(|linked| linked.can_unlink), Some(false));
        assert_eq!(listed[1].1, None);
        assert_eq!(listed[2].1.map(|linked| (linked.can_unlink, linked.email.clone())), Some((true, None)));
        for (status, key) in
            [(409, "taken"), (410, "browser.sync.account.sign_in_expired"), (401, "browser.sync.account.sign_in_again")]
        {
            assert_eq!(HttpAccountServer::methods(status, &Value::Null, "taken"), Err(AccountError::Key(key)));
        }
    }

    #[test]
    fn a_refused_code_and_a_missing_method_read_as_the_mac_app_words_them() {
        let none = Value::Null;
        assert_eq!(
            HttpAccountServer::sign_in_error(401, &none, "browser.sync.account.invalid_code"),
            AccountError::Key("browser.sync.account.invalid_code")
        );
        assert_eq!(
            HttpAccountServer::sign_in_error(503, &none, "x"),
            AccountError::Key("browser.sync.account.method_unavailable")
        );
        assert_eq!(
            HttpAccountServer::sign_in_error(400, &json!({ "message": "No." }), "x"),
            AccountError::Message("No.".into())
        );
    }
}
