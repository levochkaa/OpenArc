//! `openarc scripts`, `openarc themes` and `openarc plugins`: the commands that change how OpenArc looks and
//! what it runs. Reading a script's header, deciding whether it needs the bundler and joining the header to the
//! bundle happen here; the platform runs the bundler and keeps the socket.

use openarc_userscripts as userscripts;
use serde_json::{Map, Value};

use crate::CoreAgentCliCommand;

pub(crate) const SCRIPTS_USAGE: &str =
    "openarc scripts: userscripts, JavaScript or TypeScript with a ==UserScript== header.

  scripts new <file> [--match <pattern>]...  Write a new script to start from
  scripts test <file> [--url <address>]      Run it once in a background tab and print what it logged and threw
  scripts install <file> [--name <name>]     Bundle it (TypeScript and imports need esbuild) and install it
  scripts list [--json]                      Installed scripts, where they run and how loading them went
  scripts uninstall <name>                   Remove an installed script

Installed scripts live in the config folder's scripts/ as <name>.user.js; OpenArc picks up changes there at once.
Supported header keys: @name @namespace @version @description @match @exclude-match @include @exclude (globs)
@run-at @inject-into @noframes. GM_* APIs, @require and @resource aren't available.
";

pub(crate) const THEMES_USAGE: &str =
    "openarc themes: themes for OpenArc's own interface, JSON files in the config folder's themes/.

  themes list [--json]     The theme files, the one in use and what it left out
  themes use <name>        Draw the interface with themes/<name>.json (writes \"theme\" in config.json)
  themes use default       Go back to OpenArc's own look

A theme sets colour roles for dark and light, type (family, scale, rowSize), metrics (rowHeight, rowSpacing,
rowRadius, sidebarWidth), layout (hide: navigationButtons, profile, spaces, library; addressField: sidebar or
toolbar) and icons (SF Symbol to SF Symbol). Changes to the files apply at once.
";

pub(crate) const PLUGINS_USAGE: &str =
    "openarc plugins: plugins in the config folder's plugins/<name>/ (plugin.json and a JavaScript main).

  plugins list [--json]          Each plugin, whether it is on and running, what it adds and asks for
  plugins enable <name>          Turn one on; OpenArc asks you to approve what it may do first
  plugins disable <name>         Turn one off; everything it added goes at once
  plugins run <name> <command>   Run one of its commands, as the command bar does

A plugin's main runs in its own sandboxed process with no network or files of its own; each thing it asks for
is checked against its plugin.json.
";

/// `openarc plugins …`.
pub(crate) fn plugins(arguments: &[String]) -> CoreAgentCliCommand {
    let json = arguments.iter().any(|argument| argument == "--json");
    let words = positional(arguments, &[]);
    let name = |index: usize| words.get(index).map(|name| Value::from(name.as_str()));
    match words.first().map(String::as_str) {
        None | Some("help" | "--help" | "-h") => CoreAgentCliCommand::Print { text: PLUGINS_USAGE.to_owned() },
        Some("list") => request("plugins.list", Map::new(), json),
        Some(action @ ("enable" | "disable")) => match name(1) {
            Some(name) => request(&format!("plugins.{action}"), Map::from_iter([("name".to_owned(), name)]), json),
            None => failure(format!("plugins {action} needs a plugin's name.")),
        },
        Some("run") => match (name(1), name(2)) {
            (Some(name), Some(command)) => request(
                "plugins.run",
                Map::from_iter([("name".to_owned(), name), ("command".to_owned(), command)]),
                json,
            ),
            _ => failure("plugins run needs a plugin's name and one of its commands."),
        },
        Some(other) => failure(format!("Unknown plugins command {other}.\n\n{PLUGINS_USAGE}")),
    }
}

/// `openarc themes …`.
pub(crate) fn themes(arguments: &[String]) -> CoreAgentCliCommand {
    let json = arguments.iter().any(|argument| argument == "--json");
    let words = positional(arguments, &[]);
    match words.first().map(String::as_str) {
        None | Some("help" | "--help" | "-h") => CoreAgentCliCommand::Print { text: THEMES_USAGE.to_owned() },
        Some("list") => request("themes.list", Map::new(), json),
        Some("use") => {
            let Some(name) = words.get(1) else { return failure("themes use needs a theme's name, or default.") };
            let value = if name == "default" { Value::Null } else { name.as_str().into() };
            request("themes.use", Map::from_iter([("name".to_owned(), value)]), json)
        }
        Some(other) => failure(format!("Unknown themes command {other}.\n\n{THEMES_USAGE}")),
    }
}

fn flag_value<'a>(arguments: &'a [String], flag: &str) -> Option<&'a str> {
    arguments
        .iter()
        .position(|argument| argument == flag)
        .and_then(|index| arguments.get(index + 1))
        .map(String::as_str)
}

fn positional(arguments: &[String], with_values: &[&str]) -> Vec<String> {
    let mut rest = Vec::new();
    let mut index = 0;
    while index < arguments.len() {
        let argument = &arguments[index];
        if with_values.contains(&argument.as_str()) {
            index += 2;
            continue;
        }
        if !argument.starts_with("--") {
            rest.push(argument.clone());
        }
        index += 1;
    }
    rest
}

fn request(method: &str, params: Map<String, Value>, json: bool) -> CoreAgentCliCommand {
    request_with_paths(method, params, json, Vec::new())
}

pub(crate) fn request_with_paths(
    method: &str,
    params: Map<String, Value>,
    json: bool,
    path_keys: Vec<String>,
) -> CoreAgentCliCommand {
    CoreAgentCliCommand::Request {
        method: method.to_owned(),
        params: Value::Object(params).to_string(),
        json,
        show_diff: false,
        path_keys,
    }
}

fn failure(message: impl Into<String>) -> CoreAgentCliCommand {
    CoreAgentCliCommand::Failure { message: message.into() }
}

/// `openarc scripts …`.
pub(crate) fn scripts(arguments: &[String]) -> CoreAgentCliCommand {
    let json = arguments.iter().any(|argument| argument == "--json");
    let words = positional(arguments, &["--match", "--name", "--url"]);
    let rest = words.get(1..).unwrap_or_default().to_vec();
    match words.first().map(String::as_str) {
        None | Some("help" | "--help" | "-h") => CoreAgentCliCommand::Print { text: SCRIPTS_USAGE.to_owned() },
        Some("new") => {
            let Some(path) = rest.first() else { return failure("scripts new needs a file name.") };
            let mut matches = Vec::new();
            let mut index = 0;
            while index < arguments.len() {
                if arguments[index] == "--match"
                    && let Some(pattern) = arguments.get(index + 1)
                {
                    matches.push(pattern.clone());
                    index += 1;
                }
                index += 1;
            }
            let file = path.rsplit('/').next().unwrap_or(path);
            let stem = file.split('.').next().unwrap_or(file);
            let name = if stem.is_empty() { "My script" } else { stem };
            CoreAgentCliCommand::WriteFile { path: path.clone(), contents: userscripts::template(name, &matches) }
        }
        Some(action @ ("install" | "test")) => {
            let Some(path) = rest.first() else { return failure(format!("scripts {action} needs a script file.")) };
            CoreAgentCliCommand::Script {
                install: action == "install",
                path: path.clone(),
                name: flag_value(arguments, "--name").map(str::to_owned),
                url: flag_value(arguments, "--url").map(str::to_owned),
                json,
            }
        }
        Some("list") => request("scripts.list", Map::new(), json),
        Some("uninstall" | "remove") => {
            let Some(name) = rest.first() else { return failure("scripts uninstall needs a script's name.") };
            request("scripts.uninstall", Map::from_iter([("name".to_owned(), name.as_str().into())]), json)
        }
        Some(other) => failure(format!("Unknown scripts command {other}.\n\n{SCRIPTS_USAGE}")),
    }
}

/// How `openarc scripts install` and `test` prepare a script before sending it.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreAgentScriptPlan {
    /// The header's problem, when the file can't be a userscript.
    pub error: Option<String>,
    pub needs_bundling: bool,
    /// esbuild's arguments, the entry file first.
    pub bundler_arguments: Vec<String>,
}

#[uniffi::export(name = "core_agent_cli_script_plan")]
pub fn script_plan(path: String, source: String) -> CoreAgentScriptPlan {
    if let Err(error) = userscripts::parse_metadata(&source, "script") {
        return CoreAgentScriptPlan { error: Some(error), needs_bundling: false, bundler_arguments: Vec::new() };
    }
    CoreAgentScriptPlan {
        error: None,
        needs_bundling: userscripts::needs_bundling(&path, &source),
        bundler_arguments: userscripts::bundler_arguments(&path),
    }
}

/// The text to send: the header as written, then the bundle (or the code in a scope of its own).
#[uniffi::export(name = "core_agent_cli_script_source")]
pub fn script_source(source: String, bundled: Option<String>) -> String {
    userscripts::installed_source(&source, bundled.as_deref()).unwrap_or(source)
}

fn text(value: &Value, key: &str) -> String {
    match value.get(key) {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    }
}

fn strings(value: &Value, key: &str) -> Vec<String> {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default()
}

fn warning_lines(value: &Value) -> String {
    strings(value, "warnings").iter().map(|warning| format!("  warning: {warning}\n")).collect()
}

fn status_lines(value: &Value) -> String {
    let Some(engines) = value.get("status").and_then(Value::as_object) else { return String::new() };
    engines.iter().map(|(place, state)| format!("  {place}: {}\n", state.as_str().unwrap_or_default())).collect()
}

/// Readable output for the customizing methods, or `None` for other methods.
pub(crate) fn output(method: &str, value: &Value) -> Option<String> {
    match method {
        "scripts.list" => {
            let mut out = format!("{}\n", text(value, "folder"));
            for script in value.get("scripts").and_then(Value::as_array).into_iter().flatten() {
                out += &format!(
                    "{}\t{}\t{}\t{}\n",
                    text(script, "slug"),
                    text(script, "name"),
                    text(script, "runAt"),
                    strings(script, "patterns").join(" ")
                );
                out += &warning_lines(script);
            }
            for problem in value.get("problems").and_then(Value::as_array).into_iter().flatten() {
                out += &format!("problem: {}: {}\n", text(problem, "file"), text(problem, "message"));
            }
            out += &status_lines(value);
            Some(out)
        }
        "themes.list" | "themes.use" => {
            let active = text(value, "active");
            let mut out = format!("{}\n", text(value, "folder"));
            for name in strings(value, "themes") {
                out += &format!("{} {name}\n", if name == active { "*" } else { " " });
            }
            if active.is_empty() {
                out += "Using OpenArc's own look\n";
            }
            for problem in strings(value, "problems") {
                out += &format!("problem: {problem}\n");
            }
            Some(out)
        }
        "plugins.list" => {
            let mut out = format!("{}\n", text(value, "folder"));
            for plugin in value.get("plugins").and_then(Value::as_array).into_iter().flatten() {
                let state = if plugin.get("running") == Some(&Value::Bool(true)) {
                    "running"
                } else if plugin.get("enabled") == Some(&Value::Bool(true)) {
                    "on"
                } else {
                    "off"
                };
                out += &format!(
                    "{}\t{}\t{}\t{state}\n",
                    text(plugin, "name"),
                    text(plugin, "title"),
                    text(plugin, "version")
                );
                let problem = text(plugin, "problem");
                if !problem.is_empty() {
                    out += &format!("  problem: {problem}\n");
                }
            }
            Some(out)
        }
        "scripts.install" => Some(format!(
            "Installed {} as {}\n{}{}",
            text(value, "name"),
            text(value, "path"),
            warning_lines(value),
            status_lines(value)
        )),
        "scripts.uninstall" => Some(format!("Removed {}\n{}", text(value, "path"), status_lines(value))),
        "scripts.test" => {
            let mut out = format!(
                "{} on {}\n",
                if value.get("ran") == Some(&Value::Bool(true)) { "Ran" } else { "Didn't run" },
                text(value, "url")
            );
            if value.get("matches") == Some(&Value::Bool(false)) {
                out += "  the script's @match and @include rules don't take this address\n";
            }
            for line in strings(value, "logs") {
                out += &format!("  log: {line}\n");
            }
            for line in strings(value, "errors") {
                out += &format!("  error: {line}\n");
            }
            out += &warning_lines(value);
            Some(out)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arguments(text: &str) -> Vec<String> {
        text.split(' ').map(str::to_owned).collect()
    }

    #[test]
    fn scripts_commands() {
        match scripts(&arguments("new hide.user.js --match https://a.test/* --match https://b.test/*")) {
            CoreAgentCliCommand::WriteFile { path, contents } => {
                assert_eq!(path, "hide.user.js");
                assert!(contents.contains("// @name        hide\n"));
                assert!(contents.contains("// @match       https://b.test/*\n"));
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(
            scripts(&arguments("install a.ts --name Mine --json")),
            CoreAgentCliCommand::Script {
                install: true,
                path: "a.ts".into(),
                name: Some("Mine".into()),
                url: None,
                json: true
            }
        );
        assert!(matches!(
            scripts(&arguments("test a.user.js --url https://x.test/")),
            CoreAgentCliCommand::Script { install: false, url: Some(_), .. }
        ));
        assert!(
            matches!(scripts(&arguments("list")), CoreAgentCliCommand::Request { method, .. } if method == "scripts.list")
        );
        assert!(
            matches!(scripts(&arguments("uninstall hide")), CoreAgentCliCommand::Request { method, params, .. } if method == "scripts.uninstall" && params.contains("hide"))
        );
        assert!(matches!(scripts(&arguments("install")), CoreAgentCliCommand::Failure { .. }));
        assert!(matches!(scripts(&[]), CoreAgentCliCommand::Print { .. }));
        assert!(matches!(
            crate::command(arguments("--json scripts list")),
            CoreAgentCliCommand::Request { json: true, .. }
        ));
    }

    #[test]
    fn plans_and_sources() {
        let source = "// ==UserScript==\n// @match https://a.test/*\n// ==/UserScript==\nimport x from './x';\nx();\n";
        let plan = script_plan("a.user.js".into(), source.into());
        assert!(plan.needs_bundling);
        assert_eq!(plan.bundler_arguments[0], "a.user.js");
        assert!(script_plan("a.js".into(), "x()".into()).error.is_some());
        let sent = script_source(source.into(), Some("(()=>{x()})();".into()));
        assert!(sent.starts_with("// ==UserScript==") && sent.ends_with("(()=>{x()})();\n"));
    }

    #[test]
    fn themes_commands() {
        assert!(
            matches!(themes(&arguments("use nord")), CoreAgentCliCommand::Request { method, params, .. } if method == "themes.use" && params.contains("nord"))
        );
        assert!(
            matches!(themes(&arguments("use default")), CoreAgentCliCommand::Request { params, .. } if params.contains("null"))
        );
        assert!(matches!(
            crate::command(arguments("--json themes list")),
            CoreAgentCliCommand::Request { json: true, .. }
        ));
        let value: Value =
            serde_json::from_str(r#"{"folder":"/c/themes","themes":["a","nord"],"active":"nord","problems":["x"]}"#)
                .unwrap();
        assert_eq!(output("themes.list", &value).unwrap(), "/c/themes\n  a\n* nord\nproblem: x\n");
    }

    #[test]
    fn plugins_commands() {
        assert!(
            matches!(plugins(&arguments("enable example")), CoreAgentCliCommand::Request { method, .. } if method == "plugins.enable")
        );
        assert!(
            matches!(plugins(&arguments("run example hello")), CoreAgentCliCommand::Request { method, params, .. } if method == "plugins.run" && params.contains("hello"))
        );
        assert!(matches!(plugins(&arguments("run example")), CoreAgentCliCommand::Failure { .. }));
        let value: Value = serde_json::from_str(r#"{"folder":"/c/plugins","plugins":[{"name":"a","title":"A","version":"1","running":true,"problem":null},{"name":"b","title":"B","version":"2","enabled":false,"problem":"bad"}]}"#).unwrap();
        assert_eq!(
            output("plugins.list", &value).unwrap(),
            "/c/plugins\na\tA\t1\trunning\nb\tB\t2\toff\n  problem: bad\n"
        );
    }

    #[test]
    fn readable_output() {
        let value: Value = serde_json::from_str(r#"{"folder":"/c/scripts","scripts":[{"slug":"a","name":"A","runAt":"document_end","patterns":["https://a.test/*"],"warnings":["w"]}],"problems":[{"file":"b.user.js","message":"bad"}],"status":{"Default":"loaded"}}"#).unwrap();
        let out = output("scripts.list", &value).unwrap();
        assert_eq!(
            out,
            "/c/scripts\na\tA\tdocument_end\thttps://a.test/*\n  warning: w\nproblem: b.user.js: bad\n  Default: loaded\n"
        );
        let test: Value =
            serde_json::from_str(r#"{"ran":true,"url":"https://a.test/","logs":["hi"],"errors":[],"matches":true}"#)
                .unwrap();
        assert_eq!(output("scripts.test", &test).unwrap(), "Ran on https://a.test/\n  log: hi\n");
        assert!(output("tabs", &value).is_none());
    }
}
