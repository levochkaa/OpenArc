//! Plugins: a folder `<config>/plugins/<name>/` with `plugin.json` and a JavaScript `main`. The main runs in its
//! own process (`openarc-plugin-host`, QuickJS, no network, no programs, sandboxed), and its only way out is a
//! channel of newline-delimited JSON to the browser. Everything every shell needs lives here: reading and checking
//! manifests, what a plugin may ask for, the consent text, the views it sends, decide answers and how the host
//! starts on each platform.
//!
//! ```json
//! {
//!   "manifest": 1, "name": "example", "title": "Example", "version": "1.0.0", "main": "main.js",
//!   "permissions": { "tabs": "write", "storage": true, "secrets": true, "network": ["api.github.com"],
//!                    "state": { "events": ["tabs", "navigation"], "intents": ["open", "group", "move"] } },
//!   "contributes": {
//!     "commands": [{ "name": "hello", "title": "Say Hello", "icon": "hand.wave", "view": "list" }],
//!     "toolbar": [{ "id": "hello", "title": "Hello", "icon": "sparkles", "command": "hello" }],
//!     "menus": { "tab": [{ "command": "hello" }] },
//!     "settings": [{ "key": "greeting", "title": "Greeting", "type": "text", "default": "Hi" }],
//!     "themes": [{ "id": "dusk", "title": "Dusk", "file": "themes/dusk.json" }],
//!     "hooks": ["tab.opening", "link.opening"]
//!   }
//! }
//! ```

use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

/// Events a plugin may decide on before the browser acts: cancel, or open another address.
pub const DECIDE_HOOKS: &[&str] = &["tab.opening", "link.opening"];
pub const STATE_EVENTS: &[&str] = &["tabs", "navigation"];
pub const STATE_INTENTS: &[&str] = &["open", "group", "move"];
pub const SETTING_KINDS: &[&str] = &["text", "toggle", "secret"];
/// The most nodes a view may hold.
pub const MAX_VIEW_NODES: usize = 2000;
const MAX_VIEW_DEPTH: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum CorePluginError {
    #[error("{message}")]
    Invalid { message: String },
}

fn invalid(message: impl Into<String>) -> CorePluginError {
    CorePluginError::Invalid { message: message.into() }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CorePluginPermissions {
    /// `none`, `read` (list tabs, hear their events) or `write` (also open, group and move them).
    pub tabs: String,
    pub storage: bool,
    pub secrets: bool,
    /// Hosts `net.fetch` may reach: names, or `*.` and a domain.
    pub network: Vec<String>,
    pub state_events: Vec<String>,
    pub state_intents: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CorePluginCommand {
    pub name: String,
    pub title: String,
    pub icon: Option<String>,
    /// The view the command shows; without one it runs and reports.
    pub view: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CorePluginToolbarItem {
    pub id: String,
    pub title: String,
    pub icon: String,
    pub command: String,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CorePluginSetting {
    pub key: String,
    pub title: String,
    /// `text`, `toggle` or `secret` (kept in the Keychain).
    pub kind: String,
    pub default_text: Option<String>,
    pub default_on: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CorePluginTheme {
    pub id: String,
    pub title: String,
    pub file: String,
}

/// A plugin's manifest, read and checked.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CorePluginManifest {
    pub name: String,
    pub title: String,
    pub version: String,
    pub description: String,
    pub main: Option<String>,
    pub permissions: CorePluginPermissions,
    pub commands: Vec<CorePluginCommand>,
    pub toolbar: Vec<CorePluginToolbarItem>,
    /// Commands the tab context menu lists.
    pub tab_menu: Vec<String>,
    pub settings: Vec<CorePluginSetting>,
    pub themes: Vec<CorePluginTheme>,
    pub hooks: Vec<String>,
    /// Changes whenever what the person approved changes: permissions, contributions or the main file's name.
    pub approval_key: String,
}

fn plain_name(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 64
        && text.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !text.starts_with('-')
}

fn symbol(text: &str) -> bool {
    !text.is_empty() && text.len() <= 64 && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.')
}

/// Reject Win32 drive prefixes, alternate streams, normalized aliases and device names before joining paths.
/// This is a lexical check. A broker still has to reject reparse points when opening a file.
fn windows_component(part: &str) -> bool {
    if part.ends_with([' ', '.']) || part.chars().any(|c| c < ' ' || r#"<>:"/\|?*"#.contains(c)) {
        return false;
    }
    let stem = part.split('.').next().unwrap_or_default().trim_end_matches(' ').to_ascii_uppercase();
    match stem.as_str() {
        "" | "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$" => false,
        _ => !stem
            .strip_prefix("COM")
            .or_else(|| stem.strip_prefix("LPT"))
            .is_some_and(|suffix| suffix.chars().count() == 1 && "0123456789¹²³".contains(suffix)),
    }
}

/// A path inside the plugin's folder: relative, no `..`, no hidden parts.
fn inside_path(text: &str) -> bool {
    !text.is_empty()
        && !text.starts_with('/')
        && !text.contains('\\')
        && text
            .split('/')
            .all(|part| !part.is_empty() && !part.starts_with('.') && (!cfg!(windows) || windows_component(part)))
}

fn host_pattern(text: &str) -> bool {
    let host = text.strip_prefix("*.").unwrap_or(text);
    !host.is_empty()
        && host.len() <= 253
        && host.contains('.')
        && host.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'.')
}

fn string<'a>(object: &'a Map<String, Value>, key: &str, path: &str) -> Result<Option<&'a str>, CorePluginError> {
    match object.get(key) {
        None => Ok(None),
        Some(Value::String(text)) => Ok(Some(text)),
        Some(_) => Err(invalid(format!("{path}{key} must be text"))),
    }
}

fn required<'a>(object: &'a Map<String, Value>, key: &str, path: &str) -> Result<&'a str, CorePluginError> {
    string(object, key, path)?
        .filter(|text| !text.trim().is_empty())
        .ok_or_else(|| invalid(format!("{path}{key} is missing")))
}

fn objects<'a>(value: Option<&'a Value>, path: &str) -> Result<Vec<&'a Map<String, Value>>, CorePluginError> {
    match value {
        None => Ok(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            .enumerate()
            .map(|(index, item)| item.as_object().ok_or_else(|| invalid(format!("{path}[{index}] must be an object"))))
            .collect(),
        Some(_) => Err(invalid(format!("{path} must be a list"))),
    }
}

fn names(value: Option<&Value>, path: &str, allowed: &[&str]) -> Result<Vec<String>, CorePluginError> {
    let Some(value) = value else { return Ok(Vec::new()) };
    let items = value.as_array().ok_or_else(|| invalid(format!("{path} must be a list")))?;
    let mut out: Vec<String> = Vec::new();
    for item in items {
        let name = item.as_str().ok_or_else(|| invalid(format!("{path} must list names")))?;
        if !allowed.contains(&name) {
            return Err(invalid(format!("{path}: {name} isn't one of {}", allowed.join(", "))));
        }
        if !out.iter().any(|known| known == name) {
            out.push(name.to_owned());
        }
    }
    Ok(out)
}

/// Reads `plugin.json` of the folder `folder_name`. A manifest that breaks a rule is refused whole, with the rule.
#[uniffi::export(name = "core_plugin_read_manifest")]
pub fn read_manifest(folder_name: String, json: String) -> Result<CorePluginManifest, CorePluginError> {
    let value: Value =
        serde_json::from_str(&json).map_err(|error| invalid(format!("plugin.json isn't JSON: {error}")))?;
    let root = value.as_object().ok_or_else(|| invalid("plugin.json must hold an object"))?;
    match root.get("manifest") {
        Some(Value::Number(number)) if number.as_u64() == Some(1) => {}
        _ => return Err(invalid("plugin.json needs \"manifest\": 1")),
    }
    let name = required(root, "name", "")?;
    if !plain_name(name) {
        return Err(invalid("name must be lowercase letters, digits and dashes"));
    }
    if cfg!(windows) && !windows_component(name) {
        return Err(invalid("name is reserved on Windows"));
    }
    if name != folder_name {
        return Err(invalid(format!("the folder is {folder_name}, and plugin.json names {name}")));
    }
    let main = string(root, "main", "")?.map(str::to_owned);
    if let Some(main) = &main
        && !(inside_path(main) && main.ends_with(".js"))
    {
        return Err(invalid("main must be a .js file inside the plugin's folder"));
    }

    let permissions = match root.get("permissions") {
        None => Map::new(),
        Some(Value::Object(object)) => object.clone(),
        Some(_) => return Err(invalid("permissions must be an object")),
    };
    for key in permissions.keys() {
        if !["tabs", "storage", "secrets", "network", "state"].contains(&key.as_str()) {
            return Err(invalid(format!("permissions.{key} isn't a permission")));
        }
    }
    let tabs = match permissions.get("tabs") {
        None | Some(Value::Bool(false)) => "none",
        Some(Value::String(level)) if level == "read" || level == "write" => level.as_str(),
        Some(_) => return Err(invalid("permissions.tabs must be \"read\", \"write\" or false")),
    }
    .to_owned();
    let flag = |key: &str| match permissions.get(key) {
        None | Some(Value::Bool(false)) => Ok(false),
        Some(Value::Bool(true)) => Ok(true),
        Some(_) => Err(invalid(format!("permissions.{key} must be true or false"))),
    };
    let network = match permissions.get("network") {
        None | Some(Value::Bool(false)) => Vec::new(),
        Some(Value::Array(hosts)) => {
            let mut out = Vec::new();
            for host in hosts {
                let host = host.as_str().map(str::to_ascii_lowercase).unwrap_or_default();
                if !host_pattern(&host) {
                    return Err(invalid(format!("permissions.network: {host} isn't a host or *.domain")));
                }
                out.push(host);
            }
            if out.is_empty() || out.len() > 32 {
                return Err(invalid("permissions.network lists 1 to 32 hosts"));
            }
            out
        }
        Some(_) => return Err(invalid("permissions.network must list hosts")),
    };
    let state = permissions.get("state").and_then(Value::as_object);
    let state_events = names(state.and_then(|state| state.get("events")), "permissions.state.events", STATE_EVENTS)?;
    let state_intents =
        names(state.and_then(|state| state.get("intents")), "permissions.state.intents", STATE_INTENTS)?;
    if !state_events.is_empty() && tabs == "none" {
        return Err(invalid("permissions.state.events needs permissions.tabs"));
    }
    if !state_intents.is_empty() && tabs != "write" {
        return Err(invalid("permissions.state.intents needs permissions.tabs \"write\""));
    }
    let permissions = CorePluginPermissions {
        tabs,
        storage: flag("storage")?,
        secrets: flag("secrets")?,
        network,
        state_events,
        state_intents,
    };

    let contributes = match root.get("contributes") {
        None => Map::new(),
        Some(Value::Object(object)) => object.clone(),
        Some(_) => return Err(invalid("contributes must be an object")),
    };
    for key in contributes.keys() {
        if !["commands", "toolbar", "menus", "settings", "themes", "hooks"].contains(&key.as_str()) {
            return Err(invalid(format!("contributes.{key} isn't something a plugin can add")));
        }
    }
    let mut commands: Vec<CorePluginCommand> = Vec::new();
    for item in objects(contributes.get("commands"), "contributes.commands")? {
        let command_name = required(item, "name", "contributes.commands.")?;
        if !plain_name(command_name) || commands.iter().any(|known| known.name == command_name) {
            return Err(invalid(format!("contributes.commands: {command_name} must be a new plain name")));
        }
        let icon = string(item, "icon", "contributes.commands.")?;
        if icon.is_some_and(|icon| !symbol(icon)) {
            return Err(invalid("contributes.commands.icon must be an SF Symbol name"));
        }
        let view = string(item, "view", "contributes.commands.")?;
        if view.is_some_and(|view| !plain_name(view)) {
            return Err(invalid("contributes.commands.view must be a plain name"));
        }
        commands.push(CorePluginCommand {
            name: command_name.to_owned(),
            title: required(item, "title", "contributes.commands.")?.to_owned(),
            icon: icon.map(str::to_owned),
            view: view.map(str::to_owned),
        });
    }
    if commands.len() > 64 {
        return Err(invalid("a plugin adds at most 64 commands"));
    }
    let known_command = |command: &str| commands.iter().any(|known| known.name == command);
    let mut toolbar: Vec<CorePluginToolbarItem> = Vec::new();
    for item in objects(contributes.get("toolbar"), "contributes.toolbar")? {
        let id = required(item, "id", "contributes.toolbar.")?;
        let command = required(item, "command", "contributes.toolbar.")?;
        let icon = required(item, "icon", "contributes.toolbar.")?;
        if !plain_name(id) || toolbar.iter().any(|known| known.id == id) || !known_command(command) || !symbol(icon) {
            return Err(invalid(format!(
                "contributes.toolbar: {id} needs a new plain id, an SF Symbol icon and one of the plugin's commands"
            )));
        }
        toolbar.push(CorePluginToolbarItem {
            id: id.to_owned(),
            title: required(item, "title", "contributes.toolbar.")?.to_owned(),
            icon: icon.to_owned(),
            command: command.to_owned(),
        });
    }
    let mut tab_menu = Vec::new();
    if let Some(menus) = contributes.get("menus") {
        let menus = menus.as_object().ok_or_else(|| invalid("contributes.menus must be an object"))?;
        for (menu, entries) in menus {
            if menu != "tab" {
                return Err(invalid(format!("contributes.menus.{menu} isn't a menu; tab is")));
            }
            for item in objects(Some(entries), "contributes.menus.tab")? {
                let command = required(item, "command", "contributes.menus.tab.")?;
                if !known_command(command) {
                    return Err(invalid(format!(
                        "contributes.menus.tab: {command} isn't one of the plugin's commands"
                    )));
                }
                tab_menu.push(command.to_owned());
            }
        }
    }
    let mut settings: Vec<CorePluginSetting> = Vec::new();
    for item in objects(contributes.get("settings"), "contributes.settings")? {
        let key = required(item, "key", "contributes.settings.")?;
        let kind = string(item, "type", "contributes.settings.")?.unwrap_or("text");
        if !plain_name(key) || settings.iter().any(|known| known.key == key) || !SETTING_KINDS.contains(&kind) {
            return Err(invalid(format!(
                "contributes.settings: {key} needs a new plain key and a type of text, toggle or secret"
            )));
        }
        if kind == "secret" && !permissions.secrets {
            return Err(invalid("a secret setting needs permissions.secrets"));
        }
        let (default_text, default_on) = match (kind, item.get("default")) {
            (_, None) => (None, false),
            ("toggle", Some(Value::Bool(on))) => (None, *on),
            ("text", Some(Value::String(text))) => (Some(text.clone()), false),
            _ => return Err(invalid(format!("contributes.settings.{key}.default doesn't fit its type"))),
        };
        settings.push(CorePluginSetting {
            key: key.to_owned(),
            title: required(item, "title", "contributes.settings.")?.to_owned(),
            kind: kind.to_owned(),
            default_text,
            default_on,
        });
    }
    let mut themes: Vec<CorePluginTheme> = Vec::new();
    for item in objects(contributes.get("themes"), "contributes.themes")? {
        let id = required(item, "id", "contributes.themes.")?;
        let file = required(item, "file", "contributes.themes.")?;
        if !plain_name(id)
            || !inside_path(file)
            || !file.ends_with(".json")
            || themes.iter().any(|known| known.id == id)
        {
            return Err(invalid(format!(
                "contributes.themes: {id} needs a new plain id and a .json file in the plugin"
            )));
        }
        themes.push(CorePluginTheme {
            id: id.to_owned(),
            title: required(item, "title", "contributes.themes.")?.to_owned(),
            file: file.to_owned(),
        });
    }
    let hooks = names(contributes.get("hooks"), "contributes.hooks", DECIDE_HOOKS)?;
    if !hooks.is_empty() && permissions.tabs == "none" {
        return Err(invalid("decide hooks need permissions.tabs"));
    }
    if main.is_none() && (!commands.is_empty() || !hooks.is_empty() || !permissions.state_events.is_empty()) {
        return Err(invalid("commands, hooks and state events need a main file"));
    }

    let approved = json!({
        "main": main, "permissions": root.get("permissions"), "contributes": root.get("contributes"),
    });
    let approval_key =
        Sha256::digest(approved.to_string().as_bytes()).iter().take(12).map(|b| format!("{b:02x}")).collect();
    Ok(CorePluginManifest {
        name: name.to_owned(),
        title: string(root, "title", "")?.unwrap_or(name).to_owned(),
        version: string(root, "version", "")?.unwrap_or("0").to_owned(),
        description: string(root, "description", "")?.unwrap_or_default().to_owned(),
        main,
        permissions,
        commands,
        toolbar,
        tab_menu,
        settings,
        themes,
        hooks,
        approval_key,
    })
}

/// What the consent sheet lists, most reach first.
#[uniffi::export(name = "core_plugin_consent_lines")]
pub fn consent_lines(manifest: CorePluginManifest) -> Vec<String> {
    let permissions = &manifest.permissions;
    let mut lines = Vec::new();
    if !manifest.hooks.is_empty() {
        lines.push("Can stop or redirect tabs and links before they open".to_owned());
    }
    match permissions.tabs.as_str() {
        "write" => lines.push("Sees your tabs' addresses and titles, and opens, groups and moves tabs".to_owned()),
        "read" => lines.push("Sees your tabs' addresses and titles".to_owned()),
        _ => {}
    }
    if permissions.state_events.iter().any(|event| event == "navigation") {
        lines.push("Hears each page you go to".to_owned());
    }
    if !permissions.network.is_empty() {
        lines.push(format!("Connects to {}", permissions.network.join(", ")));
    }
    if permissions.secrets {
        let store = if cfg!(windows) {
            "Windows Credential Manager"
        } else if cfg!(target_os = "linux") {
            "the system keyring"
        } else {
            "your Keychain"
        };
        lines.push(format!("Keeps its own secrets in {store}"));
    }
    if permissions.storage {
        lines.push("Stores its own data".to_owned());
    }
    let mut adds = Vec::new();
    if !manifest.commands.is_empty() {
        let count = manifest.commands.len();
        adds.push(if count == 1 { "1 command".to_owned() } else { format!("{count} commands") });
    }
    if !manifest.toolbar.is_empty() {
        adds.push("toolbar buttons".to_owned());
    }
    if !manifest.tab_menu.is_empty() {
        adds.push("tab menu items".to_owned());
    }
    if !manifest.themes.is_empty() {
        adds.push("themes".to_owned());
    }
    if !adds.is_empty() {
        lines.push(format!("Adds {}", adds.join(", ")));
    }
    if lines.is_empty() {
        lines.push("Asks for nothing beyond its own settings".to_owned());
    }
    lines
}

/// Whether a plugin may make a request, and why not.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CorePluginVerdict {
    pub allowed: bool,
    pub reason: String,
}

fn verdict(allowed: bool, reason: &str) -> CorePluginVerdict {
    CorePluginVerdict { allowed, reason: if allowed { String::new() } else { reason.to_owned() } }
}

/// Whether `host` is one of the patterns: a name, or `*.` a domain (the domain and its subdomains).
pub fn host_allowed(patterns: &[String], host: &str) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    patterns.iter().any(|pattern| match pattern.strip_prefix("*.") {
        Some(domain) => host == domain || host.ends_with(&format!(".{domain}")),
        None => host == *pattern,
    })
}

/// Holds a request from the plugin's main to its manifest. The browser asks before doing anything; the plugin's
/// own code never decides what it may do.
#[uniffi::export(name = "core_plugin_check_request")]
pub fn check_request(manifest: CorePluginManifest, method: String, params: String) -> CorePluginVerdict {
    let permissions = &manifest.permissions;
    let params: Value = serde_json::from_str(&params).unwrap_or(Value::Null);
    match method.as_str() {
        "ui.toast" | "ui.refresh" | "settings.get" | "log" => verdict(true, ""),
        "tabs.list" => verdict(permissions.tabs != "none", "tabs.list needs permissions.tabs"),
        "tabs.open" => {
            let urls = params.get("urls").and_then(Value::as_array).map_or(0, Vec::len);
            let web = params.get("urls").and_then(Value::as_array).is_some_and(|urls| {
                urls.iter().all(|url| {
                    url.as_str().is_some_and(|url| url.starts_with("https://") || url.starts_with("http://"))
                })
            });
            if permissions.tabs != "write" {
                verdict(false, "tabs.open needs permissions.tabs \"write\"")
            } else if !(1..=10).contains(&urls) || !web {
                verdict(false, "tabs.open takes 1 to 10 http or https addresses")
            } else {
                verdict(true, "")
            }
        }
        "tabs.group" | "tabs.move" => {
            let intent = &method["tabs.".len()..];
            verdict(
                permissions.state_intents.iter().any(|known| known == intent),
                &format!("{method} needs \"{intent}\" in permissions.state.intents"),
            )
        }
        "state.subscribe" => {
            let topics: Vec<&str> = params
                .get("topics")
                .and_then(Value::as_array)
                .map(|topics| topics.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            let missing = topics.iter().find(|topic| !permissions.state_events.iter().any(|known| known == *topic));
            match missing {
                Some(topic) => verdict(false, &format!("state.subscribe: {topic} isn't in permissions.state.events")),
                None => verdict(true, ""),
            }
        }
        "storage.get" | "storage.set" | "storage.delete" => {
            verdict(permissions.storage, "storage needs permissions.storage")
        }
        "secrets.get" | "secrets.set" | "secrets.delete" => {
            verdict(permissions.secrets, "secrets need permissions.secrets")
        }
        "net.fetch" => {
            let url = params.get("url").and_then(Value::as_str).unwrap_or_default();
            let host = url
                .strip_prefix("https://")
                .or_else(|| url.strip_prefix("http://"))
                .map(|rest| rest.split(['/', '?', '#']).next().unwrap_or(""))
                .map(|authority| authority.rsplit_once('@').map_or(authority, |(_, host)| host))
                .map(|authority| authority.split(':').next().unwrap_or(""))
                .unwrap_or_default();
            if host.is_empty() {
                verdict(false, "net.fetch takes an http or https address")
            } else {
                verdict(
                    host_allowed(&permissions.network, host),
                    &format!("net.fetch: {host} isn't in permissions.network"),
                )
            }
        }
        _ => verdict(false, &format!("{method} isn't something a plugin can ask for")),
    }
}

/// One node of a view a plugin sends. The shell draws it with its own controls.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CorePluginNode {
    /// `List`, `Section`, `Item`, `Detail`, `Form`, `TextField`, `Toggle`, `ActionPanel`, `Action`, `Text`.
    pub kind: String,
    pub id: Option<String>,
    pub title: String,
    pub subtitle: String,
    /// A Detail's Markdown or a Text's text.
    pub text: String,
    pub placeholder: String,
    /// A TextField's value; a Toggle's is `on`.
    pub value: String,
    pub on: bool,
    pub icon: Option<String>,
    /// The plugin's handler for an Action, a form's submit or a field's change.
    pub handler: Option<String>,
    /// `https` address an Action opens in a new tab, or text it copies, instead of a handler.
    pub open_url: Option<String>,
    pub copy_text: Option<String>,
    pub children: Vec<CorePluginNode>,
}

const NODE_KINDS: &[&str] =
    &["List", "Section", "Item", "Detail", "Form", "TextField", "Toggle", "ActionPanel", "Action", "Text"];

fn node(value: &Value, depth: usize, count: &mut usize) -> Result<CorePluginNode, CorePluginError> {
    *count += 1;
    if *count > MAX_VIEW_NODES {
        return Err(invalid(format!("a view holds at most {MAX_VIEW_NODES} nodes")));
    }
    if depth > MAX_VIEW_DEPTH {
        return Err(invalid(format!("a view nests at most {MAX_VIEW_DEPTH} levels")));
    }
    let object = value.as_object().ok_or_else(|| invalid("a view node must be an object"))?;
    let kind = object.get("type").and_then(Value::as_str).unwrap_or_default();
    if !NODE_KINDS.contains(&kind) {
        return Err(invalid(format!("{kind:?} isn't a view node; use {}", NODE_KINDS.join(", "))));
    }
    let props = object.get("props").and_then(Value::as_object).cloned().unwrap_or_default();
    let text = |key: &str| -> Result<String, CorePluginError> {
        match props.get(key) {
            None | Some(Value::Null) => Ok(String::new()),
            Some(Value::String(text)) if text.len() <= 64 * 1024 => Ok(text.clone()),
            Some(Value::Number(number)) => Ok(number.to_string()),
            Some(_) => Err(invalid(format!("{kind}.{key} must be text up to 64 KB"))),
        }
    };
    let optional =
        |key: &str| -> Result<Option<String>, CorePluginError> { text(key).map(|t| (!t.is_empty()).then_some(t)) };
    let icon = optional("icon")?;
    if icon.as_deref().is_some_and(|icon| !symbol(icon)) {
        return Err(invalid(format!("{kind}.icon must be an SF Symbol name")));
    }
    let open_url = optional("url")?;
    if open_url.as_deref().is_some_and(|url| !(url.starts_with("https://") || url.starts_with("http://"))) {
        return Err(invalid("Action.url must be an http or https address"));
    }
    let mut children = Vec::new();
    match object.get("children") {
        None | Some(Value::Null) => {}
        Some(Value::Array(items)) => {
            for item in items {
                if item.is_null() || item == &Value::Bool(false) {
                    continue;
                }
                if let Some(text) = item.as_str() {
                    children.push(CorePluginNode { kind: "Text".into(), text: text.to_owned(), ..empty_node() });
                    continue;
                }
                children.push(node(item, depth + 1, count)?);
            }
        }
        Some(_) => return Err(invalid(format!("{kind}.children must be a list"))),
    }
    Ok(CorePluginNode {
        kind: kind.to_owned(),
        id: optional("id")?,
        title: text("title")?,
        subtitle: text("subtitle")?,
        text: if kind == "Detail" { text("markdown")? } else { text("text")? },
        placeholder: text("placeholder")?,
        value: text("value")?,
        on: props.get("value").and_then(Value::as_bool).unwrap_or(false),
        icon,
        handler: optional("handler")?,
        open_url,
        copy_text: optional("copy")?,
        children,
    })
}

fn empty_node() -> CorePluginNode {
    CorePluginNode {
        kind: String::new(),
        id: None,
        title: String::new(),
        subtitle: String::new(),
        text: String::new(),
        placeholder: String::new(),
        value: String::new(),
        on: false,
        icon: None,
        handler: None,
        open_url: None,
        copy_text: None,
        children: Vec::new(),
    }
}

/// Checks a view a plugin rendered (`{type, props, children}` all the way down) and gives it typed.
#[uniffi::export(name = "core_plugin_read_view")]
pub fn read_view(json: String) -> Result<CorePluginNode, CorePluginError> {
    if json.len() > 4 << 20 {
        return Err(invalid("a view is at most 4 MB"));
    }
    let value: Value = serde_json::from_str(&json).map_err(|error| invalid(format!("the view isn't JSON: {error}")))?;
    let mut count = 0;
    node(&value, 0, &mut count)
}

/// A plugin's answer to a decide hook.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CorePluginDecision {
    /// `none` (go on), `cancel`, or `redirect` to `url`.
    pub kind: String,
    pub url: Option<String>,
}

/// Reads a decide answer: `{cancel: true}`, `{url}` (http or https) or anything else for no decision.
#[uniffi::export(name = "core_plugin_decision")]
pub fn decision(answer: String) -> CorePluginDecision {
    let value: Value = serde_json::from_str(&answer).unwrap_or(Value::Null);
    if value.get("cancel") == Some(&Value::Bool(true)) {
        return CorePluginDecision { kind: "cancel".into(), url: None };
    }
    if let Some(url) = value.get("url").and_then(Value::as_str)
        && (url.starts_with("https://") || url.starts_with("http://"))
        && url.len() <= 2048
    {
        return CorePluginDecision { kind: "redirect".into(), url: Some(url.to_owned()) };
    }
    CorePluginDecision { kind: "none".into(), url: None }
}

// MARK: - Starting the host

/// Where the host runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CorePluginPlatform {
    Mac,
    Linux,
    Windows,
}

/// What a sandbox needs to start one plugin's host.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CorePluginLaunchRequest {
    /// The `openarc-plugin-host` executable.
    pub host: String,
    /// The plugin's folder; the host reads only this and the system.
    pub plugin_folder: String,
    /// The main file, inside the folder.
    pub main: String,
    pub memory_mb: u32,
}

/// Starts a plugin's host confined to its folder. Each platform has its own; one that can't confine the host
/// refuses rather than start it unconfined.
pub trait PluginSandbox {
    /// Also checked before honoring an approval or publishing any of the plugin's contributions.
    fn unavailable_reason(&self) -> Option<String>;

    /// The argv that starts the host inside the sandbox; the channel is descriptor 3.
    fn command(&self, request: &CorePluginLaunchRequest) -> Result<Vec<String>, CorePluginError>;
}

/// macOS: `sandbox-exec` with a Seatbelt profile that denies by default. Paths go in as parameters, never into
/// the profile's text. The host may read the system's libraries, its own binary and the plugin's folder, and
/// nothing else: no network, no other files, no programs.
pub struct SeatbeltSandbox;

pub const SEATBELT_PROFILE: &str = r#"(version 1)
(deny default)
(import "system.sb")
(allow process-exec (literal (param "HOST")))
(allow file-read* (literal (param "HOST")) (subpath (param "PLUGIN")))
(allow file-read-metadata)
(allow sysctl-read)
(deny network*)
(deny process-fork)
"#;

impl PluginSandbox for SeatbeltSandbox {
    fn unavailable_reason(&self) -> Option<String> {
        None
    }

    fn command(&self, request: &CorePluginLaunchRequest) -> Result<Vec<String>, CorePluginError> {
        if !request.host.starts_with('/') || !request.plugin_folder.starts_with('/') {
            return Err(invalid("the host and the plugin's folder must be absolute paths"));
        }
        let mut argv = mac_host(&request.host, &request.plugin_folder);
        argv.extend([
            "--main".into(),
            format!("{}/{}", request.plugin_folder.trim_end_matches('/'), request.main),
            "--memory-mb".into(),
            request.memory_mb.clamp(16, 1024).to_string(),
        ]);
        Ok(argv)
    }
}

fn mac_host(host: &str, folder: &str) -> Vec<String> {
    vec![
        "/usr/bin/sandbox-exec".into(),
        "-D".into(),
        format!("HOST={}", host),
        "-D".into(),
        format!("PLUGIN={}", folder),
        "-p".into(),
        SEATBELT_PROFILE.into(),
        host.to_owned(),
    ]
}

/// The agent runs only embedded code and snippets from its channel. Grant no plugin directory.
#[uniffi::export(name = "core_agent_repl_launch_command")]
pub fn agent_repl_launch_command(host: String) -> Vec<String> {
    let mut argv = mac_host(&host, &host);
    argv.push("--agent-repl".into());
    argv
}

#[cfg(any(target_os = "linux", test))]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::linux_host;

/// Platforms without a sandbox never start the plugin host.
pub struct UnsupportedSandbox(pub &'static str);

impl UnsupportedSandbox {
    fn reason(&self) -> String {
        format!("Plugins don't run on {} yet: no sandbox confines their host there.", self.0)
    }
}

impl PluginSandbox for UnsupportedSandbox {
    fn unavailable_reason(&self) -> Option<String> {
        Some(self.reason())
    }

    fn command(&self, _request: &CorePluginLaunchRequest) -> Result<Vec<String>, CorePluginError> {
        Err(invalid(self.reason()))
    }
}

pub fn sandbox(platform: CorePluginPlatform) -> Box<dyn PluginSandbox> {
    match platform {
        CorePluginPlatform::Mac => Box::new(SeatbeltSandbox),
        #[cfg(target_os = "linux")]
        CorePluginPlatform::Linux => Box::new(linux::LinuxSandbox),
        #[cfg(not(target_os = "linux"))]
        CorePluginPlatform::Linux => Box::new(UnsupportedSandbox("Linux")),
        CorePluginPlatform::Windows => Box::new(UnsupportedSandbox("Windows")),
    }
}

/// The argv that starts a plugin's host on this platform, or why it can't start.
#[uniffi::export(name = "core_plugin_launch_command")]
pub fn launch_command(
    platform: CorePluginPlatform,
    request: CorePluginLaunchRequest,
) -> Result<Vec<String>, CorePluginError> {
    sandbox(platform).command(&request)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = r#"{
      "manifest": 1, "name": "example", "title": "Example", "version": "1.0.0", "main": "main.js",
      "permissions": { "tabs": "write", "storage": true, "secrets": true, "network": ["api.github.com", "*.example.org"],
                       "state": { "events": ["tabs", "navigation"], "intents": ["open", "group"] } },
      "contributes": {
        "commands": [{ "name": "hello", "title": "Say Hello", "icon": "hand.wave", "view": "list" }, { "name": "count", "title": "Count" }],
        "toolbar": [{ "id": "hello", "title": "Hello", "icon": "sparkles", "command": "hello" }],
        "menus": { "tab": [{ "command": "count" }] },
        "settings": [{ "key": "greeting", "title": "Greeting", "type": "text", "default": "Hi" },
                     { "key": "token", "title": "Token", "type": "secret" }, { "key": "loud", "title": "Loud", "type": "toggle", "default": true }],
        "themes": [{ "id": "dusk", "title": "Dusk", "file": "themes/dusk.json" }],
        "hooks": ["tab.opening"]
      }
    }"#;

    fn example() -> CorePluginManifest {
        read_manifest("example".into(), EXAMPLE.into()).unwrap()
    }

    #[test]
    fn reads_a_manifest() {
        let manifest = example();
        assert_eq!(manifest.title, "Example");
        assert_eq!(manifest.permissions.tabs, "write");
        assert_eq!(manifest.permissions.network, vec!["api.github.com", "*.example.org"]);
        assert_eq!(manifest.commands.len(), 2);
        assert_eq!(manifest.commands[0].view.as_deref(), Some("list"));
        assert_eq!(manifest.toolbar[0].command, "hello");
        assert_eq!(manifest.tab_menu, vec!["count"]);
        assert_eq!(manifest.settings[0].default_text.as_deref(), Some("Hi"));
        assert!(manifest.settings[2].default_on);
        assert_eq!(manifest.hooks, vec!["tab.opening"]);
        assert_eq!(manifest.approval_key.len(), 24);
        let changed =
            read_manifest("example".into(), EXAMPLE.replace("\"storage\": true", "\"storage\": false")).unwrap();
        assert_ne!(changed.approval_key, manifest.approval_key);
        let renamed =
            read_manifest("example".into(), EXAMPLE.replace("\"version\": \"1.0.0\"", "\"version\": \"2\"")).unwrap();
        assert_eq!(renamed.approval_key, manifest.approval_key);
    }

    #[test]
    fn windows_file_names_cannot_select_devices_drives_or_streams() {
        for part in [
            "C:",
            "C:main.js",
            "theme:stream.json",
            "nUl.js",
            "CON .json",
            "COM1",
            "lpt².txt",
            "AUX",
            "CONOUT$",
            "dir.",
            "dir ",
            "bad\0name",
            "a*b",
            "a?b",
        ] {
            assert!(!windows_component(part), "{part:?}");
        }
        for part in ["comics", "auxiliary", "com10", "main.js", "night sky.json", "тема.json"] {
            assert!(windows_component(part), "{part:?}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_checks_the_folder_main_and_theme_before_approval() {
        for path in ["C:/outside.js", "D:outside.js", "dir./main.js", "aux/main.js", "file:main.js"] {
            assert!(read_manifest("example".into(), EXAMPLE.replace("main.js", path)).is_err(), "{path}");
        }
        for path in ["C:/outside.json", "file:theme.json", "themes/COM1.json"] {
            assert!(read_manifest("example".into(), EXAMPLE.replace("themes/dusk.json", path)).is_err(), "{path}");
        }
        assert!(read_manifest("nul".into(), EXAMPLE.replace("\"example\"", "\"nul\"")).is_err());
    }

    #[test]
    fn refuses_what_breaks_a_rule() {
        for (from, to, rule) in [
            ("\"name\": \"example\"", "\"name\": \"other\"", "folder"),
            ("\"manifest\": 1", "\"manifest\": 2", "manifest"),
            ("\"main.js\"", "\"../main.js\"", "main"),
            ("\"tabs\": \"write\"", "\"tabs\": false", "permissions.tabs"),
            ("\"api.github.com\"", "\"localhost\"", "network"),
            ("\"command\": \"hello\" }]", "\"command\": \"nope\" }]", "toolbar"),
            ("\"command\": \"count\"", "\"command\": \"nope\"", "menus"),
            ("\"tab.opening\"", "\"page.loaded\"", "hooks"),
            ("\"secrets\": true", "\"secrets\": false", "secret"),
            ("\"storage\": true", "\"camera\": true", "camera"),
            ("\"themes/dusk.json\"", "\"/etc/dusk.json\"", "themes"),
        ] {
            let error = read_manifest("example".into(), EXAMPLE.replacen(from, to, 1)).unwrap_err().to_string();
            assert!(error.contains(rule), "{from} → {to}: {error}");
        }
    }

    #[test]
    fn requests_follow_permissions() {
        let manifest = example();
        let check = |method: &str, params: &str| check_request(manifest.clone(), method.into(), params.into());
        assert!(check("tabs.list", "{}").allowed);
        assert!(check("tabs.open", r#"{"urls":["https://a.test/"]}"#).allowed);
        assert!(!check("tabs.open", r#"{"urls":["file:///etc/passwd"]}"#).allowed);
        assert!(check("tabs.group", "{}").allowed);
        assert!(!check("tabs.move", "{}").allowed);
        assert!(check("net.fetch", r#"{"url":"https://api.github.com/repos"}"#).allowed);
        assert!(check("net.fetch", r#"{"url":"https://www.example.org/"}"#).allowed);
        assert!(check("net.fetch", r#"{"url":"https://example.org:8443/"}"#).allowed);
        assert!(!check("net.fetch", r#"{"url":"https://evil.test/?api.github.com"}"#).allowed);
        assert!(!check("net.fetch", r#"{"url":"https://api.github.com@evil.test/"}"#).allowed);
        assert!(check("state.subscribe", r#"{"topics":["tabs"]}"#).allowed);
        assert!(!check("state.subscribe", r#"{"topics":["downloads"]}"#).allowed);
        assert!(!check("shell.run", "{}").allowed);
        let bare = read_manifest("bare".into(), r#"{"manifest":1,"name":"bare","main":"m.js"}"#.into()).unwrap();
        assert!(!check_request(bare.clone(), "storage.get".into(), "{}".into()).allowed);
        assert!(!check_request(bare.clone(), "tabs.list".into(), "{}".into()).allowed);
        assert_eq!(consent_lines(bare), vec!["Asks for nothing beyond its own settings"]);
        let lines = consent_lines(manifest).join("\n");
        assert!(lines.starts_with("Can stop or redirect"));
        assert!(lines.contains("Connects to api.github.com, *.example.org"));
        let single = read_manifest("one".into(), r#"{"manifest":1,"name":"one","main":"main.js","permissions":{"secrets":true},"contributes":{"commands":[{"name":"hello","title":"Hello"}]}}"#.into()).unwrap();
        let lines = consent_lines(single);
        assert!(lines.iter().any(|line| line == "Adds 1 command"));
        if cfg!(windows) {
            assert!(lines.iter().any(|line| line.contains("Credential Manager")));
        } else if cfg!(target_os = "linux") {
            assert!(lines.iter().any(|line| line.contains("system keyring")));
        }
    }

    #[test]
    fn views_are_checked() {
        let view = read_view(
            r#"{"type":"List","props":{"title":"Releases"},"children":[
                {"type":"Item","props":{"title":"v1","subtitle":"today","icon":"tag"},"children":[
                  {"type":"ActionPanel","children":[{"type":"Action","props":{"title":"Open","url":"https://x.test/"}},
                                                    {"type":"Action","props":{"title":"Run","handler":"h1"}}]}]},
                "loose text", null]}"#
                .into(),
        )
        .unwrap();
        assert_eq!(view.kind, "List");
        assert_eq!(view.children.len(), 2);
        assert_eq!(view.children[0].children[0].children[1].handler.as_deref(), Some("h1"));
        assert_eq!(view.children[1].kind, "Text");
        assert!(read_view(r#"{"type":"Script"}"#.into()).is_err());
        assert!(read_view(r#"{"type":"Action","props":{"url":"javascript:alert(1)"}}"#.into()).is_err());
        let deep = (0..20)
            .fold(r#"{"type":"Text"}"#.to_owned(), |inner, _| format!(r#"{{"type":"List","children":[{inner}]}}"#));
        assert!(read_view(deep).is_err());
    }

    #[test]
    fn agent_host_only_uses_the_embedded_repl() {
        let host = "/Applications/OpenArc.app/Contents/Resources/bin/openarc-plugin-host";
        let argv = agent_repl_launch_command(host.into());
        assert_eq!(argv[0], "/usr/bin/sandbox-exec");
        assert!(argv.contains(&format!("PLUGIN={host}")));
        assert!(argv.contains(&SEATBELT_PROFILE.to_owned()));
        assert!(argv.ends_with(&[host.into(), "--agent-repl".into()]));
        assert!(!argv.iter().any(|arg| arg == "--main"));
    }

    #[test]
    fn decisions_and_sandboxes() {
        assert_eq!(decision(r#"{"cancel":true}"#.into()).kind, "cancel");
        assert_eq!(decision(r#"{"url":"https://b.test/"}"#.into()).url.as_deref(), Some("https://b.test/"));
        assert_eq!(decision(r#"{"url":"javascript:x"}"#.into()).kind, "none");
        assert_eq!(decision("null".into()).kind, "none");
        let request = CorePluginLaunchRequest {
            host: "/A.app/host".into(),
            plugin_folder: "/c/plugins/example".into(),
            main: "main.js".into(),
            memory_mb: 99999,
        };
        let argv = launch_command(CorePluginPlatform::Mac, request.clone()).unwrap();
        assert_eq!(argv[0], "/usr/bin/sandbox-exec");
        assert!(argv.contains(&"HOST=/A.app/host".to_owned()));
        assert!(argv.contains(&"/c/plugins/example/main.js".to_owned()));
        assert_eq!(argv.last().unwrap(), "1024");
        assert!(!SEATBELT_PROFILE.contains("/c/plugins"));
        assert_eq!(sandbox(CorePluginPlatform::Mac).unavailable_reason(), None);
        for platform in [CorePluginPlatform::Linux, CorePluginPlatform::Windows] {
            let error = launch_command(platform, request.clone()).unwrap_err().to_string();
            if let Some(reason) = sandbox(platform).unavailable_reason() {
                assert!(reason.contains(&format!("{platform:?}")));
                assert_eq!(error, reason);
            } else {
                assert_eq!(platform, CorePluginPlatform::Linux);
                assert!(error.contains("bundled Linux plugin host"));
            }
        }
    }
}
