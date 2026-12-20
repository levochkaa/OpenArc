//! The chat's own folder, apart from any other pi the person runs (`BrowserChatAgentFiles`): the agent keeps its
//! settings, sign-in and conversations there, and works in its `Files` folder. Where the folder is depends on the
//! platform ([`ChatFiles::root_for`]).

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

use serde_json::{Map, Value, json};

use super::{ChatSummary, models};

pub const OPENAI_PROVIDER: &str = "openai";
/// The model and reasoning level a new installation starts with; the agent keeps the person's own choice after.
pub const DEFAULT_MODEL_ID: &str = "gpt-6.2-sol";
pub const DEFAULT_THINKING_LEVEL: &str = "medium";

/// The ChatGPT sign-in as the agent stores it in `auth.json`.
#[derive(Clone, Debug, PartialEq)]
pub struct Credential {
    pub access: String,
    pub refresh: String,
    /// When the access token stops working, a few minutes early, in milliseconds since 1970.
    pub expires: i64,
    pub client_id: String,
}

impl Credential {
    fn from_json(value: &Value) -> Option<Self> {
        let text =
            |key: &str| value.get(key).and_then(Value::as_str).filter(|text| !text.is_empty()).map(str::to_owned);
        Some(Self {
            access: text("access")?,
            refresh: text("refresh")?,
            expires: value.get("expires").and_then(Value::as_i64).unwrap_or(0),
            client_id: text("clientId").unwrap_or_default(),
        })
    }

    /// The access token still works at `now` (seconds since 1970).
    pub fn is_fresh(&self, now: f64) -> bool {
        (self.expires as f64) > now * 1000.
    }
}

/// The account shown in Settings, kept beside the sign-in, which holds no name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Account {
    pub email: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChatFiles {
    pub root: PathBuf,
}

/// The platform's folders the chat's live in.
#[derive(Clone, Debug, Default)]
pub struct Places {
    /// `HOME`.
    pub home: Option<PathBuf>,
    /// Windows' `APPDATA` (roaming) and `LOCALAPPDATA`.
    pub app_data: Option<PathBuf>,
    pub local_app_data: Option<PathBuf>,
    /// `XDG_DATA_HOME`.
    pub xdg_data_home: Option<PathBuf>,
}

impl Places {
    /// The folders from the environment.
    pub fn current() -> Self {
        let path = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from);
        Self {
            home: path("HOME").or_else(|| path("USERPROFILE")),
            app_data: path("APPDATA"),
            local_app_data: path("LOCALAPPDATA"),
            xdg_data_home: path("XDG_DATA_HOME"),
        }
    }

    /// OpenArc's own data folder on `os` ("macos", "windows", "linux"): Application Support on the Mac, the roaming
    /// AppData on Windows (`local` for the local one), the XDG data folder elsewhere.
    fn openarc(&self, os: &str, local: bool) -> PathBuf {
        let home = self.home.clone().unwrap_or_default();
        match os {
            "macos" => home.join("Library/Application Support/OpenArc"),
            "windows" => {
                let base = if local { self.local_app_data.clone() } else { self.app_data.clone() };
                base.unwrap_or_else(|| home.join(if local { "AppData/Local" } else { "AppData/Roaming" }))
                    .join("OpenArc")
            }
            _ => self.xdg_data_home.clone().unwrap_or_else(|| home.join(".local/share")).join("openarc"),
        }
    }
}

impl ChatFiles {
    /// The chat's folder on `os`: `Chat`, or `Chat-<suffix>` for a copy started with `--runtime-suffix`.
    pub fn root_for(places: &Places, os: &str, suffix: Option<&str>) -> PathBuf {
        let name = suffix.map_or_else(|| "Chat".to_owned(), |suffix| format!("Chat-{suffix}"));
        places.openarc(os, false).join(name)
    }

    /// Where the agent's releases are installed on `os`, shared by every copy of the app: `ChatAgent` beside the
    /// data, in the local AppData on Windows, as programs are kept.
    pub fn agent_root_for(places: &Places, os: &str) -> PathBuf {
        places.openarc(os, true).join("ChatAgent")
    }

    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// pi's configuration folder (`--agent-dir`).
    pub fn agent_directory(&self) -> PathBuf {
        self.root.join("Agent")
    }

    pub fn sessions_directory(&self) -> PathBuf {
        self.root.join("Conversations")
    }

    /// Where the agent's commands run and its files go.
    pub fn work_directory(&self) -> PathBuf {
        self.root.join("Files")
    }

    pub fn auth_file(&self) -> PathBuf {
        self.agent_directory().join("auth.json")
    }

    pub fn settings_file(&self) -> PathBuf {
        self.agent_directory().join("settings.json")
    }

    /// Present while Fast is on.
    pub fn fast_mode_file(&self) -> PathBuf {
        self.agent_directory().join("openarc-fast")
    }

    /// The models the model menu lists, when the person changed them.
    pub fn shown_models_file(&self) -> PathBuf {
        self.root.join("models.json")
    }

    pub fn account_file(&self) -> PathBuf {
        self.root.join("account.json")
    }

    pub fn index_file(&self) -> PathBuf {
        self.root.join("chats.json")
    }

    pub fn make_directories(&self) {
        for directory in [self.agent_directory(), self.sessions_directory(), self.work_directory()] {
            let _ = std::fs::create_dir_all(&directory);
            restrict(&directory, 0o700);
        }
    }

    /// Whether the agent holds a ChatGPT sign-in.
    pub fn is_signed_in(&self) -> bool {
        read_object(&self.auth_file())
            .get(OPENAI_PROVIDER)
            .and_then(|entry| entry.get("refresh"))
            .is_some_and(Value::is_string)
    }

    /// The ChatGPT sign-in's tokens, while there is one.
    pub fn credential(&self) -> Option<Credential> {
        read_object(&self.auth_file()).get(OPENAI_PROVIDER).and_then(Credential::from_json)
    }

    /// Keeps a renewed sign-in ([`super::sign_in::credential`]) in place of the one renewed, under the agent's lock.
    /// When the agent renewed it meanwhile (its refresh token is no longer `renewed`), its own stays and is answered.
    pub fn save_renewed_credential(&self, renewed: &str, credential: Value) -> std::io::Result<Option<Credential>> {
        let mut kept = None;
        self.with_auth_lock(|| {
            let mut auth = read_object(&self.auth_file());
            let current = auth.get(OPENAI_PROVIDER).and_then(Credential::from_json);
            match current {
                Some(current) if current.refresh != renewed => kept = Some(current),
                None => {}
                Some(_) => {
                    kept = Credential::from_json(&credential);
                    auth.insert(OPENAI_PROVIDER.into(), credential);
                    write_object(&auth, &self.auth_file())?;
                }
            }
            Ok(())
        })?;
        Ok(kept)
    }

    /// Which model Max uses (`openarc_core::max_chatgpt::ModelChoice`), kept beside the sign-in.
    pub fn max_model_file(&self) -> PathBuf {
        self.root.join("max-model.json")
    }

    pub fn account(&self) -> Option<Account> {
        if !self.is_signed_in() {
            return None;
        }
        let object = read_object(&self.account_file());
        Some(Account { email: object.get("email").and_then(Value::as_str).map(str::to_owned) })
    }

    /// The UUID OpenAI knows this installation by: the agent's own `deviceId` setting, made here when missing so
    /// the sign-in and the agent agree on it.
    pub fn device_id(&self) -> std::io::Result<String> {
        self.make_directories();
        let mut settings = read_object(&self.settings_file());
        if let Some(id) = settings.get("deviceId").and_then(Value::as_str).filter(|id| is_uuid(id)) {
            return Ok(id.to_lowercase());
        }
        let id = uuid();
        settings.insert("deviceId".into(), json!(id));
        write_object(&settings, &self.settings_file())?;
        Ok(id)
    }

    /// Gives the agent its starting model and reasoning level, unless it already keeps a model of its own.
    pub fn write_default_model(&self) -> std::io::Result<()> {
        self.make_directories();
        let mut settings = read_object(&self.settings_file());
        if let Some(model) = settings.get("defaultModel").and_then(Value::as_str) {
            let provider = settings.get("defaultProvider").and_then(Value::as_str).unwrap_or(OPENAI_PROVIDER);
            if models::supported(provider, model) {
                return Ok(());
            }
            // Keep the saved reasoning level when replacing an unsupported model.
        } else {
            settings.insert("defaultThinkingLevel".into(), json!(DEFAULT_THINKING_LEVEL));
        }
        settings.insert("defaultProvider".into(), json!(OPENAI_PROVIDER));
        settings.insert("defaultModel".into(), json!(DEFAULT_MODEL_ID));
        write_object(&settings, &self.settings_file())
    }

    /// Makes the model and reasoning level the person picked last the ones the next chats start with.
    pub fn save_defaults(
        &self,
        model: Option<&models::ModelChoice>,
        thinking_level: Option<&str>,
    ) -> std::io::Result<()> {
        self.make_directories();
        let mut settings = read_object(&self.settings_file());
        if let Some(model) = model {
            settings.insert("defaultProvider".into(), json!(model.provider));
            settings.insert("defaultModel".into(), json!(model.id));
        }
        if let Some(level) = thinking_level {
            settings.insert("defaultThinkingLevel".into(), json!(level));
        }
        write_object(&settings, &self.settings_file())
    }

    /// Stores the sign-in ([`super::sign_in::credential`]) where the agent reads it, keeping anything else the file
    /// holds.
    pub fn save_sign_in(&self, credential: Value, account: &Account) -> std::io::Result<()> {
        self.make_directories();
        self.with_auth_lock(|| {
            let mut auth = read_object(&self.auth_file());
            auth.insert(OPENAI_PROVIDER.into(), credential);
            write_object(&auth, &self.auth_file())
        })?;
        let mut shown = Map::new();
        if let Some(email) = &account.email {
            shown.insert("email".into(), json!(email));
        }
        write_atomically(
            &self.account_file(),
            serde_json::to_string(&Value::Object(shown)).unwrap_or_default().as_bytes(),
        )
    }

    pub fn sign_out(&self) -> std::io::Result<()> {
        self.with_auth_lock(|| {
            let mut auth = read_object(&self.auth_file());
            if auth.remove(OPENAI_PROVIDER).is_none() {
                return Ok(());
            }
            write_object(&auth, &self.auth_file())
        })?;
        let _ = std::fs::remove_file(self.account_file());
        Ok(())
    }

    pub fn is_fast_mode(&self) -> bool {
        self.fast_mode_file().exists()
    }

    /// Fast: one switch for every chat, kept as a file the agent's extension reads before each request.
    pub fn set_fast_mode(&self, on: bool) {
        self.make_directories();
        if on {
            let _ = std::fs::write(self.fast_mode_file(), b"");
        } else {
            let _ = std::fs::remove_file(self.fast_mode_file());
        }
    }

    /// The models the model menu lists, by key; the default few when the person never changed them.
    pub fn shown_models(&self) -> Vec<String> {
        let object = read_object(&self.shown_models_file());
        match object.get("shown").and_then(Value::as_array) {
            Some(shown) => shown.iter().filter_map(Value::as_str).map(str::to_owned).collect(),
            None => models::default_shown(),
        }
    }

    pub fn set_shown_models(&self, shown: &[String]) {
        self.make_directories();
        let mut sorted = shown.to_vec();
        sorted.sort();
        sorted.dedup();
        let text = serde_json::to_string_pretty(&json!({ "shown": sorted })).unwrap_or_default();
        let _ = write_atomically(&self.shown_models_file(), text.as_bytes());
    }

    pub fn chats(&self) -> Vec<ChatSummary> {
        std::fs::read_to_string(self.index_file()).map(|text| super::decode_index(&text)).unwrap_or_default()
    }

    pub fn save_chats(&self, chats: &[ChatSummary]) {
        self.make_directories();
        let _ = write_atomically(&self.index_file(), super::encode_index(chats).as_bytes());
    }

    /// Deletes a chat's stored conversation: the files named with its ID.
    pub fn delete_conversation(&self, id: &str) {
        let Ok(entries) = std::fs::read_dir(self.sessions_directory()) else { return };
        let lower = id.to_lowercase();
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.contains(&lower) || name.contains(id) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }

    /// The agent locks `auth.json` by making the folder `auth.json.lock` while it writes; this waits for it the
    /// same way, and takes over a lock older than 10 seconds, which the agent treats as stale too.
    fn with_auth_lock(&self, body: impl FnOnce() -> std::io::Result<()>) -> std::io::Result<()> {
        let deadline = Instant::now() + Duration::from_secs(5);
        let wait = || {
            if Instant::now() >= deadline {
                return Err(std::io::Error::new(std::io::ErrorKind::WouldBlock, "auth.json is locked"));
            }
            std::thread::sleep(Duration::from_millis(50));
            Ok(())
        };

        // Both UIs hold this guard from before the stale check until release, so a second writer cannot
        // remove a newly acquired lock based on its old timestamp. Never unlink the file under waiters.
        let directory = self.agent_directory();
        let guard = std::fs::File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(directory.join("auth.json.guard"))?;
        loop {
            match guard.try_lock() {
                Ok(()) => break,
                Err(std::fs::TryLockError::WouldBlock) => wait()?,
                Err(std::fs::TryLockError::Error(error)) => return Err(error),
            }
        }

        let lock = directory.join("auth.json.lock");
        while let Err(error) = std::fs::create_dir(&lock) {
            if error.kind() != std::io::ErrorKind::AlreadyExists {
                return Err(error);
            }
            let modified = std::fs::metadata(&lock).and_then(|metadata| metadata.modified()).ok();
            if let Some(modified) = modified
                && SystemTime::now().duration_since(modified).unwrap_or_default() > Duration::from_secs(10)
            {
                match std::fs::remove_dir(&lock) {
                    Ok(()) => continue,
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
                    Err(error) => return Err(error),
                }
            }
            wait()?;
        }
        let result = body();
        let _ = std::fs::remove_dir(&lock);
        result
    }
}

fn read_object(path: &Path) -> Map<String, Value> {
    super::object(std::fs::read_to_string(path).ok().as_deref())
}

/// Pretty, keys sorted (`serde_json`'s maps keep them so), readable by the person only.
fn write_object(object: &Map<String, Value>, path: &Path) -> std::io::Result<()> {
    let text = serde_json::to_string_pretty(&Value::Object(object.clone())).map_err(std::io::Error::other)?;
    write_atomically(path, text.as_bytes())?;
    restrict(path, 0o600);
    Ok(())
}

/// Writes beside the file and moves it in place, so a reader never sees half of it.
pub fn write_atomically(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(format!(".{}.tmp", std::process::id()));
    let temporary = PathBuf::from(temporary);
    std::fs::write(&temporary, bytes)?;
    restrict(&temporary, 0o600);
    std::fs::rename(&temporary, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&temporary);
    })
}

#[cfg(unix)]
fn restrict(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt as _;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode));
}

#[cfg(not(unix))]
fn restrict(_path: &Path, _mode: u32) {}

/// A random lowercase UUID (version 4).
pub fn uuid() -> String {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).expect("random bytes for an ID");
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32])
}

fn is_uuid(text: &str) -> bool {
    let groups: Vec<&str> = text.split('-').collect();
    groups.len() == 5
        && groups
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(group, length)| group.len() == length && group.chars().all(|char| char.is_ascii_hexdigit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> ChatFiles {
        let root = std::env::temp_dir().join(format!("openarc-chat-files-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        ChatFiles::new(root)
    }

    #[test]
    fn folders_follow_the_platform() {
        let places = Places {
            home: Some("/home/me".into()),
            app_data: Some("C:/Users/me/AppData/Roaming".into()),
            local_app_data: Some("C:/Users/me/AppData/Local".into()),
            xdg_data_home: None,
        };
        assert_eq!(
            ChatFiles::root_for(&places, "macos", None),
            PathBuf::from("/home/me/Library/Application Support/OpenArc/Chat")
        );
        assert_eq!(
            ChatFiles::root_for(&places, "windows", Some("x")),
            PathBuf::from("C:/Users/me/AppData/Roaming/OpenArc/Chat-x")
        );
        assert_eq!(
            ChatFiles::agent_root_for(&places, "windows"),
            PathBuf::from("C:/Users/me/AppData/Local/OpenArc/ChatAgent")
        );
        assert_eq!(ChatFiles::root_for(&places, "linux", None), PathBuf::from("/home/me/.local/share/openarc/Chat"));
        let xdg = Places { xdg_data_home: Some("/data".into()), ..places };
        assert_eq!(ChatFiles::agent_root_for(&xdg, "linux"), PathBuf::from("/data/openarc/ChatAgent"));
    }

    #[test]
    fn the_sign_in_keeps_the_rest_of_auth_json() {
        let files = scratch("auth");
        files.make_directories();
        std::fs::write(files.auth_file(), r#"{"anthropic":{"key":"k"}}"#).unwrap();
        assert!(!files.is_signed_in());
        let credential =
            json!({"type": "oauth", "access": "a", "refresh": "r", "expires": 1, "clientId": "c", "scopes": []});
        files.save_sign_in(credential, &Account { email: Some("me@example.com".into()) }).unwrap();
        assert!(files.is_signed_in());
        assert_eq!(files.account(), Some(Account { email: Some("me@example.com".into()) }));
        let auth: Value = serde_json::from_str(&std::fs::read_to_string(files.auth_file()).unwrap()).unwrap();
        assert_eq!(auth["anthropic"]["key"], "k");
        files.sign_out().unwrap();
        assert!(!files.is_signed_in());
        assert_eq!(files.account(), None);
        let auth: Value = serde_json::from_str(&std::fs::read_to_string(files.auth_file()).unwrap()).unwrap();
        assert_eq!(auth["anthropic"]["key"], "k");
        let _ = std::fs::remove_dir_all(&files.root);
    }

    #[test]
    fn a_renewed_sign_in_replaces_only_the_one_renewed() {
        let files = scratch("renew");
        files.make_directories();
        assert_eq!(files.credential(), None);
        let stored = json!({"type": "oauth", "access": "a1", "refresh": "r1", "expires": 5000, "clientId": "c"});
        files.save_sign_in(stored, &Account::default()).unwrap();
        let credential = files.credential().unwrap();
        assert_eq!(credential.access, "a1");
        assert!(credential.is_fresh(4.) && !credential.is_fresh(5.));
        let renewed = json!({"type": "oauth", "access": "a2", "refresh": "r2", "expires": 9000, "clientId": "c"});
        let kept = files.save_renewed_credential("r1", renewed).unwrap().unwrap();
        assert_eq!((kept.access.as_str(), files.credential().unwrap().refresh.as_str()), ("a2", "r2"));
        // The agent renewed it first: its tokens stay.
        let late = json!({"type": "oauth", "access": "a3", "refresh": "r3", "expires": 9000, "clientId": "c"});
        let kept = files.save_renewed_credential("r1", late).unwrap().unwrap();
        assert_eq!(kept.access, "a2");
        assert_eq!(files.credential().unwrap().access, "a2");
        let _ = std::fs::remove_dir_all(&files.root);
    }

    #[test]
    fn a_stale_lock_is_taken_over() {
        let files = scratch("lock");
        files.make_directories();
        let mut lock = files.auth_file().into_os_string();
        lock.push(".lock");
        std::fs::create_dir(&lock).unwrap();
        let old = SystemTime::now() - Duration::from_secs(30);
        std::fs::set_times(&lock, std::fs::FileTimes::new().set_modified(old)).unwrap();
        let credential = json!({"refresh": "r"});
        files.save_sign_in(credential, &Account::default()).unwrap();
        assert!(files.is_signed_in());
        assert!(!PathBuf::from(&lock).exists());
        let _ = std::fs::remove_dir_all(&files.root);
    }

    #[test]
    fn a_stale_lock_with_contents_is_left_intact() {
        let files = scratch("occupied");
        files.make_directories();
        let lock = files.agent_directory().join("auth.json.lock");
        std::fs::create_dir(&lock).unwrap();
        let marker = lock.join("marker");
        std::fs::write(&marker, "keep").unwrap();
        let old = SystemTime::now() - Duration::from_secs(30);
        std::fs::set_times(&lock, std::fs::FileTimes::new().set_modified(old)).unwrap();
        let error = files.save_sign_in(json!({"refresh": "r"}), &Account::default()).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::DirectoryNotEmpty);
        assert_eq!(std::fs::read_to_string(&marker).unwrap(), "keep");
        assert!(!files.auth_file().exists());
        let _ = std::fs::remove_dir_all(&files.root);
    }

    #[test]
    fn a_writer_holds_the_guard_even_when_its_directory_looks_stale() {
        let files = scratch("guard");
        files.make_directories();
        let directory = files.agent_directory();
        let lock = directory.join("auth.json.lock");
        let other = std::fs::File::create(directory.join("auth.json.guard")).unwrap();
        let result = files.with_auth_lock(|| {
            let old = SystemTime::now() - Duration::from_secs(30);
            std::fs::set_times(&lock, std::fs::FileTimes::new().set_modified(old))?;
            assert!(matches!(other.try_lock(), Err(std::fs::TryLockError::WouldBlock)));
            Err(std::io::Error::other("write failed"))
        });
        assert_eq!(result.unwrap_err().kind(), std::io::ErrorKind::Other);
        assert!(!lock.exists());
        other.try_lock().unwrap();
        drop(other);
        let _ = std::fs::remove_dir_all(&files.root);
    }

    #[test]
    fn settings_keep_the_device_and_the_defaults() {
        let files = scratch("settings");
        let id = files.device_id().unwrap();
        assert!(is_uuid(&id));
        assert_eq!(files.device_id().unwrap(), id);
        files.write_default_model().unwrap();
        let model = models::ModelChoice { provider: "openai".into(), id: "gpt-6.1-terra".into(), name: "T".into() };
        files.save_defaults(Some(&model), Some("high")).unwrap();
        files.write_default_model().unwrap();
        let settings = read_object(&files.settings_file());
        assert_eq!(settings["defaultModel"], "gpt-6.1-terra");
        assert_eq!(settings["defaultThinkingLevel"], "high");
        assert_eq!(settings["deviceId"], json!(id));
        // A default the chat no longer lists gives way to the starting model; the reasoning level stays.
        let gone = models::ModelChoice { provider: "openai".into(), id: "chat-latest".into(), name: "C".into() };
        files.save_defaults(Some(&gone), None).unwrap();
        files.write_default_model().unwrap();
        let settings = read_object(&files.settings_file());
        assert_eq!(settings["defaultModel"], DEFAULT_MODEL_ID);
        assert_eq!(settings["defaultThinkingLevel"], "high");
        assert!(!files.is_fast_mode());
        files.set_fast_mode(true);
        assert!(files.is_fast_mode());
        assert_eq!(files.shown_models(), models::default_shown());
        files.set_shown_models(&["openai/b".into(), "openai/a".into()]);
        assert_eq!(files.shown_models(), ["openai/a", "openai/b"]);
        let _ = std::fs::remove_dir_all(&files.root);
    }
}
