//! `script/mobile_ui.sh`: OpenArc's iOS and Android interface for agents and checks, as `openarc ui` is for the
//! desktop. A Debug app in a simulator tells its controls and takes touches (`Sources/BrowseriOS/Check`,
//! `Android/check`); everything else, from naming a control to waiting for it, is here, once for both.

mod act;
mod command;
mod device;
mod tree;

use std::{
    collections::HashMap,
    io::Read,
    path::{Path, PathBuf},
    process::ExitCode,
};

use serde_json::Value;

use act::{Checker, printed};
use command::{Command, Step};
use device::{Launch, Session};

const USAGE: &str = include_str!("usage.txt");

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match run(&arguments) {
        Ok((text, failed)) => {
            print!("{text}");
            ExitCode::from(u8::from(failed))
        }
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

/// What to print, and whether a step of a file failed.
fn run(arguments: &[String]) -> Result<(String, bool), String> {
    let mut arguments = arguments.to_vec();
    let mut name = std::env::var("OPENARC_MOBILE_ON").ok().filter(|name| !name.is_empty());
    if let Some(index) = arguments.iter().position(|argument| argument == "--on") {
        arguments.remove(index);
        if index >= arguments.len() {
            return Err("--on needs a name.".into());
        }
        name = Some(arguments.remove(index));
    }
    let root = root()?;
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let done = |text: String| Ok((text, false));
    match words.as_slice() {
        [] | ["help" | "--help" | "-h"] => done(USAGE.to_owned()),
        ["launch", ..] => {
            let session = device::launch(&root, &Launch::parse(&arguments[1..])?)?;
            Checker { app: &session, shown: std::collections::HashMap::default() }.start()?;
            done(format!("{} runs on {}\n", session.name, session.title))
        }
        ["status"] => {
            let lines: String = device::sessions(&root)
                .iter()
                .map(|session| {
                    let state = if session.is_running() { "runs" } else { "does not answer" };
                    format!("{}  {}  {state}\n", session.name, session.title)
                })
                .collect();
            done(if lines.is_empty() { "No app runs.\n".to_owned() } else { lines })
        }
        ["stop", rest @ ..] => {
            let delete = rest.contains(&"--delete");
            let sessions = match &name {
                Some(name) => vec![device::session(&root, Some(name))?],
                None => device::sessions(&root),
            };
            for session in sessions {
                session.stop(delete)?;
            }
            done(String::new())
        }
        ["logs", rest @ ..] => {
            let lines =
                rest.first().map_or(Ok(80), |count| count.parse()).map_err(|_| "logs takes a number of lines.")?;
            done(device::session(&root, name.as_deref())?.logs(lines)?)
        }
        ["run" | "ui", "run", files @ ..] | ["run", files @ ..] => {
            let session = device::session(&root, name.as_deref())?;
            let json = files.contains(&"--json");
            let here = Checker { app: &session, shown: HashMap::new() }.here()?;
            let mut steps = Vec::new();
            for file in files.iter().filter(|file| **file != "--json") {
                steps.extend(command::steps(&text(file)?, &here).map_err(|error| format!("{file}: {error}"))?);
            }
            play(session, &steps, json)
        }
        _ => {
            let command = command::parse(&arguments)?;
            let mut session = device::session(&root, name.as_deref())?;
            let shown = std::mem::take(&mut session.shown);
            let mut checker = Checker { app: &session, shown };
            let answer = checker.run(&command);
            let shown = checker.shown;
            session.shown = shown;
            session.save()?;
            done(print(&command, &answer?))
        }
    }
}

fn play(mut session: Session, steps: &[Step], json: bool) -> Result<(String, bool), String> {
    if steps.is_empty() {
        return Err("run needs a file of commands; - reads them from standard input.".into());
    }
    let shown = std::mem::take(&mut session.shown);
    let mut checker = Checker { app: &session, shown };
    let answers = checker.run_steps(steps);
    let shown = checker.shown;
    session.shown = shown;
    session.save()?;
    let failed = openarc_agent_cli::ui::run_failed("ui.run", &answers);
    Ok((openarc_agent_cli::output("ui.run".into(), answers.to_string(), json, false), failed))
}

fn text(file: &str) -> Result<String, String> {
    if file == "-" {
        let mut text = String::new();
        std::io::stdin().read_to_string(&mut text).map_err(|error| error.to_string())?;
        return Ok(text);
    }
    std::fs::read_to_string(file).map_err(|error| format!("{file} could not be read: {error}."))
}

fn print(command: &Command, answer: &Value) -> String {
    openarc_agent_cli::output(printed(&command.method), answer.to_string(), command.json, false)
}

/// The checkout: the script names it, and its devices and builds go by it.
fn root() -> Result<PathBuf, String> {
    let named = std::env::var("OPENARC_ROOT").map(PathBuf::from);
    let root = named.unwrap_or_else(|_| Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."));
    root.canonicalize().map_err(|error| format!("{}: {error}", root.display()))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn answers_print_as_the_desktops_tool_prints_them() {
        let printed = |method: &str, answer: Value| {
            print(&Command { method: method.into(), params: Default::default(), json: false }, &answer)
        };
        let tabs = json!([{"id": "a", "title": "One", "url": "https://one.test/", "selected": true}]);
        assert_eq!(printed("tabs", tabs), "* a\tOne\thttps://one.test/\n");
        assert_eq!(printed("eval", json!({"value": "Two"})), "Two\n");
        assert_eq!(printed("page-wait", json!({"found": "the page"})), "the page\n");
        assert_eq!(printed("swipe", json!({"changes": "+ button \"A\""})), "+ button \"A\"\n");
    }

    #[test]
    fn the_help_names_every_command() {
        for name in ["snapshot", "swipe", "pinch", "reveal", "leave", "appearance", "eval", "launch", "run", "coverage"]
        {
            assert!(USAGE.contains(name), "{name}");
        }
    }
}
