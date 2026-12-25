//! The `openarc` command-line tool and its MCP server: what the arguments ask the browser for, how answers print,
//! and the MCP tool catalog and replies. The platform keeps the socket, the files it writes and making paths
//! absolute (`path` and `files` arrive as typed, named in `path_keys`). Output reads as the Swift tool printed it:
//! `JSONSerialization`'s pretty, sorted JSON, and Foundation's descriptions of numbers and nulls.

pub mod cua_driver;
pub mod customize;
pub mod ui;

use openarc_foundation_json as foundation_json;
use serde_json::{Map, Value};

uniffi::setup_scaffolding!("openarc_agent_cli");

const USAGE: &str = include_str!("agent_cli/usage.txt");
const SKILL_GUIDE: &str = include_str!("agent_cli/skill.md");
const INSTALLED_SKILL: &str = include_str!("agent_cli/installed_skill.md");
const TOOLS: &str = include_str!("agent_cli/tools.json");

/// What a command line asks for.
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum CoreAgentCliCommand {
    /// Print this text and stop.
    Print { text: String },
    /// Write the skill entry into the coding agents' folders, or into `path`.
    InstallSkill { path: Option<String> },
    /// Serve MCP on standard input and output.
    Mcp,
    /// Send a request to the browser. `params` is a JSON object; `path_keys` name its values the platform makes
    /// absolute.
    Request { method: String, params: String, json: bool, show_diff: bool, path_keys: Vec<String> },
    /// Write a new file at `path` (made absolute by the platform), refusing to replace one.
    WriteFile { path: String, contents: String },
    /// Read the script at `path`, bundle it when `core_agent_cli_script_plan` says so, then send it to
    /// `scripts.install` (`install`) or `scripts.test` with `name` and `url`.
    Script { install: bool, path: String, name: Option<String>, url: Option<String>, json: bool },
    /// Print the message to standard error and fail.
    Failure { message: String },
}

/// One MCP line's handling.
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum CoreAgentMcpStep {
    /// A notification or a line that is not a request: no answer.
    Ignore,
    /// Write this line.
    Reply { line: String },
    /// Call the browser, then answer with `core_agent_mcp_tool_reply` or `core_agent_mcp_tool_error`.
    Call { id: String, method: String, arguments: String, path_keys: Vec<String>, show_diff: bool },
}

/// The entry the skill installer writes into each coding agent's skills.
#[uniffi::export(name = "core_agent_cli_installed_skill")]
pub fn installed_skill() -> String {
    INSTALLED_SKILL.to_owned()
}

// MARK: - Numbers as Swift reads them

/// `Double(text)`: an optional sign, then decimal digits with an optional fraction and exponent, a hex float, or
/// `inf`, `infinity` and `nan` in any case. No spaces or underscores.
fn swift_double(text: &str) -> Option<f64> {
    let (negative, body) = match text.as_bytes().first() {
        Some(b'+') => (false, &text[1..]),
        Some(b'-') => (true, &text[1..]),
        _ => (false, text),
    };
    let lower = body.to_ascii_lowercase();
    let value = if lower == "inf" || lower == "infinity" {
        f64::INFINITY
    } else if lower == "nan" {
        f64::NAN
    } else if let Some(hex) = lower.strip_prefix("0x") {
        hex_double(hex)?
    } else {
        let bytes = body.as_bytes();
        let mut index = 0;
        let digits = |index: &mut usize| {
            let start = *index;
            while bytes.get(*index).is_some_and(u8::is_ascii_digit) {
                *index += 1;
            }
            *index - start
        };
        let mut count = digits(&mut index);
        if bytes.get(index) == Some(&b'.') {
            index += 1;
            count += digits(&mut index);
        }
        if count == 0 {
            return None;
        }
        if matches!(bytes.get(index), Some(b'e' | b'E')) {
            index += 1;
            if matches!(bytes.get(index), Some(b'+' | b'-')) {
                index += 1;
            }
            if digits(&mut index) == 0 {
                return None;
            }
        }
        if index != bytes.len() {
            return None;
        }
        body.parse::<f64>().ok()?
    };
    Some(if negative { -value } else { value })
}

/// A hex float after `0x`: hex digits with an optional fraction, then an optional binary exponent.
fn hex_double(text: &str) -> Option<f64> {
    let (mantissa, exponent) = match text.split_once('p') {
        Some((mantissa, exponent)) => {
            let valid = exponent.trim_start_matches(['+', '-']);
            if valid.is_empty() || !valid.bytes().all(|byte| byte.is_ascii_digit()) || exponent.len() - valid.len() > 1
            {
                return None;
            }
            (mantissa, exponent.parse::<i32>().unwrap_or(if exponent.starts_with('-') { i32::MIN } else { i32::MAX }))
        }
        None => (text, 0),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    if whole.is_empty() && fraction.is_empty() {
        return None;
    }
    let mut value = 0f64;
    for digit in whole.chars() {
        value = value * 16.0 + f64::from(digit.to_digit(16)?);
    }
    let mut scale = 1.0 / 16.0;
    for digit in fraction.chars() {
        value += f64::from(digit.to_digit(16)?) * scale;
        scale /= 16.0;
    }
    Some(value * 2f64.powi(exponent))
}

/// `Int(text)`: an optional sign, then decimal digits that fit.
fn swift_int(text: &str) -> Option<i64> {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse::<i64>().ok()
}

fn number(value: f64, argument: &str) -> Result<Value, String> {
    serde_json::Number::from_f64(value).map(Value::Number).ok_or_else(|| format!("{argument} is not a finite number."))
}

// MARK: - Command line

/// What the command line asks for. `arguments` leaves out the tool's own name.
#[uniffi::export(name = "core_agent_cli_command")]
pub fn command(arguments: Vec<String>) -> CoreAgentCliCommand {
    // `openarc --json scripts list` as well as `openarc scripts list --json`.
    if let Some(index) = arguments.iter().position(|argument| !argument.starts_with('-'))
        && ["scripts", "themes", "plugins", "ui", "settings", "chat"].contains(&arguments[index].as_str())
    {
        let mut rest = arguments.clone();
        return match rest.remove(index).as_str() {
            "scripts" => customize::scripts(&rest),
            "themes" => customize::themes(&rest),
            "plugins" => customize::plugins(&rest),
            area => ui::command(area, &rest),
        };
    }
    match arguments.first().map(String::as_str) {
        None | Some("--help" | "-h" | "help") => CoreAgentCliCommand::Print { text: USAGE.to_owned() },
        Some("skill") => {
            if arguments.get(1).map(String::as_str) == Some("install") {
                let path = arguments
                    .iter()
                    .position(|argument| argument == "--path")
                    .and_then(|index| arguments.get(index + 1));
                CoreAgentCliCommand::InstallSkill { path: path.cloned() }
            } else {
                CoreAgentCliCommand::Print { text: SKILL_GUIDE.to_owned() }
            }
        }
        Some("mcp") => CoreAgentCliCommand::Mcp,
        Some("batch") => {
            let mut script = String::new();
            if let Err(error) = std::io::Read::read_to_string(&mut std::io::stdin(), &mut script) {
                return CoreAgentCliCommand::Failure { message: format!("Can't read the commands: {error}") };
            }
            let json = arguments.iter().any(|argument| argument == "--json");
            let keep_going = arguments.iter().any(|argument| argument == "--keep-going");
            match batch(&script.lines().collect::<Vec<_>>(), keep_going) {
                Ok(params) => CoreAgentCliCommand::Request {
                    method: "batch".into(),
                    params: Value::Object(params).to_string(),
                    json,
                    show_diff: false,
                    path_keys: Vec::new(),
                },
                Err(message) => CoreAgentCliCommand::Failure { message },
            }
        }
        Some(_) => match parse(&arguments) {
            Ok((method, mut params, json)) => {
                if method == "repl" && params.get("code").and_then(Value::as_str) == Some("-") {
                    use std::io::Read;
                    let mut code = String::new();
                    if let Err(error) = std::io::stdin().take(128 * 1024 + 1).read_to_string(&mut code) {
                        return CoreAgentCliCommand::Failure { message: format!("Can't read JavaScript: {error}") };
                    }
                    params.insert("code".into(), code.into());
                }
                let show_diff = params.get("showDiff") == Some(&Value::Bool(true));
                let path_keys = ["path", "files"]
                    .iter()
                    .filter(|key| params.contains_key(**key))
                    .map(|key| (*key).to_owned())
                    .collect();
                CoreAgentCliCommand::Request {
                    method,
                    params: Value::Object(params).to_string(),
                    json,
                    show_diff,
                    path_keys,
                }
            }
            Err(message) => CoreAgentCliCommand::Failure { message },
        },
    }
}

fn parse(arguments: &[String]) -> Result<(String, Map<String, Value>, bool), String> {
    // Reached from a batch; the command line takes them apart before.
    if let Some((area, rest)) = arguments.split_first()
        && ["ui", "settings", "chat"].contains(&area.as_str())
    {
        return ui::parse(area, rest);
    }
    let mut rest: Vec<&str> = Vec::new();
    let mut params = Map::new();
    let mut json = false;
    let mut flags: Vec<&str> = Vec::new();
    let mut index = 0;
    while index < arguments.len() {
        let argument = arguments[index].as_str();
        match argument {
            "--json" => json = true,
            "--tab" => {
                index += 1;
                let value = arguments.get(index).ok_or("--tab needs an id.")?;
                params.insert("tab".into(), value.as_str().into());
            }
            "--ms" | "--text" => {
                index += 1;
                let value = arguments.get(index).ok_or_else(|| format!("{argument} needs a value."))?;
                if argument == "--text" {
                    params.insert("text".into(), value.as_str().into());
                } else {
                    params.insert("ms".into(), number(swift_double(value).unwrap_or(0.0), argument)?);
                }
            }
            "--annotate" | "--background" | "--close" | "--diff" | "--full" | "--landscape" | "--lean" | "--links"
            | "--mobile" | "--reset" | "-i" => flags.push(argument),
            "--no-changes" => {
                params.insert("changes".into(), false.into());
            }
            "--color" | "--element" | "--format" | "--from" | "--icon" | "--limit" | "--profile" | "--quality"
            | "--title" => {
                index += 1;
                let value = arguments.get(index).ok_or_else(|| format!("{argument} needs a value."))?;
                match argument {
                    "--limit" => {
                        params.insert("limit".into(), swift_int(value).unwrap_or(20).into());
                    }
                    "--quality" => {
                        let quality = swift_int(value).ok_or("--quality needs a number from 1 to 100.")?;
                        if !(1..=100).contains(&quality) {
                            return Err("--quality needs a number from 1 to 100.".into());
                        }
                        params.insert("quality".into(), quality.into());
                    }
                    "--format" => {
                        let lower = value.to_ascii_lowercase();
                        let normalized = match lower.as_str() {
                            "jpg" | "jpeg" => "jpeg",
                            "png" => "png",
                            "webp" => "webp",
                            _ => return Err("--format takes webp, png or jpeg.".into()),
                        };
                        params.insert("format".into(), normalized.into());
                    }
                    "--element" => {
                        params.insert(
                            if value.starts_with('@') { "ref" } else { "selector" }.into(),
                            value.as_str().into(),
                        );
                    }
                    _ => {
                        params.insert(argument[2..].to_owned(), value.as_str().into());
                    }
                }
            }
            _ => rest.push(argument),
        }
        index += 1;
    }
    let Some((&method, args)) = rest.split_first() else { return Err(USAGE.to_owned()) };
    let flag = |name: &str| flags.contains(&name);
    let require = |count: usize| {
        if args.len() >= count { Ok(()) } else { Err(format!("Missing arguments for {method}.\n\n{USAGE}")) }
    };
    let target = |params: &mut Map<String, Value>, value: &str| {
        params.insert(if value.starts_with('@') { "ref" } else { "selector" }.into(), value.into());
    };
    let joined = |from: usize| args[from..].join(" ");
    let strings = |from: usize| Value::from(args[from..].iter().map(|text| (*text).to_owned()).collect::<Vec<_>>());
    match method {
        "navigate" | "open" => {
            require(1)?;
            params.insert("url".into(), args[0].into());
            if flag("--background") {
                params.insert("background".into(), true.into());
            }
            if flag("--lean") {
                params.insert("lean".into(), true.into());
            }
        }
        "mouse" => {
            let (action, values) = args.split_first().ok_or("mouse needs an action and coordinates.")?;
            let names: &[&str] = match *action {
                "move" | "click" | "double" => &["x", "y"],
                "drag" => &["x", "y", "toX", "toY"],
                "scroll" if values.len() == 4 => &["x", "y", "dy", "dx"],
                "scroll" => &["x", "y", "dy"],
                _ => return Err("Use mouse move, click, double, drag or scroll.".into()),
            };
            if names.len() != values.len() {
                return Err(format!("Expected mouse {action} {}.", names.join(" ")));
            }
            params.insert("action".into(), (*action).into());
            for (&name, value) in names.iter().zip(values) {
                params.insert(name.into(), number(swift_double(value).ok_or("Expected a number.")?, name)?);
            }
        }
        "select" | "use" => {
            require(1)?;
            params.insert("tab".into(), args[0].into());
        }
        "close" | "pin" | "handoff" => {
            if let Some(tab) = args.first() {
                params.insert("tab".into(), (*tab).into());
            }
        }
        "find" => {
            require(1)?;
            params.insert("query".into(), joined(0).into());
            params.insert("interactive".into(), flag("-i").into());
        }
        "form" => {
            if let Some(scope) = args.first() {
                target(&mut params, scope);
            }
        }
        "snapshot" => {
            params.insert("interactive".into(), flag("-i").into());
            if let Some(scope) = args.first() {
                target(&mut params, scope);
            }
            if flag("--diff") {
                params.insert("showDiff".into(), true.into());
            }
            if flag("--full") {
                params.insert("full".into(), true.into());
            }
        }
        "read" if args.first().is_some_and(|first| first.starts_with("http://") || first.starts_with("https://")) => {
            params.insert("urls".into(), strings(0));
            read_flags(&mut params, &flags);
        }
        "read" => {
            if let Some(selector) = args.first() {
                params.insert("selector".into(), (*selector).into());
            }
            read_flags(&mut params, &flags);
        }
        "wait" => {
            if let Some(selector) = args.first() {
                params.insert("selector".into(), (*selector).into());
            }
        }
        "screenshot" => {
            if let Some(path) = args.first() {
                params.insert("path".into(), (*path).into());
            }
            params.insert("fullPage".into(), flag("--full").into());
            params.insert("annotate".into(), flag("--annotate").into());
        }
        "pdf" => {
            if let Some(path) = args.first() {
                params.insert("path".into(), (*path).into());
            }
            params.insert("landscape".into(), flag("--landscape").into());
        }
        "viewport" => {
            if flag("--reset") {
                params.insert("reset".into(), true.into());
            } else {
                require(2)?;
                let (Some(width), Some(height)) = (swift_double(args[0]), swift_double(args[1])) else {
                    return Err("viewport takes a width and a height in points.".into());
                };
                params.insert("width".into(), number(width, "The width")?);
                params.insert("height".into(), number(height, "The height")?);
                params.insert("mobile".into(), flag("--mobile").into());
            }
        }
        "check" | "dblclick" | "hover" | "uncheck" | "click" => {
            require(1)?;
            target(&mut params, args[0]);
        }
        "choose" => {
            require(2)?;
            target(&mut params, args[0]);
            params.insert("values".into(), strings(1));
        }
        "upload" => {
            require(2)?;
            target(&mut params, args[0]);
            params.insert("files".into(), strings(1));
        }
        "history" | "notes" => {
            if !args.is_empty() {
                params.insert("query".into(), joined(0).into());
            }
        }
        "note" | "command" => {
            require(1)?;
            params.insert("id".into(), args[0].into());
        }
        "download" => {
            require(1)?;
            params.insert("url".into(), args[0].into());
            if let Some(path) = args.get(1) {
                params.insert("path".into(), (*path).into());
            }
        }
        "repl" if flag("--reset") && args.is_empty() => {
            params.insert("reset".into(), true.into());
        }
        "repl" => {
            if args.is_empty() || flag("--reset") {
                return Err("Use openarc repl '<javascript>' or openarc repl --reset.".into());
            }
            params.insert("code".into(), joined(0).into());
        }
        "eval" => {
            require(1)?;
            params.insert("script".into(), joined(0).into());
        }
        "fill" => {
            require(2)?;
            target(&mut params, args[0]);
            params.insert("text".into(), joined(1).into());
        }
        "type" => {
            require(1)?;
            params.insert("text".into(), joined(0).into());
        }
        "press" => {
            require(1)?;
            params.insert("key".into(), args[0].into());
        }
        "scroll" => {
            if let Some(amount) = args.first().and_then(|text| swift_double(text)) {
                params.insert("dy".into(), number(amount, "The amount")?);
            }
        }
        "logins" => {
            if let Some(host) = args.first() {
                params.insert("host".into(), (*host).into());
            }
        }
        "signin" => {
            if let Some(username) = args.first() {
                params.insert("username".into(), (*username).into());
            }
        }
        "bookmarks" => {
            if let Some(query) = args.first() {
                params.insert("query".into(), (*query).into());
            }
        }
        "space" => {
            require(2)?;
            if args[0] == "new" {
                if !params.contains_key("title") {
                    params.insert("title".into(), joined(1).into());
                }
                return Ok(("space.new".into(), params, json));
            }
            params.insert("space".into(), joined(1).into());
            let method = if args[0] == "set" { "space.update" } else { "space.select" };
            return Ok((method.into(), params, json));
        }
        "dialog" => {
            let answer = args.first().copied().unwrap_or_default();
            if !["accept", "dismiss"].contains(&answer) {
                return Err("dialog takes accept [text] or dismiss.".into());
            }
            params.insert("accept".into(), (answer == "accept").into());
            if args.len() > 1 {
                params.insert("text".into(), joined(1).into());
            }
        }
        "split" => {
            require(1)?;
            params.insert("url".into(), args[0].into());
        }
        "commandbar" => {
            if flag("--close") {
                params.insert("close".into(), true.into());
            } else {
                params.insert("query".into(), joined(0).into());
            }
        }
        _ => {}
    }
    Ok((method.to_owned(), params, json))
}

// MARK: - Sessions

/// Environment variables that name an agent's conversation, first match wins: `OPENARC_SESSION` set by hand, then
/// the coding agents' own.
const SESSION_VARIABLES: [&str; 5] =
    ["OPENARC_SESSION", "CLAUDE_CODE_SESSION_ID", "CODEX_THREAD_ID", "T3CODE_THREAD_ID", "CURSOR_TRACE_ID"];

/// The session a command belongs to, from the environment: an agent's commands share their tabs, and the person's
/// tab is left alone unless the agent takes it with `here`. `None` from a plain shell, which drives the shown tab.
#[uniffi::export(name = "core_agent_cli_session")]
pub fn session(variables: std::collections::HashMap<String, String>) -> Option<String> {
    SESSION_VARIABLES
        .iter()
        .find_map(|name| variables.get(*name).map(|value| value.trim()).filter(|value| !value.is_empty()))
        .map(str::to_owned)
}

// MARK: - Batches

/// A line of a batch as a shell splits it: words between spaces, quotes keeping spaces, backslash escaping the next
/// character outside single quotes.
/// Public for the mobile checks' tool (`openarc-mobile-ui`), which reads the same files.
pub fn words(line: &str) -> Result<Vec<String>, String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut started = false;
    let mut quote: Option<char> = None;
    let mut characters = line.chars();
    while let Some(character) = characters.next() {
        match (quote, character) {
            (Some(open), close) if open == close => quote = None,
            (Some('\''), other) => word.push(other),
            (_, '\\') => {
                word.push(characters.next().ok_or("A line ends with a backslash.")?);
                started = true;
            }
            (Some(_), other) => word.push(other),
            (None, '"' | '\'') => {
                quote = Some(character);
                started = true;
            }
            (None, space) if space.is_whitespace() => {
                if started || !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
                started = false;
            }
            (None, other) => word.push(other),
        }
    }
    if quote.is_some() {
        return Err(format!("A quote is left open in: {line}"));
    }
    if started || !word.is_empty() {
        words.push(word);
    }
    Ok(words)
}

/// A path as the shell meant it: `~` is the home folder, a relative path starts in the working folder.
fn absolute(path: &str) -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    let expanded = if path == "~" {
        home
    } else if let Some(rest) = path.strip_prefix("~/") {
        format!("{home}/{rest}")
    } else {
        path.to_owned()
    };
    if expanded.starts_with('/') {
        return expanded;
    }
    std::env::current_dir().map_or(expanded.clone(), |folder| folder.join(&expanded).to_string_lossy().into_owned())
}

/// The `batch` request for command lines as `openarc` takes them, without the tool's name; blank lines and lines
/// starting with `#` are left out. The browser runs them in order and stops at the first failure unless
/// `keep_going`.
fn batch(lines: &[&str], keep_going: bool) -> Result<Map<String, Value>, String> {
    let mut steps = Vec::new();
    for line in lines {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        // `! click …` in a check: it passes when OpenArc refuses the command.
        let (refused, command) = line.strip_prefix("! ").map_or((false, line), |command| (true, command));
        let mut arguments = words(command)?;
        if arguments.first().map(String::as_str) == Some("openarc") {
            arguments.remove(0);
        }
        if matches!(
            arguments.first().map(String::as_str),
            Some("batch" | "mcp" | "skill" | "scripts" | "themes" | "plugins")
        ) {
            return Err(format!("A batch can't run `{line}`."));
        }
        let (method, mut params, _) = parse(&arguments).map_err(|message| format!("{line}: {message}"))?;
        if let Some(Value::String(path)) = params.get_mut("path") {
            *path = absolute(path);
        }
        if let Some(Value::Array(files)) = params.get_mut("files") {
            for file in files.iter_mut() {
                if let Some(path) = file.as_str() {
                    *file = absolute(path).into();
                }
            }
        }
        let mut step = serde_json::json!({"method": method, "params": params, "line": line});
        if refused {
            step["refused"] = true.into();
        }
        steps.push(step);
    }
    if steps.is_empty() {
        return Err("Give the commands on standard input, one per line.".into());
    }
    let mut params = Map::new();
    params.insert("steps".into(), steps.into());
    params.insert("keepGoing".into(), keep_going.into());
    Ok(params)
}

/// What an action did, as an agent reads it: the page, then the changes it made.
fn action_report(value: &Value) -> Option<String> {
    let members = value.as_object()?;
    let changes = members.get("changes")?.as_str()?;
    let title = members.get("title").and_then(Value::as_str).unwrap_or_default();
    let url = members.get("url").and_then(Value::as_str).unwrap_or_default();
    let page = match (title.is_empty(), url.is_empty()) {
        (true, true) => String::new(),
        (true, false) => format!("{url}\n"),
        (false, true) => format!("{title}\n"),
        (false, false) => format!("{title} — {url}\n"),
    };
    Some(format!("{page}{changes}"))
}

/// Each step of a batch under its command line, then what failed or did not run.
fn batch_output(value: &Value) -> String {
    let mut text = String::new();
    for (index, step) in value.as_array().into_iter().flatten().enumerate() {
        let line = step["line"].as_str().unwrap_or_default();
        text += &format!("[{}] {line}\n", index + 1);
        if let Some(error) = step["error"].as_str() {
            text += &format!("failed: {error}\n");
        } else if let Some(refusal) = step["refused"].as_str() {
            text += &format!("refused: {refusal}\n");
        } else if step["skipped"] == Value::Bool(true) {
            text += "not run\n";
        } else {
            let method = step["method"].as_str().unwrap_or_default().to_owned();
            let diff = step["showDiff"] == Value::Bool(true);
            let result = step.get("result").cloned().unwrap_or(Value::Null);
            text += &output(method, result.to_string(), false, diff);
            if !text.ends_with('\n') {
                text.push('\n');
            }
        }
    }
    text
}

/// `read --links`, `read --full` and `read --lean`, sent only when given.
fn read_flags(params: &mut Map<String, Value>, flags: &[&str]) {
    for (flag, key) in [("--links", "links"), ("--full", "full"), ("--lean", "lean")] {
        if flags.contains(&flag) {
            params.insert(key.into(), true.into());
        }
    }
}

// MARK: - Output as Foundation printed it

/// C's `%.{precision}g`.
fn printf_g(value: f64, precision: usize) -> String {
    if value == 0.0 {
        return if value.is_sign_negative() { "-0".into() } else { "0".into() };
    }
    let scientific = format!("{value:.*e}", precision - 1);
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let trim = |text: &str| -> String {
        if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.').to_owned() } else { text.to_owned() }
    };
    if exponent < -4 || exponent >= precision as i32 {
        let sign = if exponent < 0 { '-' } else { '+' };
        format!("{}e{sign}{:02}", trim(mantissa), exponent.abs())
    } else {
        let decimals = (precision as i32 - 1 - exponent).max(0) as usize;
        trim(&format!("{value:.decimals$}"))
    }
}

/// A JSON number as `JSONSerialization` writes it: integers as they are, others with 17 significant digits.
fn json_number(number: &serde_json::Number) -> String {
    if number.is_i64() || number.is_u64() { number.to_string() } else { printf_g(number.as_f64().unwrap_or(0.0), 17) }
}

/// `String(describing:)` of a value `JSONSerialization` read: strings as they are, numbers with 16 significant
/// digits, booleans as 1 and 0 (they are `NSNumber`s), null as `<null>`.
fn describe(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) if number.is_i64() || number.is_u64() => number.to_string(),
        Value::Number(number) => printf_g(number.as_f64().unwrap_or(0.0), 16),
        Value::Bool(flag) => if *flag { "1" } else { "0" }.into(),
        Value::Null => "<null>".into(),
        other => pretty(other),
    }
}

fn escaped(text: &str, escapes_slashes: bool) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '/' if escapes_slashes => out.push_str("\\/"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            control if u32::from(control) < 0x20 => out.push_str(&format!("\\u{:04x}", u32::from(control))),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

/// How `.sortedKeys` orders keys: decomposed and case-folded, digit runs by their value, then by their scalars.
fn key_order(left: &str, right: &str) -> std::cmp::Ordering {
    use icu_normalizer::DecomposingNormalizerBorrowed;
    let fold = |text: &str| -> Vec<char> {
        DecomposingNormalizerBorrowed::new_nfd()
            .normalize(text)
            .chars()
            .filter(|character| !matches!(u32::from(*character), 0x300..=0x36F))
            .flat_map(char::to_lowercase)
            .collect()
    };
    let (left_folded, right_folded) = (fold(left), fold(right));
    let (mut i, mut j) = (0, 0);
    while i < left_folded.len() && j < right_folded.len() {
        let (a, b) = (left_folded[i], right_folded[j]);
        if a.is_ascii_digit() && b.is_ascii_digit() {
            let start = (i, j);
            while i < left_folded.len() && left_folded[i].is_ascii_digit() {
                i += 1;
            }
            while j < right_folded.len() && right_folded[j].is_ascii_digit() {
                j += 1;
            }
            let number = |digits: &[char]| digits.iter().collect::<String>().trim_start_matches('0').to_owned();
            let (x, y) = (number(&left_folded[start.0..i]), number(&right_folded[start.1..j]));
            let order = x.len().cmp(&y.len()).then_with(|| x.cmp(&y));
            if order.is_ne() {
                return order;
            }
            continue;
        }
        if a != b {
            return a.cmp(&b);
        }
        i += 1;
        j += 1;
    }
    (left_folded.len() - i).cmp(&(right_folded.len() - j)).then_with(|| left.cmp(right))
}

/// `JSONSerialization` with `[.prettyPrinted, .sortedKeys, .withoutEscapingSlashes]`.
fn pretty(value: &Value) -> String {
    fn write(value: &Value, indent: usize, out: &mut String) {
        let pad = |depth: usize| "  ".repeat(depth);
        match value {
            Value::Object(members) => {
                let mut keys: Vec<&String> = members.keys().collect();
                keys.sort_by(|left, right| key_order(left, right));
                out.push_str("{\n");
                for (index, key) in keys.iter().enumerate() {
                    out.push_str(&pad(indent + 1));
                    out.push_str(&escaped(key, false));
                    out.push_str(" : ");
                    write(&members[key.as_str()], indent + 1, out);
                    if index + 1 < keys.len() {
                        out.push(',');
                    }
                    out.push('\n');
                }
                if keys.is_empty() {
                    out.push('\n');
                }
                out.push_str(&pad(indent));
                out.push('}');
            }
            Value::Array(items) => {
                out.push_str("[\n");
                for (index, item) in items.iter().enumerate() {
                    out.push_str(&pad(indent + 1));
                    write(item, indent + 1, out);
                    if index + 1 < items.len() {
                        out.push(',');
                    }
                    out.push('\n');
                }
                if items.is_empty() {
                    out.push('\n');
                }
                out.push_str(&pad(indent));
                out.push(']');
            }
            Value::String(text) => out.push_str(&escaped(text, false)),
            Value::Number(number) => out.push_str(&json_number(number)),
            Value::Bool(flag) => out.push_str(if *flag { "true" } else { "false" }),
            Value::Null => out.push_str("null"),
        }
    }
    let mut out = String::new();
    write(value, 0, &mut out);
    out
}

/// `printJSON`: pretty JSON, or the value's description for one `JSONSerialization` cannot write at the top.
fn print_json(value: &Value) -> String {
    match value {
        Value::Object(_) | Value::Array(_) => pretty(value) + "\n",
        other => describe(other) + "\n",
    }
}

/// `as? Bool` on a value `JSONSerialization` read: a boolean, or the number 0 or 1.
fn as_bool(value: Option<&Value>) -> Option<bool> {
    match value? {
        Value::Bool(flag) => Some(*flag),
        Value::Number(number) => {
            let value = number.as_f64()?;
            if value == 0.0 {
                Some(false)
            } else if value == 1.0 {
                Some(true)
            } else {
                None
            }
        }
        _ => None,
    }
}

/// What the tool prints for a method's answer, newline included: the raw JSON with `--json`, else a readable
/// form for the methods that have one.
#[uniffi::export(name = "core_agent_cli_output")]
pub fn output(method: String, result: String, json: bool, diff: bool) -> String {
    let value = crate::foundation_json::parse(result.as_bytes(), true).unwrap_or(Value::Null);
    if json {
        return print_json(&value);
    }
    let field = |key: &str| value.as_object().and_then(|members| members.get(key));
    let text = |key: &str| field(key).and_then(Value::as_str).unwrap_or_default().to_owned() + "\n";
    let shown = |row: &Map<String, Value>, key: &str, fallback: &str| {
        row.get(key).map_or_else(|| fallback.to_owned(), describe)
    };
    let rows: Vec<&Map<String, Value>> =
        value.as_array().map(|items| items.iter().filter_map(Value::as_object).collect()).unwrap_or_default();
    // `as? [[String: Any]]` holds only when every element is an object.
    let rows = if value.as_array().is_some_and(|items| items.len() == rows.len()) { rows } else { Vec::new() };
    let lines =
        |format: &dyn Fn(&Map<String, Value>) -> String| rows.iter().map(|row| format(row) + "\n").collect::<String>();
    if let Some(readable) = customize::output(&method, &value) {
        return readable;
    }
    if let Some(readable) = ui::output(&method, &value) {
        return readable;
    }
    if let Some(report) = action_report(&value) {
        return report + "\n";
    }
    match method.as_str() {
        "form" | "find" => text("snapshot"),
        "snapshot" => text(if diff { "diff" } else { "snapshot" }),
        "here" => format!("{} — {}\n", text("title").trim_end(), text("url").trim_end()) + &text("snapshot"),
        "batch" => batch_output(&value),
        "read" | "repl" => text("text"),
        "tabs" => lines(&|tab| {
            let mut marker = if as_bool(tab.get("selected")) == Some(true) { "*" } else { " " }.to_owned();
            // An agent's own tabs: `>` the one its commands go to, `+` the others it opened.
            if tab.contains_key("yours") {
                marker += if as_bool(tab.get("current")) == Some(true) {
                    ">"
                } else if as_bool(tab.get("yours")) == Some(true) {
                    "+"
                } else {
                    " "
                };
            }
            format!("{marker} {}\t{}\t{}", shown(tab, "id", ""), shown(tab, "title", ""), shown(tab, "url", ""))
        }),
        "download" | "pdf" | "screenshot" => text("path"),
        "history" => lines(&|page| {
            format!("{}\t{}\t{}", shown(page, "lastVisit", ""), shown(page, "title", ""), shown(page, "url", ""))
        }),
        "notes" => lines(&|note| {
            format!("{}\t{}\t{}", shown(note, "id", ""), shown(note, "title", ""), shown(note, "snippet", ""))
        }),
        "note" => {
            let title = field("title").map_or_else(String::new, describe);
            format!("# {title}\n\n") + &text("markdown")
        }
        "downloads" => lines(&|item| {
            let place = item.get("path").or_else(|| item.get("url")).map_or_else(String::new, describe);
            format!("{}\t{}\t{place}", shown(item, "state", ""), shown(item, "file", ""))
        }),
        "profiles" => lines(&|profile| {
            let marker = if as_bool(profile.get("selected")) == Some(true) { "*" } else { " " };
            format!(
                "{marker} {}\t{}\t{} window(s)",
                shown(profile, "id", ""),
                shown(profile, "name", ""),
                shown(profile, "windows", "0")
            )
        }),
        "eval" => match field("value") {
            None => String::new(),
            Some(Value::String(text)) => text.clone() + "\n",
            Some(other) => print_json(&Value::Object(Map::from_iter([("value".to_owned(), other.clone())]))),
        },
        _ => print_json(&value),
    }
}

// MARK: - MCP

fn reply(id: &Value, result: Value) -> String {
    Value::Object(Map::from_iter([
        ("jsonrpc".to_owned(), "2.0".into()),
        ("id".to_owned(), id.clone()),
        ("result".to_owned(), result),
    ]))
    .to_string()
}

fn error_reply(id: &Value, code: i64, message: String) -> String {
    let error = Map::from_iter([("code".to_owned(), code.into()), ("message".to_owned(), message.into())]);
    Value::Object(Map::from_iter([
        ("jsonrpc".to_owned(), "2.0".into()),
        ("id".to_owned(), id.clone()),
        ("error".to_owned(), Value::Object(error)),
    ]))
    .to_string()
}

fn catalog() -> Value {
    serde_json::from_str(TOOLS).unwrap_or(Value::Null)
}

/// A single browser action. Parse the CLI syntax without a shell, local file access or UI selection.
fn action(args: &Map<String, Value>) -> Result<(String, Map<String, Value>), String> {
    let mut argv = words(args.get("command").and_then(Value::as_str).ok_or("Missing command.")?)?;
    if let Some(extra) = args.get("args") {
        for word in extra.as_array().ok_or("Expected an array of arguments.")? {
            argv.push(word.as_str().ok_or("Expected string arguments.")?.to_owned());
        }
    }
    let (method, mut params, _) = parse(&argv)?;
    match method.as_str() {
        "open" | "navigate" | "tabs" | "use" | "close" | "back" | "forward" | "reload" | "read" | "find" | "form"
        | "snapshot" | "click" | "dblclick" | "hover" | "check" | "uncheck" | "choose" | "fill" | "type" | "press"
        | "mouse" | "scroll" | "wait" => {}
        "screenshot" if !params.contains_key("path") => {}
        _ => return Err("Use a page command without files, such as snapshot -i.".into()),
    }
    if let Some(profile) = args.get("profile") {
        params.insert("profile".into(), profile.clone());
    }
    Ok((method, params))
}

/// The answer to one line on standard input.
#[uniffi::export(name = "core_agent_mcp_step")]
pub fn mcp_step(line: String) -> CoreAgentMcpStep {
    let Some(Value::Object(request)) = crate::foundation_json::parse(line.as_bytes(), false) else {
        return CoreAgentMcpStep::Ignore;
    };
    let (Some(Value::String(method)), Some(id)) = (request.get("method"), request.get("id")) else {
        return CoreAgentMcpStep::Ignore;
    };
    let params = request.get("params").and_then(Value::as_object);
    let line = match method.as_str() {
        "initialize" => {
            let version =
                params.and_then(|params| params.get("protocolVersion")).and_then(Value::as_str).unwrap_or("2025-06-18");
            reply(
                id,
                serde_json::json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": "openarc", "version": "1.0"},
                    "instructions": SKILL_GUIDE,
                }),
            )
        }
        "ping" => reply(id, Value::Object(Map::new())),
        "tools/list" => {
            let catalog = catalog();
            let tools: Vec<Value> = catalog["tools"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|tool| cfg!(any(windows, target_os = "macos", target_os = "linux")) || tool["method"] != "repl")
                .map(|tool| {
                    let mut properties = tool["properties"].as_object().cloned().unwrap_or_default();
                    if !matches!(tool["name"].as_str(), Some("browser_profiles" | "browser_logins")) {
                        properties.insert("profile".into(), catalog["profile"].clone());
                    }
                    serde_json::json!({
                        "name": tool["name"],
                        "description": tool["description"],
                        "inputSchema": {"type": "object", "properties": properties, "required": tool["required"]},
                    })
                })
                .collect();
            reply(id, serde_json::json!({"tools": tools}))
        }
        "tools/call" => {
            let name = params.and_then(|params| params.get("name")).and_then(Value::as_str).unwrap_or_default();
            let catalog = catalog();
            let Some(tool) = catalog["tools"].as_array().into_iter().flatten().find(|tool| tool["name"] == name) else {
                return CoreAgentMcpStep::Reply { line: error_reply(id, -32602, format!("Unknown tool {name}")) };
            };
            let mut method = tool["method"].as_str().unwrap_or_default().to_owned();
            let mut arguments = params
                .and_then(|params| params.get("arguments"))
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            // A tool cannot choose another conversation's browser state.
            arguments.remove("session");
            if method == "act" {
                match action(&arguments) {
                    Ok(parsed) => (method, arguments) = parsed,
                    Err(message) => return CoreAgentMcpStep::Reply { line: error_reply(id, -32602, message) },
                }
                if let Some(diff) = arguments.remove("showDiff") {
                    arguments.insert("diff".into(), diff);
                }
            }
            if let Some(area) = method.strip_suffix(".act") {
                match ui::from_tool(area, &arguments) {
                    Ok((parsed, mut params)) => {
                        if let Some(profile) = arguments.remove("profile") {
                            params.insert("profile".into(), profile);
                        }
                        (method, arguments) = (parsed, params);
                    }
                    Err(message) => return CoreAgentMcpStep::Reply { line: error_reply(id, -32602, message) },
                }
            }
            if method == "screenshot" || method == "ui.screenshot" {
                arguments.insert("includeData".into(), true.into());
            }
            let mut path_keys = Vec::new();
            if arguments.get("path").is_some_and(Value::is_string) {
                path_keys.push("path".to_owned());
            }
            if arguments.get("files").and_then(Value::as_array).is_some_and(|files| files.iter().all(Value::is_string))
            {
                path_keys.push("files".to_owned());
            }
            if method == "batch" {
                let lines: Vec<&str> = arguments
                    .get("commands")
                    .and_then(Value::as_array)
                    .map(|commands| commands.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default();
                let keep_going = arguments.get("keepGoing") == Some(&Value::Bool(true));
                match batch(&lines, keep_going) {
                    Ok(params) => arguments = params,
                    Err(message) => {
                        return CoreAgentMcpStep::Reply { line: error_reply(id, -32602, message) };
                    }
                }
            }
            let show_diff = method == "snapshot" && arguments.remove("diff") == Some(Value::Bool(true));
            return CoreAgentMcpStep::Call {
                id: id.to_string(),
                method,
                arguments: Value::Object(arguments).to_string(),
                path_keys,
                show_diff,
            };
        }
        other => error_reply(id, -32601, format!("Unknown method {other}")),
    };
    CoreAgentMcpStep::Reply { line }
}

/// `JSONSerialization`'s compact JSON, slashes escaped; key order is the core's.
fn compact(value: &Value) -> String {
    match value {
        Value::Object(members) => {
            let body: Vec<String> =
                members.iter().map(|(key, value)| format!("{}:{}", escaped(key, true), compact(value))).collect();
            format!("{{{}}}", body.join(","))
        }
        Value::Array(items) => format!("[{}]", items.iter().map(compact).collect::<Vec<_>>().join(",")),
        Value::String(text) => escaped(text, true),
        Value::Number(number) => json_number(number),
        Value::Bool(flag) => flag.to_string(),
        Value::Null => "null".into(),
    }
}

/// The answer to a tool call the browser answered: a screenshot's picture, and the snapshot, text or markdown,
/// else the whole answer as JSON.
#[uniffi::export(name = "core_agent_mcp_tool_reply")]
pub fn mcp_tool_reply(id: String, result: String, show_diff: bool) -> String {
    let id: Value = serde_json::from_str(&id).unwrap_or(Value::Null);
    let mut result = crate::foundation_json::parse(result.as_bytes(), true).unwrap_or(Value::Null);
    let mut content = Vec::new();
    if let Value::Object(members) = &mut result
        && let Some(image) = members.remove("data")
    {
        content.push(serde_json::json!({"type": "image", "data": image, "mimeType": "image/png"}));
    }
    let text = action_report(&result)
        .or_else(|| result.as_array().filter(|_| is_batch(&result)).map(|_| batch_output(&result)))
        .or_else(|| {
            result.as_object().and_then(|members| {
                [if show_diff { "diff" } else { "snapshot" }, "text", "markdown"]
                    .iter()
                    .find_map(|key| members.get(*key).and_then(Value::as_str))
                    .map(str::to_owned)
            })
        })
        .unwrap_or_else(|| match &result {
            Value::Object(_) | Value::Array(_) => compact(&result),
            other => describe(other),
        });
    content.push(serde_json::json!({"type": "text", "text": text}));
    reply(&id, serde_json::json!({"content": content}))
}

/// A batch's answer: steps that each carry their command line.
fn is_batch(value: &Value) -> bool {
    value.as_array().is_some_and(|steps| !steps.is_empty() && steps.iter().all(|step| step.get("line").is_some()))
}

/// The answer to a tool call the browser could not answer.
#[uniffi::export(name = "core_agent_mcp_tool_error")]
pub fn mcp_tool_error(id: String, message: String) -> String {
    let id: Value = serde_json::from_str(&id).unwrap_or(Value::Null);
    reply(&id, serde_json::json!({"content": [{"type": "text", "text": message}], "isError": true}))
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use serde_json::json;

    use super::*;

    /// Numbers as values, so `1000` and `1000.0` compare equal, as `NSNumber`s do.
    fn normalized(value: Value) -> Value {
        match value {
            Value::Number(number) => json!(number.as_f64()),
            Value::Array(items) => Value::Array(items.into_iter().map(normalized).collect()),
            Value::Object(members) => {
                Value::Object(members.into_iter().map(|(key, value)| (key, normalized(value))).collect())
            }
            other => other,
        }
    }

    /// The Swift tool's parsing and printing (`tests/fixtures/agent-cli-cases.json.gz`), with made-absolute paths
    /// shown as `ABS(…)`; `OPENARC_AGENT_CLI_FIXTURE` names a larger file.
    #[test]
    fn commands_and_output_match_the_swift_tool() {
        let path = std::env::var("OPENARC_AGENT_CLI_FIXTURE").map_or_else(
            |_| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/agent-cli-cases.json.gz"),
            Into::into,
        );
        let mut raw = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut raw).unwrap();
        let fixture: Value = serde_json::from_str(&raw).unwrap();
        let mut failures = Vec::new();
        for (case, want) in
            fixture["input"]["cases"].as_array().unwrap().iter().zip(fixture["expected"].as_array().unwrap())
        {
            let arguments: Vec<String> =
                case["args"].as_array().unwrap().iter().map(|argument| argument.as_str().unwrap().to_owned()).collect();
            let parsed = match parse(&arguments) {
                Ok((method, mut params, json)) => {
                    let show_diff = params.get("showDiff") == Some(&Value::Bool(true));
                    if let Some(Value::String(path)) = params.get_mut("path") {
                        *path = format!("ABS({path})");
                    }
                    if let Some(Value::Array(files)) = params.get_mut("files") {
                        for file in files {
                            *file = format!("ABS({})", file.as_str().unwrap()).into();
                        }
                    }
                    json!({"method": method, "params": normalized(Value::Object(params)), "json": json, "showDiff": show_diff})
                }
                Err(message) => json!({"error": message}),
            };
            let mut wanted = updated_texts(&want["parse"]);
            // Flags the Swift tool read and ignored, which `read` and `snapshot` take today.
            let mut parsed = parsed;
            for key in ["full", "links"] {
                if wanted.pointer(&format!("/params/{key}")).is_none()
                    && let Some(params) = parsed.get_mut("params").and_then(Value::as_object_mut)
                {
                    params.remove(key);
                }
            }
            if let Some(params) = wanted.get("params").and_then(Value::as_str) {
                wanted["params"] = normalized(serde_json::from_str(params).unwrap());
            }
            if parsed != wanted {
                failures.push(format!("parse {arguments:?}:\n  got  {parsed}\n  want {wanted}"));
            }
            let printed = output(
                case["method"].as_str().unwrap().to_owned(),
                case["result"].as_str().unwrap().to_owned(),
                case["json"].as_bool().unwrap(),
                case["diff"].as_bool().unwrap(),
            );
            if printed != updated_texts(&want["output"]).as_str().unwrap() {
                failures.push(format!(
                    "output {} {}:\n  got  {printed:?}\n  want {:?}",
                    case["method"], case["result"], want["output"]
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "{} mismatches:\n{}",
            failures.len(),
            failures[..failures.len().min(6)].join("\n")
        );
    }

    #[test]
    fn numbers_read_as_swift_reads_them() {
        for (text, want) in
            [("0x1p3", Some(8.0)), ("1e3", Some(1000.0)), (".5", Some(0.5)), ("5.", Some(5.0)), ("+2", Some(2.0))]
        {
            assert_eq!(swift_double(text), want, "{text}");
        }
        for text in ["", "1_0", " 1", "1e", ".", "0x", "abc"] {
            assert_eq!(swift_double(text), None, "{text}");
        }
        // A number the old tool could not send crashed it; now the command fails with a message.
        assert!(matches!(command(vec!["scroll".into(), "inf".into()]), CoreAgentCliCommand::Failure { .. }));
    }

    /// The Swift tool's usage and guide in `value`'s strings, replaced by today's: the fixtures hold the texts as
    /// the Swift tool had them (`tests/fixtures/agent-cli-swift-*`), and the texts have grown since.
    fn updated_texts(value: &Value) -> Value {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        let old_usage = std::fs::read_to_string(root.join("agent-cli-swift-usage.txt")).unwrap();
        let old_skill = std::fs::read_to_string(root.join("agent-cli-swift-skill.md")).unwrap();
        match value {
            Value::String(text) => text.replace(&old_usage, USAGE).replace(&old_skill, SKILL_GUIDE).into(),
            Value::Array(items) => Value::Array(items.iter().map(updated_texts).collect()),
            Value::Object(members) => {
                Value::Object(members.iter().map(|(key, value)| (key.clone(), updated_texts(value))).collect())
            }
            other => other.clone(),
        }
    }

    /// A reply as a value; a text that is JSON compares as JSON, since Swift wrote its keys in hash order.
    fn reply_value(line: &str) -> Value {
        let mut value: Value = serde_json::from_str(line).unwrap();
        if let Some(content) = value.pointer_mut("/result/content").and_then(Value::as_array_mut) {
            for item in content {
                if let Some(text) = item.get("text").and_then(Value::as_str)
                    && let Ok(parsed @ (Value::Object(_) | Value::Array(_))) = serde_json::from_str::<Value>(text)
                {
                    item["text"] = parsed;
                }
            }
        }
        normalized(value)
    }

    /// The Swift MCP server's answers (`tests/fixtures/agent-mcp-cases.json.gz`), with the browser's answer given;
    /// `OPENARC_AGENT_MCP_FIXTURE` names a larger file.
    #[test]
    fn mcp_matches_the_swift_server() {
        let path = std::env::var("OPENARC_AGENT_MCP_FIXTURE").map_or_else(
            |_| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/agent-mcp-cases.json.gz"),
            Into::into,
        );
        let mut raw = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut raw).unwrap();
        let fixture: Value = serde_json::from_str(&raw).unwrap();
        let mut failures = Vec::new();
        for (case, want) in
            fixture["input"]["cases"].as_array().unwrap().iter().zip(fixture["expected"].as_array().unwrap())
        {
            let want: Vec<&str> = want.as_array().unwrap().iter().map(|line| line.as_str().unwrap()).collect();
            let line = case["line"].as_str().unwrap();
            let got: Vec<Value> = match mcp_step(line.to_owned()) {
                CoreAgentMcpStep::Ignore => Vec::new(),
                CoreAgentMcpStep::Reply { line } => vec![reply_value(&line)],
                CoreAgentMcpStep::Call { id, method, arguments, path_keys, show_diff } => {
                    let mut arguments: Value = serde_json::from_str(&arguments).unwrap();
                    for key in &path_keys {
                        match &mut arguments[key.as_str()] {
                            Value::String(path) => *path = format!("ABS({path})"),
                            Value::Array(files) => {
                                for file in files {
                                    *file = format!("ABS({})", file.as_str().unwrap()).into();
                                }
                            }
                            _ => {}
                        }
                    }
                    let answer = match case["failure"].as_str() {
                        Some(failure) => mcp_tool_error(id, failure.to_owned()),
                        None => mcp_tool_reply(id, case["answer"].as_str().unwrap().to_owned(), show_diff),
                    };
                    vec![json!(format!("CALL {method} {} {show_diff}", normalized(arguments))), reply_value(&answer)]
                }
            };
            let wanted: Vec<Value> = want
                .iter()
                .map(|line| match line.strip_prefix("CALL ") {
                    Some(call) => {
                        let (method, rest) = call.split_once(' ').unwrap();
                        let (arguments, show_diff) = rest.rsplit_once(' ').unwrap();
                        let arguments: Value = serde_json::from_str(arguments).unwrap();
                        json!(format!("CALL {method} {} {show_diff}", normalized(arguments)))
                    }
                    None => updated_texts(&reply_value(line)),
                })
                .collect();
            // The catalog has grown since the Swift server: every tool and argument it had must still be there.
            if let (Some(got_tools), Some(wanted_tools)) = (
                got.first().and_then(|reply| reply.pointer("/result/tools")).and_then(Value::as_array),
                wanted.first().and_then(|reply| reply.pointer("/result/tools")).and_then(Value::as_array),
            ) {
                for tool in wanted_tools {
                    let found = got_tools.iter().find(|candidate| candidate["name"] == tool["name"]);
                    let kept = found.is_some_and(|found| {
                        found["inputSchema"]["required"] == tool["inputSchema"]["required"]
                            && tool["inputSchema"]["properties"]
                                .as_object()
                                .into_iter()
                                .flatten()
                                .all(|(key, _)| found["inputSchema"]["properties"].get(key).is_some())
                    });
                    if !kept {
                        failures.push(format!("{line}: {} changed: {found:?}", tool["name"]));
                    }
                }
                continue;
            }
            if got != wanted {
                failures.push(format!("{line}:\n  got  {got:?}\n  want {wanted:?}"));
            }
        }
        assert!(
            failures.is_empty(),
            "{} mismatches:\n{}",
            failures.len(),
            failures[..failures.len().min(5)].join("\n")
        );
    }
    #[test]
    fn batch_lines_split_as_a_shell_does() {
        assert_eq!(words(r#"fill @e3 "Ada Lovelace""#).unwrap(), ["fill", "@e3", "Ada Lovelace"]);
        assert_eq!(words(r"type it\'s").unwrap(), ["type", "it's"]);
        assert_eq!(words("eval 'a \\ b'").unwrap(), ["eval", "a \\ b"]);
        assert_eq!(words(r#"fill @e1 """#).unwrap(), ["fill", "@e1", ""]);
        assert!(words("fill @e1 \"open").is_err());
    }

    #[test]
    fn a_batch_sends_its_steps() {
        let params = batch(&["# sign up", "openarc fill @e3 \"Ada\"", "", "click @e5 --no-changes"], false).unwrap();
        assert_eq!(params["keepGoing"], json!(false));
        assert_eq!(
            params["steps"],
            json!([
                {"method": "fill", "params": {"ref": "@e3", "text": "Ada"}, "line": "openarc fill @e3 \"Ada\""},
                {"method": "click", "params": {"ref": "@e5", "changes": false}, "line": "click @e5 --no-changes"},
            ])
        );
        assert!(batch(&["batch"], false).is_err());
        assert!(batch(&["# nothing"], false).is_err());
    }

    #[test]
    fn actions_print_what_changed() {
        let result =
            json!({"tab": "t1", "title": "Form", "url": "https://a.test/", "changes": "+ button \"Save\" [ref=e9]"});
        assert_eq!(
            output("click".into(), result.to_string(), false, false),
            "Form — https://a.test/\n+ button \"Save\" [ref=e9]\n"
        );
        let steps = json!([
            {"line": "click @e1", "method": "click", "result": {"title": "", "url": "https://a.test/", "changes": "(no visible changes)"}},
            {"line": "click @e2", "method": "click", "error": "No @e2 on this page."},
            {"line": "read", "method": "read", "skipped": true},
        ]);
        assert_eq!(
            output("batch".into(), steps.to_string(), false, false),
            "[1] click @e1\nhttps://a.test/\n(no visible changes)\n[2] click @e2\nfailed: No @e2 on this page.\n[3] read\nnot run\n"
        );
        let reply: Value = serde_json::from_str(&mcp_tool_reply("1".into(), steps.to_string(), false)).unwrap();
        assert!(reply["result"]["content"][0]["text"].as_str().unwrap().starts_with("[1] click @e1"));
    }

    #[test]
    fn a_sign_in_may_name_its_source() {
        let (method, params, _) = parse(&["signin".into(), "ada".into(), "--from".into(), "1password".into()]).unwrap();
        assert_eq!(
            (method.as_str(), &params["username"], &params["from"]),
            ("signin", &"ada".into(), &"1password".into())
        );
        assert!(parse(&["logins".into(), "--from".into()]).is_err());
    }

    #[test]
    fn snapshots_take_full() {
        let (_, params, _) = parse(&["snapshot".into(), "-i".into(), "--full".into()]).unwrap();
        assert_eq!(params["full"], json!(true));
    }
    #[test]
    fn mouse_commands_check_arity_and_keep_signed_deltas() {
        let parse_line = |line| parse(&words(line).unwrap());
        let (_, p, _) = parse_line("mouse scroll 30 50 -200 2 --tab abc").unwrap();
        assert_eq!(p["dy"], -200.0);
        assert_eq!(p["tab"], "abc");
        assert!(parse_line("mouse drag 1 2").is_err());
        assert!(parse_line("mouse click 1 inf").is_err());
        assert_eq!(parse_line("use xyz").unwrap().1["tab"], "xyz");
    }

    #[test]
    fn browser_act_only_forwards_page_actions() {
        let act = |command: &str| action(json!({"command":command}).as_object().unwrap());
        assert_eq!(act("fill @e3 'a b'").unwrap().1["text"], "a b");
        assert!(act("select tab-id").is_err());
        assert!(act("computer click").is_err());
        assert!(act("screenshot tmp.png").is_err());
        let line = json!({"id":7,"method":"tools/call","params":{"name":"browser_act",
            "arguments":{"command":"snapshot","args":["-i","--diff"]}}});
        let CoreAgentMcpStep::Call { method, arguments, show_diff, .. } = mcp_step(line.to_string()) else { panic!() };
        assert_eq!(method, "snapshot");
        assert!(show_diff);
        assert_eq!(arguments, r#"{"interactive":true}"#);
    }

    #[test]
    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
    fn desktop_catalog_lists_the_session_repl() {
        let CoreAgentMcpStep::Reply { line } = mcp_step(r#"{"id":1,"method":"tools/list"}"#.into()) else { panic!() };
        let response: Value = serde_json::from_str(&line).unwrap();
        assert!(response["result"]["tools"].as_array().unwrap().iter().any(|tool| tool["name"] == "browser_repl"));
    }

    #[test]
    fn repl_uses_the_same_method_for_shell_and_mcp() {
        let code = "const n = await page.read(); display(n)";
        let (method, args, json) = parse(&["repl".into(), code.into(), "--json".into()]).unwrap();
        assert!(json);
        assert_eq!(method, "repl");
        assert_eq!(args["code"], code);
        assert!(parse(&["repl".into()]).is_err());
        assert!(parse(&["repl".into(), "--reset".into(), code.into()]).is_err());
        assert_eq!(parse(&["repl".into(), "--reset".into()]).unwrap().1["reset"], true);
        let request = serde_json::json!({"id":1,"method":"tools/call","params":{
            "name":"browser_repl","arguments":{"code":code,"session":"other"}
        }});
        let CoreAgentMcpStep::Call { method, arguments, .. } = mcp_step(request.to_string()) else { panic!() };
        assert_eq!(method, "repl");
        assert_eq!(arguments, Value::Object(args).to_string());
        assert_eq!(output(method, r#"{"text":"42"}"#.into(), false, false), "42\n");
    }

    #[test]
    fn sessions_come_from_the_agent() {
        let variables = |pairs: &[(&str, &str)]| {
            pairs.iter().map(|(key, value)| ((*key).to_owned(), (*value).to_owned())).collect()
        };
        assert_eq!(
            session(variables(&[("CODEX_THREAD_ID", "t1"), ("CLAUDE_CODE_SESSION_ID", "c1")])),
            Some("c1".into())
        );
        assert_eq!(session(variables(&[("OPENARC_SESSION", "mine"), ("CODEX_THREAD_ID", "t1")])), Some("mine".into()));
        assert_eq!(session(variables(&[("OPENARC_SESSION", " "), ("PATH", "/bin")])), None);
    }
}
