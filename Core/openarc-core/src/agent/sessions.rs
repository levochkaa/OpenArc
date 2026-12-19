//! The agent protocol's bookkeeping that no engine or window touches: requests and answers as lines of JSON, each
//! agent conversation's own tabs, and whom the person let in. The platform runs the requests against its windows.

use std::collections::{HashMap, HashSet};

use serde_json::{Map, Value};

/// An agent's tabs close after this long without a command from it, in seconds, unless the person is looking at one.
pub const IDLE_TAB_LIFETIME: f64 = 15. * 60.;

/// One request line: its id, to answer with, its method and its parameters.
#[derive(Clone, Debug, PartialEq)]
pub struct AgentRequest {
    pub id: Option<Value>,
    pub method: String,
    pub params: Map<String, Value>,
}

/// Reads one line of the socket protocol, `{"id":1,"method":"snapshot","params":{…}}`.
pub fn parse_request(line: &str) -> Result<AgentRequest, String> {
    let invalid = || "That request is not valid JSON.".to_owned();
    let Ok(Value::Object(mut request)) = serde_json::from_str::<Value>(line) else { return Err(invalid()) };
    let Some(Value::String(method)) = request.remove("method") else { return Err(invalid()) };
    let params = match request.remove("params") {
        Some(Value::Object(params)) => params,
        _ => Map::new(),
    };
    Ok(AgentRequest { id: request.remove("id"), method, params })
}

/// The answer line to a request with `id`: `{"id":1,"result":…}` or `{"id":1,"error":"…"}`.
pub fn encode_response(id: Option<&Value>, answer: Result<Value, String>) -> String {
    let mut response = Map::new();
    if let Some(id) = id {
        response.insert("id".into(), id.clone());
    }
    match answer {
        Ok(result) => response.insert("result".into(), result),
        Err(error) => response.insert("error".into(), error.into()),
    };
    Value::Object(response).to_string()
}

/// The conversation a request belongs to (`session`, from the agent's environment), when it names one.
pub fn session_name(params: &Map<String, Value>) -> Option<String> {
    params.get("session").and_then(Value::as_str).filter(|name| !name.is_empty()).map(str::to_owned)
}

/// The tabs of one agent conversation: the ones it opened, which it may close and which close by themselves when it
/// goes quiet, and the one its commands go to.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgentSession {
    pub owned: Vec<String>,
    pub current: Option<String>,
    /// Seconds on the caller's clock.
    pub last_used: f64,
}

/// Every conversation's tabs, by session name.
#[derive(Clone, Debug, Default)]
pub struct AgentSessions {
    sessions: HashMap<String, AgentSession>,
}

impl AgentSessions {
    pub fn get(&self, session: &str) -> Option<&AgentSession> {
        self.sessions.get(session)
    }

    /// Notes that `session` is active at `now`, and forgets the sessions that went quiet: the tabs they opened come
    /// back, for the platform to close unless the person is looking at one.
    pub fn touch(&mut self, session: Option<&str>, now: f64) -> Vec<String> {
        if let Some(session) = session {
            self.sessions.entry(session.to_owned()).or_default().last_used = now;
        }
        let quiet: Vec<String> = self
            .sessions
            .iter()
            .filter(|(_, state)| now - state.last_used > IDLE_TAB_LIFETIME)
            .map(|(name, _)| name.clone())
            .collect();
        quiet.into_iter().filter_map(|name| self.sessions.remove(&name)).flat_map(|state| state.owned).collect()
    }

    /// Makes `tab` the session's tab; one it `opened` is also its to close.
    pub fn adopt(&mut self, tab: &str, session: &str, opened: bool) {
        let state = self.sessions.entry(session.to_owned()).or_default();
        if opened && !state.owned.iter().any(|owned| owned == tab) {
            state.owned.push(tab.to_owned());
        }
        state.current = Some(tab.to_owned());
    }

    /// A link opened another tab. Further actions still address its opener.
    pub fn adopt_child(&mut self, tab: &str, session: &str) {
        if let Some(state) = self.sessions.get_mut(session)
            && !state.owned.iter().any(|owned| owned == tab)
        {
            state.owned.push(tab.to_owned());
        }
    }

    /// The session that opened `tab`, or that a tab it opened gave it to.
    pub fn owner(&self, tab: &str) -> Option<&str> {
        self.sessions.iter().find(|(_, state)| state.owned.iter().any(|owned| owned == tab)).map(|(name, _)| name.as_str())
    }

    /// Forgets a tab the session closed; its latest other tab that still `exists` becomes its current one.
    pub fn release(&mut self, tab: &str, session: &str, exists: impl Fn(&str) -> bool) {
        let Some(state) = self.sessions.get_mut(session) else { return };
        state.owned.retain(|owned| owned != tab);
        if state.current.as_deref() == Some(tab) {
            state.current = state.owned.iter().rev().find(|owned| exists(owned)).cloned();
        }
    }

    /// Forgets a tab that closed some other way.
    pub fn forget(&mut self, tab: &str) {
        for state in self.sessions.values_mut() {
            state.owned.retain(|owned| owned != tab);
            if state.current.as_deref() == Some(tab) {
                state.current = None;
            }
        }
    }

    pub fn owns(&self, session: &str, tab: &str) -> bool {
        self.sessions.get(session).is_some_and(|state| state.owned.iter().any(|owned| owned == tab))
    }

    /// Whether any conversation opened `tab`.
    pub fn is_agent_tab(&self, tab: &str) -> bool {
        self.sessions.values().any(|state| state.owned.iter().any(|owned| owned == tab))
    }

    /// The tabs agents opened.
    pub fn owned_tabs(&self) -> HashSet<String> {
        self.sessions.values().flat_map(|state| state.owned.iter().cloned()).collect()
    }
}

/// Seconds between 1970 and 2001, the reference date `JSONEncoder` writes dates from.
const REFERENCE_DATE: f64 = 978_307_200.;

/// What an approval is remembered by: the agent and its app's bundle id, else its program.
pub fn approval_key(agent: Option<&str>, place: Option<&str>) -> String {
    format!("{}@{}", agent.unwrap_or("-"), place.unwrap_or("?"))
}

/// Whether the stored approvals (`browser.settings.agentApprovals`, `[BrowserAgentApproval]` as JSON) hold `key`.
pub fn approvals_contain(stored: Option<&[u8]>, key: &str) -> bool {
    approvals(stored).iter().any(|approval| approval.get("key").and_then(Value::as_str) == Some(key))
}

/// The stored approvals with `key` allowed for good at `unix_now`, replacing an earlier answer for it.
pub fn approvals_adding(
    stored: Option<&[u8]>,
    key: &str,
    title: &str,
    app_path: Option<&str>,
    unix_now: f64,
) -> Vec<u8> {
    let mut list = approvals(stored);
    list.retain(|approval| approval.get("key").and_then(Value::as_str) != Some(key));
    let mut approval = Map::new();
    approval.insert("key".into(), key.into());
    approval.insert("title".into(), title.into());
    if let Some(path) = app_path {
        approval.insert("appPath".into(), path.into());
    }
    approval.insert("date".into(), (unix_now - REFERENCE_DATE).into());
    list.push(approval);
    serde_json::to_vec(&list).unwrap_or_default()
}

fn approvals(stored: Option<&[u8]>) -> Vec<Map<String, Value>> {
    stored.and_then(|data| serde_json::from_slice(data).ok()).unwrap_or_default()
}

/// Who the person reads as acting: "Claude Code in Terminal", the agent alone when its app is named after it, the app,
/// the program's file name, or `unknown`. `in_app` words an agent in an app.
pub fn caller_title(
    agent: Option<&str>,
    app_name: Option<&str>,
    program: Option<&str>,
    unknown: &str,
    in_app: impl Fn(&str, &str) -> String,
) -> String {
    match (agent, app_name) {
        (Some(agent), Some(app)) if !app.to_lowercase().contains(&agent.to_lowercase()) => in_app(agent, app),
        (Some(agent), _) => agent.to_owned(),
        (None, Some(app)) => app.to_owned(),
        (None, None) => program.map_or_else(|| unknown.to_owned(), |path| super::caller::program_name(path).into()),
    }
}

/// The name an app bundle shows under, from its path: `/Applications/Utilities/Terminal.app` is Terminal.
pub fn app_name(app_path: &str) -> String {
    let file = app_path.trim_end_matches('/').rsplit('/').next().unwrap_or(app_path);
    file.strip_suffix(".app").unwrap_or(file).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_line_reads_with_its_id_and_params() {
        let request = parse_request(r#"{"id":3,"method":"snapshot","params":{"interactive":true}}"#).unwrap();
        assert_eq!(request.id, Some(Value::from(3)));
        assert_eq!(request.method, "snapshot");
        assert_eq!(request.params.get("interactive"), Some(&Value::Bool(true)));
        assert_eq!(parse_request(r#"{"id":1,"method":"tabs"}"#).unwrap().params, Map::new());
        assert_eq!(parse_request("nope").unwrap_err(), "That request is not valid JSON.");
        assert!(parse_request(r#"{"id":1}"#).is_err());
    }

    #[test]
    fn an_answer_carries_the_requests_id() {
        assert_eq!(encode_response(Some(&Value::from(1)), Ok(Value::from("a/b"))), r#"{"id":1,"result":"a/b"}"#);
        assert_eq!(encode_response(None, Err("No tab.".into())), r#"{"error":"No tab."}"#);
    }

    #[test]
    fn a_sessions_tabs_follow_what_it_opens_and_closes() {
        let mut sessions = AgentSessions::default();
        assert!(sessions.touch(Some("a"), 0.).is_empty());
        sessions.adopt("t1", "a", true);
        sessions.adopt("t2", "a", true);
        sessions.adopt("p", "a", false);
        let state = sessions.get("a").unwrap();
        assert_eq!(state.owned, ["t1", "t2"]);
        assert_eq!(state.current.as_deref(), Some("p"));
        assert!(sessions.owns("a", "t1") && !sessions.owns("a", "p") && sessions.is_agent_tab("t2"));
        sessions.adopt("t2", "a", false);
        sessions.release("t2", "a", |_| true);
        assert_eq!(sessions.get("a").unwrap().current.as_deref(), Some("t1"));
        sessions.release("t1", "a", |_| true);
        assert_eq!(sessions.get("a").unwrap().current, None);
    }

    #[test]
    fn a_quiet_session_gives_back_its_tabs() {
        let mut sessions = AgentSessions::default();
        sessions.touch(Some("a"), 0.);
        sessions.adopt("t1", "a", true);
        sessions.touch(Some("b"), 100.);
        assert!(sessions.touch(None, IDLE_TAB_LIFETIME).is_empty());
        assert_eq!(sessions.touch(None, IDLE_TAB_LIFETIME + 1.), ["t1"]);
        assert!(sessions.get("a").is_none());
        assert!(sessions.get("b").is_some());
    }

    #[test]
    fn approvals_read_and_write_as_the_mac_app_keeps_them() {
        let stored = br#"[{"key":"Codex@com.apple.Terminal","title":"Codex in Terminal","date":786000000}]"#;
        assert!(approvals_contain(Some(stored), "Codex@com.apple.Terminal"));
        assert!(!approvals_contain(Some(stored), "Claude Code@com.apple.Terminal"));
        assert!(!approvals_contain(None, "x"));
        let added = approvals_adding(Some(stored), "Codex@com.apple.Terminal", "Codex", None, REFERENCE_DATE + 5.);
        let list: Vec<Map<String, Value>> = serde_json::from_slice(&added).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0]["title"], "Codex");
        assert_eq!(list[0]["date"], 5.);
        assert_eq!(approval_key(Some("Codex"), Some("com.apple.Terminal")), "Codex@com.apple.Terminal");
        assert_eq!(approval_key(None, None), "-@?");
    }

    #[test]
    fn a_caller_is_named_by_its_agent_and_app() {
        let in_app = |agent: &str, app: &str| format!("{agent} in {app}");
        assert_eq!(
            caller_title(Some("Claude Code"), Some("Terminal"), None, "A program", in_app),
            "Claude Code in Terminal"
        );
        assert_eq!(caller_title(Some("Codex"), Some("Codex"), None, "A program", in_app), "Codex");
        assert_eq!(caller_title(None, Some("T3 Code"), None, "A program", in_app), "T3 Code");
        assert_eq!(caller_title(None, None, Some("/usr/bin/python3"), "A program", in_app), "python3");
        assert_eq!(
            caller_title(None, None, Some("C:\\Windows\\System32\\OpenSSH\\sshd.exe"), "A program", in_app),
            "sshd"
        );
        assert_eq!(caller_title(None, None, None, "A program", in_app), "A program");
        assert_eq!(app_name("/System/Applications/Utilities/Terminal.app"), "Terminal");
    }
}
