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
        let stream = UnixStream::connect(path).map_err(|_| unreachable_message(seat_has_no_display()))?;
        let variables = std::env::vars().collect();
        Ok(Self { stream, pending: Vec::new(), next_id: 1, session: openarc_agent_cli::session(variables) })
    }

    /// Connects to the browser's socket; where the headless service is installed and the browser does not answer,
    /// starts it first (`openarc service install`, docs/headless.md).
    fn reach() -> Result<Self, String> {
        let path = socket_path();
        match Self::connect(&path) {
            Err(_) if crate::headless::start_installed_service() => Self::connect(&path),
            answer => answer,
        }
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

/// Whether this shell has no display to open a window on (Linux): the browser it could reach is a headless one.
fn seat_has_no_display() -> bool {
    cfg!(target_os = "linux")
        && ["DISPLAY", "WAYLAND_DISPLAY"].iter().all(|name| std::env::var_os(name).is_none_or(|value| value.is_empty()))
}

/// What a command says when no browser answers.
fn unreachable_message(headless: bool) -> String {
    let mut message = "OpenArc isn't reachable. Open it and turn on Settings > Let agents control OpenArc.".to_owned();
    if headless {
        message.push_str(
            "\nThis shell has no display: run `openarc serve --allow-agents`, or keep it running with \
             `openarc service install --allow-agents`.",
        );
    }
    message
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
                        let mut connection = Client::reach()?;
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

const ACCOUNT_HELP: &str = "\
openarc account                        Who is signed in, and whether the profile syncs
openarc account signin <email>         Email a sign-in code to the account's address
openarc account verify <code> [email]  Sign in with the code; the profile joins the account and syncs
openarc account signout

A headless OpenArc (`openarc serve`) signs in this way; one with a window signs in in Settings > Accounts.
The code arrives by email: read it on any device. Add --json for the answer as JSON.";

const LOGINS_HELP: &str = "\
openarc logins [host]                    The saved sign-ins: sites and usernames, never a password
openarc logins add <url> <username>      Keep a sign-in; the password is asked for, or read from standard input
openarc logins remove <url> [username]

`add` and `remove` work in a headless OpenArc (`openarc serve`); one with a window keeps a sign-in from its page.";

/// What `openarc help` adds on Linux, where the program also runs without a display.
const HEADLESS_HELP: &str = "
Without a display (Linux):
  openarc serve --allow-agents     Run OpenArc headless until stopped (`openarc serve --help`)
  openarc service install --allow-agents
                                   Keep it running as a systemd user service (`openarc service help`)
  openarc account                  The OpenArc account: sign in with an emailed code (`openarc account help`)
  openarc logins add <url> <user>  Keep a sign-in for `openarc signin` to fill (`openarc logins help`)";

/// A second of Unix time as `2026-12-19T15:04:05Z`.
fn time_text(seconds: i64) -> String {
    jiff::Timestamp::from_second(seconds).map(|time| time.to_string()).unwrap_or_default()
}

/// What an `account` command prints for the browser's answer.
fn account_text(method: &str, answer: &Value) -> String {
    let text = |key: &str| answer.get(key).and_then(Value::as_str);
    if method == "account.signin" {
        return format!(
            "A sign-in code went to {}. Read it in that mailbox on any device, then run:\n  openarc account verify <code>",
            text("codeSentTo").unwrap_or("that address")
        );
    }
    if answer.get("available").and_then(Value::as_bool) == Some(false) {
        return "This OpenArc has no account server, or keeps its session in memory: it cannot sign in.".into();
    }
    let mut lines = Vec::new();
    if answer.get("signedIn").and_then(Value::as_bool) == Some(true) {
        let sync = match text("sync") {
            Some(sync) => format!("Sync is {sync}."),
            None => "Sync has not started.".into(),
        };
        let last = match answer.get("lastSync").and_then(Value::as_i64) {
            Some(seconds) => format!(" It last reached the server at {}.", time_text(seconds)),
            None => " It has not reached the server since OpenArc started.".into(),
        };
        lines.push(format!("Signed in as {}. {sync}{last}", text("email").unwrap_or("an account without an email")));
    } else {
        lines.push(match text("codeSentTo") {
            Some(email) => format!("Signed out. A code went to {email}: run `openarc account verify <code>`."),
            None => "Signed out. To sign in, run `openarc account signin <email>`.".into(),
        });
    }
    if let Some(error) = text("error") {
        lines.push(error.to_owned());
    }
    lines.join("\n")
}

/// `openarc account …`: the answer's exit code.
fn account(arguments: &[String]) -> i32 {
    let as_json = arguments.iter().any(|argument| argument == "--json");
    let words: Vec<&str> = arguments.iter().map(String::as_str).filter(|argument| *argument != "--json").collect();
    let (method, params) = match words.as_slice() {
        [] | ["status"] => ("account.status", json!({})),
        ["signin", email] => ("account.signin", json!({ "email": email })),
        ["verify", code] => ("account.verify", json!({ "code": code })),
        ["verify", code, email] => ("account.verify", json!({ "code": code, "email": email })),
        ["signout"] => ("account.signout", json!({})),
        ["help" | "--help" | "-h"] => {
            println!("{ACCOUNT_HELP}");
            return 0;
        }
        _ => {
            eprintln!("{ACCOUNT_HELP}");
            return 2;
        }
    };
    let Value::Object(params) = params else { return 2 };
    match Client::reach().and_then(|mut client| client.call(method, params)) {
        Ok(answer) if as_json => {
            println!("{}", serde_json::to_string_pretty(&answer).unwrap_or_default());
            0
        }
        Ok(answer) => {
            println!("{}", account_text(method, &answer));
            0
        }
        Err(message) => {
            eprintln!("{message}");
            1
        }
    }
}

/// A password from standard input: asked for without echo at a terminal, else the first line of what is piped in.
/// Never an argument, which other programs and the shell's history would see.
fn read_password() -> Result<String, String> {
    use std::io::IsTerminal as _;
    let terminal = std::io::stdin().is_terminal();
    let echo = |on: bool| {
        std::process::Command::new("stty").arg(if on { "echo" } else { "-echo" }).status().ok();
    };
    if terminal {
        eprint!("Password: ");
        echo(false);
    }
    let mut line = String::new();
    let read = std::io::stdin().lock().read_line(&mut line);
    if terminal {
        echo(true);
        eprintln!();
    }
    read.map_err(|error| error.to_string())?;
    let password = line.trim_end_matches(['\n', '\r']);
    if password.is_empty() { Err("No password given.".into()) } else { Ok(password.to_owned()) }
}

/// `openarc logins add|remove …`: the answer's exit code.
fn edit_login(arguments: &[String]) -> i32 {
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let request = match words.as_slice() {
        ["add", url, username] => read_password()
            .map(|password| ("logins.add", json!({ "url": url, "username": username, "password": password }))),
        ["remove", url] => Ok(("logins.remove", json!({ "url": url }))),
        ["remove", url, username] => Ok(("logins.remove", json!({ "url": url, "username": username }))),
        _ => {
            eprintln!("{LOGINS_HELP}");
            return 2;
        }
    };
    let answer = request.and_then(|(method, params)| {
        let Value::Object(params) = params else { return Err("Bad arguments.".to_owned()) };
        let answer = Client::reach()?.call(method, params)?;
        let field = |name: &str| {
            answer
                .get(name)
                .or_else(|| answer.pointer(&format!("/removed/{name}")))
                .and_then(Value::as_str)
                .unwrap_or("")
        };
        let verb = if method == "logins.add" { "Kept" } else { "Removed" };
        Ok(format!("{verb} the sign-in {} for {}.", field("username"), field("origin")))
    });
    match answer {
        Ok(text) => {
            println!("{text}");
            0
        }
        Err(message) => {
            eprintln!("{message}");
            1
        }
    }
}

/// Runs `arguments` (the program's own name left out) as the `openarc` command line when they are one: the exit
/// code; `None` when they are not, and the browser starts.
pub fn run(arguments: &[String]) -> Option<i32> {
    let first = arguments.first()?;
    // Headless mode and what only it has (docs/headless.md), before the commands every platform shares.
    match (first.as_str(), arguments.get(1).map(String::as_str)) {
        ("serve" | "--headless", _) => return Some(crate::headless::serve(&arguments[1..])),
        ("service", _) => return Some(crate::headless::service(&arguments[1..])),
        ("account", _) => return Some(account(&arguments[1..])),
        // `--json` leads, as it may before the commands every platform shares.
        ("--json", Some("account")) => {
            let mut rest = arguments[2..].to_vec();
            rest.push("--json".to_owned());
            return Some(account(&rest));
        }
        ("logins", Some("add" | "remove")) => return Some(edit_login(&arguments[1..])),
        ("logins", Some("help" | "--help" | "-h")) => {
            println!("{LOGINS_HELP}");
            return Some(0);
        }
        _ => {}
    }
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
            if cfg!(target_os = "linux") && matches!(first.as_str(), "help" | "--help" | "-h") && arguments.len() == 1 {
                println!("{HEADLESS_HELP}");
            }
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
            match Client::reach().and_then(|mut client| client.call(&method, absolutized(&params, &path_keys))) {
                Ok(result) => {
                    let failed = openarc_agent_cli::ui::run_failed(&method, &result);
                    print!("{}", openarc_agent_cli::output(method, result.to_string(), json, show_diff));
                    i32::from(failed)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_account_reads_as_a_sentence() {
        let signed_in = json!({
            "available": true, "signedIn": true, "email": "ada@example.com", "sync": "on", "lastSync": 1_797_692_645,
        });
        assert_eq!(
            account_text("account.status", &signed_in),
            "Signed in as ada@example.com. Sync is on. It last reached the server at 2026-12-19T15:04:05Z."
        );
        let waiting = json!({ "available": true, "signedIn": false, "codeSentTo": "ada@example.com" });
        assert_eq!(
            account_text("account.status", &waiting),
            "Signed out. A code went to ada@example.com: run `openarc account verify <code>`."
        );
        let refused = json!({ "available": true, "signedIn": false, "error": "Wrong code" });
        assert_eq!(
            account_text("account.signout", &refused),
            "Signed out. To sign in, run `openarc account signin <email>`.\nWrong code"
        );
        assert!(account_text("account.status", &json!({ "available": false })).contains("cannot sign in"));
        assert!(
            account_text("account.signin", &json!({ "codeSentTo": "ada@example.com" }))
                .starts_with("A sign-in code went to ada@example.com.")
        );
    }

    #[test]
    fn a_shell_without_a_display_is_told_how_to_start_one() {
        assert!(!unreachable_message(false).contains("serve"));
        assert!(unreachable_message(true).contains("openarc serve --allow-agents"));
    }
}
