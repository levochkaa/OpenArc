//! The private credential namespace for plugin API calls and declared settings.
//! A single bounded foreground queue preserves order across reads, keystrokes and host restarts.
use super::{App, AsyncApp, CorePluginManifest, Global, Map, Plugins, Rc, Value, current_host, host, json, platform};
use std::collections::VecDeque;

const FAILED: &str = "Could not access the system credential store.";
const LIMIT: usize = 64 * 1024;
type Result = std::result::Result<Option<String>, ()>;
type Finish = Box<dyn FnOnce(Result, &mut App)>;

#[derive(Clone, Copy, PartialEq)]
enum Space {
    Setting,
    Secret,
}

enum Action {
    Read,
    Write(String),
    Delete,
}

impl Action {
    fn save(text: &str) -> Self {
        if text.is_empty() { Self::Delete } else { Self::Write(text.to_owned()) }
    }
}

struct Request {
    name: String,
    host: Option<Rc<host::Host>>,
    from_settings: bool,
    key: String,
    space: Space,
    action: Action,
}

#[cfg(any(not(target_os = "macos"), test))]
fn address(suffix: Option<&str>, plugin: &str, space: Space, key: &str) -> String {
    // Windows folds case and uses NUL-terminated names. Hash a structured tuple into a
    // fixed-length lowercase identifier. Neither key names nor account data enter the label.
    let namespace = match space {
        Space::Secret => "secret",
        Space::Setting => "setting",
    };
    let input = json!([suffix, plugin, namespace, key]).to_string();
    let digest = openarc_core::sync::archive::sha256(input.as_bytes());
    let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("openarc-plugin-v1:{hex}")
}

fn declared(manifest: &CorePluginManifest, key: &str) -> bool {
    manifest.settings.iter().any(|setting| setting.key == key && setting.kind == "secret")
}

impl Request {
    fn current(&self, cx: &App) -> bool {
        let Some(plugins) = cx.try_global::<Plugins>() else { return false };
        self.authorized(plugins)
    }

    fn authorized(&self, plugins: &Plugins) -> bool {
        let same_host = match (&self.host, plugins.hosts.get(&self.name)) {
            (Some(host), Some(current)) => Rc::ptr_eq(host, current),
            (None, None) => self.from_settings,
            _ => false,
        };
        same_host
            && plugins.entries.iter().any(|entry| {
                if entry.name != self.name {
                    return false;
                }
                // A declarative plugin on Windows has a completed probe but no running JS.
                // Conversely, JS may request settings during startup, before reporting ready.
                let active = if self.from_settings {
                    plugins.should_run(entry)
                } else {
                    plugins.can_start(entry, platform()) && self.host.as_ref().is_some_and(|host| host.is_running())
                };
                active
                    && entry.manifest.as_ref().is_some_and(|m| {
                        m.permissions.secrets && (self.space == Space::Secret || declared(m, &self.key))
                    })
            })
    }

    #[cfg(not(target_os = "macos"))]
    async fn execute(&self, cx: &AsyncApp) -> Result {
        use crate::credentials;
        // The headless fallback is an unencrypted file. Plugins must never write there.
        if credentials::file_store().is_some() {
            return Err(());
        }
        let suffix = crate::session::runtime_suffix(crate::launch::args());
        let id = address(suffix.as_deref(), &self.name, self.space, &self.key);
        match &self.action {
            Action::Read => {
                let item = cx.update(|cx| credentials::read(&id, cx)).await.map_err(|_| ())?;
                item.map(|(_, bytes)| String::from_utf8(bytes).map_err(|_| ())).transpose()
            }
            Action::Write(text) => {
                cx.update(|cx| credentials::write(&id, "OpenArc plugin", text.as_bytes(), cx)).await.map_err(|_| ())?;
                Ok(None)
            }
            Action::Delete => {
                // CredDeleteW fails on missing items. Keep deletion idempotent without swallowing store errors.
                #[cfg(windows)]
                {
                    if cx.update(|cx| credentials::read(&id, cx)).await.map_err(|_| ())?.is_none() {
                        return Ok(None);
                    }
                    if !cx.update(|cx| self.current(cx)) {
                        return Err(());
                    }
                }
                cx.update(|cx| credentials::delete(&id, cx)).await.map_err(|_| ())?;
                Ok(None)
            }
        }
    }

    #[cfg(target_os = "macos")]
    async fn execute(&self, _: &AsyncApp) -> Result {
        // Preserve existing Keychain items and runtime suffixes on Mac.
        let label = match self.space {
            Space::Secret => format!("OpenArc plugin {}", self.name),
            Space::Setting => format!("OpenArc plugin setting {}", self.name),
        };
        let service = super::keychain_service(&label);
        let data = match &self.action {
            Action::Read => {
                return openarc_native::settings::keychain_data(&service, &self.key)
                    .map(|bytes| String::from_utf8(bytes).map_err(|_| ()))
                    .transpose();
            }
            Action::Delete => None,
            Action::Write(text) => Some(text.as_bytes()),
        };
        openarc_native::settings::set_keychain_data(&service, &self.key, &label, data).then_some(None).ok_or(())
    }

    fn submit(self, cx: &mut App, done: impl FnOnce(Result, &mut App) + 'static) {
        let queue = cx.default_global::<Queue>();
        if queue.pending.len() >= 64
            || self.key.is_empty()
            || self.key.contains('\0')
            || self.key.len() > LIMIT
            || matches!(&self.action, Action::Write(s) if s.len() > LIMIT)
        {
            cx.defer(move |cx| done(Err(()), cx));
            return;
        }
        queue.pending.push_back((self, Box::new(done)));
        if queue.running {
            return;
        }
        queue.running = true;
        cx.spawn(async |cx| {
            loop {
                let next = cx.update(|cx| cx.global_mut::<Queue>().pending.pop_front());
                let Some((request, done)) = next else { break };
                let result = if cx.update(|cx| request.current(cx)) { request.execute(cx).await } else { Err(()) };
                cx.update(|cx| {
                    // Discard the result if the plugin was turned off or reloaded during a store prompt.
                    done(if request.current(cx) { result } else { Err(()) }, cx);
                });
            }
            cx.update(|cx| cx.global_mut::<Queue>().running = false);
        })
        .detach();
    }
}

#[derive(Default)]
struct Queue {
    pending: VecDeque<(Request, Finish)>,
    running: bool,
}
impl Global for Queue {}

pub(crate) fn setting(
    name: &str,
    key: &str,
    text: Option<&str>,
    cx: &mut App,
    done: impl FnOnce(Result, &mut App) + 'static,
) {
    let host = cx.global::<Plugins>().hosts.get(name).cloned();
    Request {
        name: name.to_owned(),
        host,
        from_settings: true,
        key: key.to_owned(),
        space: Space::Setting,
        action: text.map_or(Action::Read, Action::save),
    }
    .submit(cx, done);
}

fn response(id: Value, result: Result, space: Space, read: bool) -> Value {
    match result {
        Err(()) => json!({"id": id, "error": FAILED}),
        Ok(_) if !read => json!({"id":id, "result":{"ok":true}}),
        Ok(text) if space == Space::Setting => json!({"id":id, "result":{"value":text.unwrap_or_default()}}),
        Ok(text) => json!({"id":id, "result":{"value":text}}),
    }
}

// Called only after the core checks the manifest's permissions.
pub(super) fn answer(
    name: &str,
    host: &Rc<host::Host>,
    manifest: &CorePluginManifest,
    id: &Value,
    method: &str,
    params: &Map<String, Value>,
    cx: &mut App,
) -> bool {
    let key = params.get("key").and_then(Value::as_str).unwrap_or_default();
    let (space, action) = match method {
        "settings.get" if declared(manifest, key) => (Space::Setting, Action::Read),
        "secrets.get" => (Space::Secret, Action::Read),
        "secrets.delete" => (Space::Secret, Action::Delete),
        "secrets.set" => {
            let Some(value) = params.get("value").and_then(Value::as_str) else {
                host.send(&json!({"id":id, "error":"A secret must be a string."}));
                return true;
            };
            (Space::Secret, Action::save(value))
        }
        _ => return false,
    };
    let read = matches!(action, Action::Read);
    let request = Request {
        name: name.to_owned(),
        host: Some(host.clone()),
        from_settings: false,
        key: key.to_owned(),
        space,
        action,
    };
    let (name, host, id) = (name.to_owned(), host.clone(), id.clone());
    request.submit(cx, move |result, cx| {
        if current_host(&name, &host, cx) && host.is_running() {
            host.send(&response(id, result, space, read));
        }
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::{Entry, Record, approval_key};

    #[test]
    fn credential_names_isolate_runtime_plugin_setting_and_case_even_on_windows() {
        let own = address(None, "key-test", Space::Secret, "Token");
        assert!(own.starts_with("openarc-plugin-v1:"));
        assert!(!own.contains("key-test"));
        assert!(!own.contains("Token"));
        for other in [
            address(Some("copy"), "key-test", Space::Secret, "Token"),
            address(None, "other", Space::Secret, "Token"),
            address(None, "key-test", Space::Setting, "Token"),
            address(None, "key-test", Space::Secret, "token"),
            address(None, "key-test", Space::Secret, "Token\0"),
        ] {
            assert!(!own.eq_ignore_ascii_case(&other));
        }
        assert_ne!(address(Some("a-b"), "c", Space::Setting, "key"), address(Some("a"), "b-c", Space::Setting, "key"));
    }

    #[test]
    fn writes_acknowledge_only_success_and_never_echo_data() {
        let sample = Some("synthetic-value".to_owned());
        let id = json!(5);
        let failed = response(id.clone(), Err(()), Space::Secret, false);
        assert_eq!(failed, json!({"id":5,"error":FAILED}));
        assert_eq!(
            response(id.clone(), Ok(sample.clone()), Space::Secret, false),
            json!({"id":5,"result":{"ok":true}})
        );
        assert_eq!(response(id.clone(), Ok(sample), Space::Secret, true)["result"]["value"], "synthetic-value");
        assert_eq!(response(id.clone(), Ok(None), Space::Secret, true)["result"]["value"], Value::Null);
        assert_eq!(response(id, Ok(None), Space::Setting, true)["result"]["value"], "");
        assert!(matches!(Action::save(""), Action::Delete));
        assert!(matches!(Action::save("synthetic-value"), Action::Write(_)));
    }

    #[test]
    fn queued_settings_recheck_approval_and_cannot_impersonate_a_host() {
        let name = "key-test".to_owned();
        let manifest = openarc_core::plugins::read_manifest(
            name.clone(),
            r#"{"manifest":1,"name":"key-test","title":"Test Vault","version":"1.0.0",
                "permissions":{"secrets":true},
                "contributes":{"settings":[{"key":"token","title":"Test key","type":"secret"}]}}"#
                .into(),
        )
        .unwrap();
        let mut plugins = Plugins::default();
        let approval = approval_key(&manifest, platform());
        plugins.entries.push(Entry {
            name: name.clone(),
            folder: Default::default(),
            manifest: Some(manifest),
            problem: None,
        });
        plugins.registry.insert(name.clone(), Record { enabled: true, approved: Some(approval), ..Default::default() });
        let mut request = Request {
            name: name.clone(),
            host: None,
            from_settings: true,
            key: "token".into(),
            space: Space::Setting,
            action: Action::Read,
        };
        // Windows requires a successful LPAC probe even for a declarative plugin.
        assert_eq!(request.authorized(&plugins), !cfg!(windows));
        request.from_settings = false;
        assert!(!request.authorized(&plugins));
        request.from_settings = true;
        request.key = "undeclared".into();
        assert!(!request.authorized(&plugins));
        request.key = "token".into();
        plugins.registry.get_mut(&name).unwrap().enabled = false;
        assert!(!request.authorized(&plugins));
        let record = plugins.registry.get_mut(&name).unwrap();
        record.enabled = true;
        record.approved = None;
        assert!(!request.authorized(&plugins));
    }
}
