//! `openarc`: drives a running OpenArc from a shell or an AI agent, over a local
//! Unix socket the app opens when Settings > Let agents control OpenArc is on.

use std::io::{BufRead as _, BufReader, Write as _};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, ExitCode};

use openarc_agent_cli::{CoreAgentCliCommand, CoreAgentMcpStep};
use serde_json::{Map, Value, json};

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt as _;
#[cfg(unix)]
use std::os::unix::net::UnixStream;
#[cfg(unix)]
use std::os::unix::process::CommandExt as _;

struct AgentClient {
    reader: BufReader<UnixStream>,
    next_id: u64,
    session: Option<String>,
}

impl AgentClient {
    fn connect(path: &Path, session: Option<String>) -> Result<Self, String> {
        let stream = UnixStream::connect(path).map_err(|_| {
            "OpenArc isn't reachable. Open it and turn on Settings > Let agents control OpenArc.".to_owned()
        })?;
        Ok(Self { reader: BufReader::with_capacity(16 * 1024, stream), next_id: 1, session })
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
        self.reader.get_mut().write_all(&line).map_err(|_| "OpenArc closed the connection.".to_owned())?;
        let mut raw = Vec::new();
        let read = self.reader.read_until(b'\n', &mut raw).map_err(|_| "OpenArc closed the connection.".to_owned())?;
        if read == 0 {
            return Err("OpenArc closed the connection.".to_owned());
        }
        if raw.last() == Some(&b'\n') {
            raw.pop();
        }
        let response: Value = serde_json::from_slice(&raw).unwrap_or(Value::Null);
        if let Some(error) = response.get("error").and_then(Value::as_str) {
            return Err(error.to_owned());
        }
        Ok(response.get("result").cloned().unwrap_or(Value::Null))
    }
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME").filter(|value| !value.is_empty()).map(PathBuf::from).unwrap_or_default()
}

fn socket_path() -> PathBuf {
    if let Some(path) = std::env::var_os("OPENARC_AGENT_SOCKET").filter(|value| !value.is_empty()) {
        return PathBuf::from(path);
    }
    #[cfg(target_os = "macos")]
    {
        home_dir().join("Library/Application Support/OpenArc/agent.sock")
    }
    #[cfg(not(target_os = "macos"))]
    {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home_dir().join(".config"));
        base.join("openarc/agent.sock")
    }
}

fn normalize_path(path: PathBuf) -> String {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other),
        }
    }
    normalized.to_string_lossy().into_owned()
}

fn absolute_path(path: &str) -> String {
    let expanded = if path == "~" {
        home_dir()
    } else if let Some(rest) = path.strip_prefix("~/") {
        home_dir().join(rest)
    } else {
        PathBuf::from(path)
    };
    let joined =
        if expanded.is_absolute() { expanded } else { std::env::current_dir().unwrap_or_default().join(expanded) };
    normalize_path(joined)
}

fn absolutized(json_text: &str, keys: &[String]) -> Map<String, Value> {
    let mut arguments = match serde_json::from_str::<Value>(json_text) {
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
                    .map(|item| item.as_str().map_or_else(|| item.clone(), |path| json!(absolute_path(path))))
                    .collect();
                arguments.insert(key.clone(), Value::Array(absolute));
            }
            _ => {}
        }
    }
    arguments
}

fn install_skill(directory: Option<String>) -> Result<(), String> {
    let home = home_dir();
    let directories: Vec<PathBuf> = match directory {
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

fn is_executable(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else { return false };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn find_bundler(near_script: &str) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(chosen) = std::env::var("OPENARC_ESBUILD")
        && !chosen.is_empty()
    {
        candidates.push(PathBuf::from(chosen));
    }
    if let Ok(path_var) = std::env::var("PATH") {
        for directory in path_var.split(':').filter(|part| !part.is_empty()) {
            candidates.push(Path::new(directory).join("esbuild"));
        }
    }
    candidates.push(PathBuf::from("/opt/homebrew/bin/esbuild"));
    candidates.push(PathBuf::from("/usr/local/bin/esbuild"));
    candidates.push(home_dir().join(".npm-global/bin/esbuild"));
    let mut folder = Path::new(near_script).parent();
    while let Some(dir) = folder {
        if dir.as_os_str().len() <= 1 {
            break;
        }
        candidates.push(dir.join("node_modules/.bin/esbuild"));
        folder = dir.parent();
    }
    candidates.into_iter().find(|candidate| is_executable(candidate))
}

fn prepared_script(path: &str) -> Result<String, String> {
    let path = absolute_path(path);
    let source = std::fs::read_to_string(&path).map_err(|_| format!("Can't read {path}."))?;
    let plan = openarc_agent_cli::customize::script_plan(path.clone(), source.clone());
    if let Some(error) = plan.error {
        return Err(error);
    }
    if !plan.needs_bundling {
        return Ok(openarc_agent_cli::customize::script_source(source, None));
    }
    let Some(bundler) = find_bundler(&path) else {
        return Err(format!(
            "{path} needs bundling (TypeScript or imports), and esbuild isn't installed: brew install esbuild, or npm install -g esbuild."
        ));
    };
    let mut command = Command::new(&bundler);
    command.args(&plan.bundler_arguments);
    if let Some(parent) = Path::new(&path).parent() {
        command.current_dir(parent);
    }
    let output = command.output().map_err(|error| format!("esbuild couldn't build {path}:\n{error}"))?;
    if !output.status.success() {
        let messages = String::from_utf8_lossy(&output.stderr);
        return Err(format!("esbuild couldn't build {path}:\n{messages}"));
    }
    let bundled = String::from_utf8_lossy(&output.stdout).into_owned();
    Ok(openarc_agent_cli::customize::script_source(source, Some(bundled)))
}

fn run_mcp(session: Option<String>) {
    let mcp_session = Some(session.unwrap_or_else(|| format!("mcp-{}", std::process::id())));
    let sock = socket_path();
    let mut client: Option<AgentClient> = None;
    let stdout = std::io::stdout();
    let mut out = std::io::BufWriter::new(stdout.lock());
    let stdin = std::io::stdin();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        match openarc_agent_cli::mcp_step(line) {
            CoreAgentMcpStep::Ignore => {}
            CoreAgentMcpStep::Reply { line } => {
                let _ = writeln!(out, "{line}");
                let _ = out.flush();
            }
            CoreAgentMcpStep::Call { id, method, arguments, path_keys, show_diff } => {
                let answer = (|| {
                    if client.is_none() {
                        client = Some(AgentClient::connect(&sock, mcp_session.clone())?);
                    }
                    client
                        .as_mut()
                        .ok_or_else(|| "OpenArc isn't reachable.".to_owned())?
                        .call(&method, absolutized(&arguments, &path_keys))
                })();
                let reply = match answer {
                    Ok(result) => openarc_agent_cli::mcp_tool_reply(id, result.to_string(), show_diff),
                    Err(message) => {
                        client = None;
                        openarc_agent_cli::mcp_tool_error(id, message)
                    }
                };
                let _ = writeln!(out, "{reply}");
                let _ = out.flush();
            }
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();

    if args.first().map(String::as_str) == Some("computer") {
        let Some(driver) = openarc_agent_cli::cua_driver::installed() else {
            eprint!("{}", openarc_agent_cli::cua_driver::missing_here());
            return ExitCode::from(127);
        };
        let mut command = Command::new(&driver);
        command.args(&args[1..]);
        #[cfg(unix)]
        {
            let _ = command.exec();
        }
        #[cfg(not(unix))]
        {
            if let Ok(status) = command.status() {
                return ExitCode::from(status.code().unwrap_or(1) as u8);
            }
        }
        eprintln!("Cannot run {}.", driver.display());
        return ExitCode::from(127);
    }

    let session = openarc_agent_cli::session(std::env::vars().collect());
    match openarc_agent_cli::command(args) {
        CoreAgentCliCommand::Print { text } => {
            println!("{text}");
            ExitCode::SUCCESS
        }
        CoreAgentCliCommand::InstallSkill { path } => match install_skill(path) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("{error}");
                ExitCode::FAILURE
            }
        },
        CoreAgentCliCommand::Mcp => {
            run_mcp(session);
            ExitCode::SUCCESS
        }
        CoreAgentCliCommand::Request { method, params, json, show_diff, path_keys } => {
            let sock = socket_path();
            match AgentClient::connect(&sock, session)
                .and_then(|mut client| client.call(&method, absolutized(&params, &path_keys)))
            {
                Ok(result) => {
                    let failed = openarc_agent_cli::ui::run_failed(&method, &result);
                    print!("{}", openarc_agent_cli::output(method, result.to_string(), json, show_diff));
                    if failed { ExitCode::FAILURE } else { ExitCode::SUCCESS }
                }
                Err(error) => {
                    eprintln!("{error}");
                    ExitCode::FAILURE
                }
            }
        }
        CoreAgentCliCommand::WriteFile { path, contents } => {
            let path = absolute_path(&path);
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(mut file) => match file.write_all(contents.as_bytes()) {
                    Ok(()) => {
                        println!("{path}");
                        ExitCode::SUCCESS
                    }
                    Err(error) => {
                        eprintln!("{error}");
                        ExitCode::FAILURE
                    }
                },
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    eprintln!("{path} already exists.");
                    ExitCode::FAILURE
                }
                Err(error) => {
                    eprintln!("{error}");
                    ExitCode::FAILURE
                }
            }
        }
        CoreAgentCliCommand::Script { install, path, name, url, json } => {
            let method = if install { "scripts.install" } else { "scripts.test" };
            let prepared = match prepared_script(&path) {
                Ok(source) => source,
                Err(error) => {
                    eprintln!("{error}");
                    return ExitCode::FAILURE;
                }
            };
            let mut params = Map::new();
            params.insert("source".into(), prepared.into());
            if let Some(name) = name {
                params.insert("name".into(), name.into());
            }
            if let Some(url) = url {
                params.insert("url".into(), url.into());
            }
            let sock = socket_path();
            match AgentClient::connect(&sock, session).and_then(|mut client| client.call(method, params)) {
                Ok(result) => {
                    print!("{}", openarc_agent_cli::output(method.to_owned(), result.to_string(), json, false));
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("{error}");
                    ExitCode::FAILURE
                }
            }
        }
        CoreAgentCliCommand::Failure { message } => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
