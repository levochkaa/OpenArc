//! `openarc` on Windows and Linux: the shell's own executable is the command line and MCP server the Mac app
//! carries as `Contents/Resources/bin/openarc` (`Core/openarc-agent-cli`), over the same socket and the same core
//! (`openarc_agent_cli`). The chat's agent runs it as `openarc mcp` for the browser's tools (docs/chat.md).

use std::{
    io::{BufRead as _, Read as _, Write as _},
    path::{Path, PathBuf},
};

use openarc_agent_cli::{CoreAgentCliCommand, CoreAgentMcpStep};
use serde_json::{Map, Value, json};

#[cfg(unix)]
use std::os::unix::net::UnixStream;
#[cfg(windows)]
use uds_windows::UnixStream;

/// One connection to the browser's socket.
struct Client {
    stream: UnixStream,
    pending: Vec<u8>,
    next_id: u64,
    session: Option<String>,
}

impl Client {
    fn connect(path: &Path) -> Result<Self, String> {
        let stream = UnixStream::connect(path).map_err(|_| {
            "OpenArc isn't reachable. Open it and turn on Settings > Let agents control OpenArc.".to_owned()
        })?;
        let variables = std::env::vars().collect();
        Ok(Self { stream, pending: Vec::new(), next_id: 1, session: openarc_agent_cli::session(variables) })
    }

    fn call(&mut self, method: &str, mut params: Map<String, Value>) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        if !params.contains_key("session")
            && let Some(session) = &self.session
        {
            params.insert("session".into(), json!(session));
        }
        let mut line = serde_json::to_vec(&json!({"id": id, "method": method, "params": params}))
            .map_err(|error| error.to_string())?;
        line.push(b'\n');
        self.stream.write_all(&line).map_err(|_| "OpenArc closed the connection.".to_owned())?;
        let mut chunk = vec![0u8; 65536];
        loop {
            if let Some(newline) = self.pending.iter().position(|byte| *byte == b'\n') {
                let line: Vec<u8> = self.pending.drain(..=newline).collect();
                let response: Value = serde_json::from_slice(&line[..line.len() - 1]).unwrap_or(Value::Null);
                if let Some(error) = response.get("error").and_then(Value::as_str) {
                    return Err(error.to_owned());
                }
                return Ok(response.get("result").cloned().unwrap_or(Value::Null));
            }
            let read = self.stream.read(&mut chunk).map_err(|_| "OpenArc closed the connection.".to_owned())?;
            if read == 0 {
                return Err("OpenArc closed the connection.".to_owned());
            }
            self.pending.extend_from_slice(&chunk[..read]);
        }
    }
}

/// The browser's socket: `OPENARC_AGENT_SOCKET`, else the shell's own.
fn socket_path() -> PathBuf {
    if let Some(path) = std::env::var_os("OPENARC_AGENT_SOCKET").filter(|path| !path.is_empty()) {
        return PathBuf::from(path);
    }
    crate::launch::data_directory().join("agent.sock")
}

/// A path the browser can use: its working folder is not the shell's.
fn absolute_path(path: &str) -> String {
    let expanded = match path.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with(['/', '\\']) => {
            let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).unwrap_or_default();
            format!("{}{rest}", PathBuf::from(home).display())
        }
        _ => path.to_owned(),
    };
    let path = PathBuf::from(&expanded);
    let absolute = if path.is_absolute() { path } else { std::env::current_dir().unwrap_or_default().join(path) };
    absolute.to_string_lossy().into_owned()
}

/// The arguments with their paths made absolute.
fn absolutized(json: &str, keys: &[String]) -> Map<String, Value> {
    let mut arguments = match serde_json::from_str::<Value>(json) {
        Ok(Value::Object(map)) => map,
        _ => Map::new(),
    };
    for key in keys {
        match arguments.get(key) {
            Some(Value::String(path)) => {
                let absolute = absolute_path(path);
                arguments.insert(key.clone(), json!(absolute));
            }
            Some(Value::Array(paths)) => {
                let absolute: Vec<Value> = paths
                    .iter()
                    .map(|path| path.as_str().map_or(path.clone(), |path| json!(absolute_path(path))))
                    .collect();
                arguments.insert(key.clone(), Value::Array(absolute));
            }
            _ => {}
        }
    }
    arguments
}

/// MCP on standard input and output: the core answers each line; the browser's socket stays here.
fn run_mcp() {
    let mut client: Option<Client> = None;
    let stdout = std::io::stdout();
    let send = |line: String| {
        let mut out = stdout.lock();
        let _ = out.write_all(line.as_bytes());
        let _ = out.write_all(b"\n");
        let _ = out.flush();
    };
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        match openarc_agent_cli::mcp_step(line) {
            CoreAgentMcpStep::Ignore => {}
            CoreAgentMcpStep::Reply { line } => send(line),
            CoreAgentMcpStep::Call { id, method, arguments, path_keys, show_diff } => {
                let answer = (|| {
                    if client.is_none() {
                        let mut connection = Client::connect(&socket_path())?;
                        connection.session.get_or_insert_with(|| format!("mcp-{}", std::process::id()));
                        client = Some(connection);
                    }
                    let result =
                        client.as_mut().map(|client| client.call(&method, absolutized(&arguments, &path_keys)));
                    result.unwrap_or_else(|| Err("OpenArc isn't reachable.".into()))
                })();
                match answer {
                    Ok(result) => send(openarc_agent_cli::mcp_tool_reply(id, result.to_string(), show_diff)),
                    Err(message) => {
                        // A lost connection reconnects on the next call.
                        client = None;
                        send(openarc_agent_cli::mcp_tool_error(id, message));
                    }
                }
            }
        }
    }
}

/// Writes the skill entry into every coding agent's folder found, or into `path`.
fn install_skill(path: Option<String>) -> Result<(), String> {
    let home = PathBuf::from(std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).unwrap_or_default());
    let directories: Vec<PathBuf> = match path {
        Some(path) => vec![PathBuf::from(absolute_path(&path))],
        None => {
            let exists = |marker: &str| home.join(marker).exists();
            [
                (".agents", ".agents/skills"),
                (".claude", ".claude/skills"),
                (".codex", ".codex/skills"),
                (".cursor", ".cursor/skills"),
                (".config/opencode", ".config/opencode/skills"),
            ]
            .into_iter()
            .filter(|(marker, _)| exists(marker) && (*marker != ".codex" || !exists(".agents")))
            .map(|(_, skills)| home.join(skills))
            .collect()
        }
    };
    if directories.is_empty() {
        return Err("No coding agent found. Pass --path <skills folder>.".into());
    }
    for directory in directories {
        let folder = directory.join("openarc");
        std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
        let file = folder.join("SKILL.md");
        std::fs::write(&file, openarc_agent_cli::installed_skill()).map_err(|error| error.to_string())?;
        println!("{}", file.display());
    }
    Ok(())
}

/// `openarc computer`: Cua Driver with `arguments`, its exit code; how to install it when it is missing.
fn computer(arguments: &[String]) -> i32 {
    let Some(driver) = openarc_agent_cli::cua_driver::installed() else {
        eprint!("{}", openarc_agent_cli::cua_driver::missing_here());
        return 127;
    };
    let mut command = std::process::Command::new(&driver);
    command.args(arguments);
    #[cfg(unix)]
    let error = {
        use std::os::unix::process::CommandExt;
        command.exec()
    };
    #[cfg(not(unix))]
    let error = match command.status() {
        Ok(status) => return status.code().unwrap_or(1),
        Err(error) => error,
    };
    eprintln!("Cannot run {}: {error}", driver.display());
    127
}

/// Runs `arguments` (the program's own name left out) as the `openarc` command line when they are one: the exit
/// code; `None` when they are not, and the browser starts.
pub fn run(arguments: &[String]) -> Option<i32> {
    let first = arguments.first()?;
    if first.starts_with('-') && !matches!(first.as_str(), "--help" | "-h" | "--json") {
        return None;
    }
    // Native apps are Cua Driver's: a separate app with its own permissions, never reached through the browser socket.
    if first == "computer" {
        return Some(computer(&arguments[1..]));
    }
    let command = openarc_agent_cli::command(arguments.to_vec());
    // A word the command line does not know, such as an address to open, starts the browser.
    if matches!(command, CoreAgentCliCommand::Failure { .. }) && (first.contains(['.', ':', '/', '\\'])) {
        return None;
    }
    let fail = |message: &str| {
        eprintln!("{message}");
        1
    };
    Some(match command {
        CoreAgentCliCommand::Print { text } => {
            println!("{text}");
            0
        }
        CoreAgentCliCommand::InstallSkill { path } => match install_skill(path) {
            Ok(()) => 0,
            Err(message) => fail(&message),
        },
        CoreAgentCliCommand::Mcp => {
            run_mcp();
            0
        }
        CoreAgentCliCommand::Request { method, params, json, show_diff, path_keys } => {
            match Client::connect(&socket_path())
                .and_then(|mut client| client.call(&method, absolutized(&params, &path_keys)))
            {
                Ok(result) => {
                    print!("{}", openarc_agent_cli::output(method, result.to_string(), json, show_diff));
                    0
                }
                Err(message) => fail(&message),
            }
        }
        CoreAgentCliCommand::WriteFile { path, contents } => {
            let path = absolute_path(&path);
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(mut file) => match file.write_all(contents.as_bytes()) {
                    Ok(()) => {
                        println!("{path}");
                        0
                    }
                    Err(error) => fail(&error.to_string()),
                },
                Err(_) => fail(&format!("{path} already exists.")),
            }
        }
        CoreAgentCliCommand::Script { .. } => {
            fail("Installing scripts from the command line needs OpenArc for macOS yet.")
        }
        CoreAgentCliCommand::Failure { message } => fail(&message),
    })
}
