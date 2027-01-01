//! A command line, or a line of a file, as what to ask. The commands `openarc ui` has are read by the desktop tool's
//! own parser, so both take the same words; touches, the browser's tabs and the device are this tool's.

use openarc_agent_cli::{CoreAgentCliCommand, words};
use serde_json::{Map, Value, json};

pub type Params = Map<String, Value>;

#[derive(Clone, Debug, PartialEq)]
pub struct Command {
    pub method: String,
    pub params: Params,
    pub json: bool,
}

/// A line of a file.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub line: String,
    /// `! click …`: it passes when the command is refused.
    pub refused: bool,
    pub command: Command,
}

/// What the desktop's parser reads.
const SHARED: [&str; 13] = [
    "snapshot", "find", "windows", "wait", "expect", "coverage", "click", "rclick", "dblclick", "fill", "press",
    "scroll", "drag",
];
/// What `measure` reads of a control's frame.
const SIDES: [&str; 6] = ["left", "right", "top", "bottom", "width", "height"];
const SWIPES: [&str; 6] = ["left", "right", "up", "down", "from-left-edge", "from-right-edge"];

/// The words of a command, without the program's name.
pub fn parse(arguments: &[String]) -> Result<Command, String> {
    let mut arguments = arguments;
    for prefix in ["openarc", "ui"] {
        if let [first, rest @ ..] = arguments
            && first == prefix
        {
            arguments = rest;
        }
    }
    let Some((name, rest)) = arguments.split_first() else { return Err("Name a command; --help lists them.".into()) };
    let page = rest.iter().any(|word| ["--text", "--url", "--js"].contains(&word.as_str()));
    if name == "wait" && page {
        return page_wait(rest);
    }
    if name == "hover" {
        return Err("A finger does not hover.".into());
    }
    if SHARED.contains(&name.as_str()) {
        return shared(arguments);
    }
    let mut options = Options::take(rest)?;
    let mut params = std::mem::take(&mut options.params);
    let words = &options.words;
    match name.as_str() {
        "tap" | "touch" => {
            let mut touches = Vec::new();
            for touch in words.split(|word| word == "--then") {
                let mut fingers = Vec::new();
                for finger in touch.split(|word| word == "+") {
                    let path = finger.iter().map(|word| point(word)).collect::<Result<Vec<_>, _>>()?;
                    if path.is_empty() {
                        return Err(format!("{name} needs a point: 200,400."));
                    }
                    fingers.push(Value::from(path));
                }
                touches.push(Value::from(fingers));
            }
            let next = touches.split_off(1);
            params.insert("fingers".into(), touches.remove(0));
            if !next.is_empty() {
                params.insert("then".into(), next.into());
            }
        }
        "swipe" => {
            let Some((direction, target)) = words.split_first() else {
                return Err(format!("swipe needs {}.", SWIPES.join(", ")));
            };
            if !SWIPES.contains(&direction.as_str()) {
                return Err(format!("swipe goes {}, not {direction}.", SWIPES.join(", ")));
            }
            params.insert("to".into(), direction.as_str().into());
            insert_target(&mut params, target);
        }
        "pinch" => {
            let Some((way @ ("in" | "out"), target)) = words.split_first().map(|(way, rest)| (way.as_str(), rest))
            else {
                return Err("pinch goes in or out.".into());
            };
            params.insert("to".into(), way.into());
            insert_target(&mut params, target);
        }
        "reveal" => {
            if words.is_empty() {
                return Err("reveal needs a control.".into());
            }
            insert_target(&mut params, words);
        }
        "measure" => {
            let parts: Vec<&[String]> =
                words.chunk_by(|_, word| !SIDES.contains(&word.as_str())).filter(|part| part.len() > 1).collect();
            let count = parts.iter().map(|part| part.len()).sum::<usize>();
            if !(1..=2).contains(&parts.len()) || count != words.len() || !SIDES.contains(&words[0].as_str()) {
                return Err(format!("measure needs a side ({}) and a control, once or twice.", SIDES.join(", ")));
            }
            let parts = parts.iter().map(|part| json!([part[0], target(&part[1..])]));
            params.insert("parts".into(), parts.collect());
            if let Some(wanted) = params.get("is").and_then(Value::as_str) {
                range(wanted).ok_or_else(|| format!("{wanted} is no length: write 20 or 8..24."))?;
            }
        }
        "pixel" => {
            params.insert("point".into(), point(one(name, words, "a point")?)?);
            if let Some(wanted) = params.get("is").and_then(Value::as_str) {
                color(wanted).ok_or_else(|| format!("{wanted} is no color: write #1e90ff."))?;
            }
        }
        "page-tap" => drop(params.insert("selector".into(), one(name, words, "a CSS selector")?.into())),
        "rotate" => drop(params.insert("to".into(), one(name, words, "portrait or landscape")?.into())),
        "appearance" => match one(name, words, "light or dark")? {
            to @ ("light" | "dark") => drop(params.insert("to".into(), to.into())),
            other => return Err(format!("appearance is light or dark, not {other}.")),
        },
        "relaunch" => {
            if !words.is_empty() {
                return Err("relaunch takes nothing.".into());
            }
        }
        "leave" => {
            let seconds = words.first().map_or(Ok(1.), |word| word.parse::<f64>());
            params.insert("seconds".into(), seconds.map_err(|_| "leave takes seconds.")?.into());
        }
        "screenshot" | "shot" => {
            if let Some(path) = words.first() {
                params.insert("path".into(), path.as_str().into());
            }
            return Ok(Command { method: "screenshot".into(), params, json: options.json });
        }
        "tabs" => {}
        "open" | "navigate" => drop(params.insert("url".into(), one(name, words, "an address")?.into())),
        "close" | "select" => drop(params.insert("tab".into(), one(name, words, "a tab's id")?.into())),
        "eval" => {
            if words.is_empty() {
                return Err("eval needs JavaScript.".into());
            }
            params.insert("script".into(), words.join(" ").into());
        }
        _ => return Err(format!("Unknown command {name}; --help lists them.")),
    }
    Ok(Command { method: name.clone(), params, json: options.json })
}

fn shared(arguments: &[String]) -> Result<Command, String> {
    // How long a finger rests first, and moves: the desktop's drag has neither.
    let mut extra = Params::new();
    let mut kept = vec!["ui".to_owned()];
    let mut remaining = arguments.iter();
    while let Some(word) = remaining.next() {
        match word.as_str() {
            "--hold" if arguments[0] == "drag" => {
                drop(extra.insert("hold".into(), milliseconds("--hold", remaining.next())?.into()));
            }
            "--ms" if arguments[0] == "drag" => {
                drop(extra.insert("duration".into(), milliseconds("--ms", remaining.next())?.into()));
            }
            _ => kept.push(word.clone()),
        }
    }
    match openarc_agent_cli::command(kept) {
        CoreAgentCliCommand::Request { method, params, json, .. } => {
            let mut params: Params = serde_json::from_str(&params).map_err(|error| error.to_string())?;
            params.extend(extra);
            Ok(Command { method: method.trim_start_matches("ui.").to_owned(), params, json })
        }
        CoreAgentCliCommand::Failure { message } => Err(message),
        _ => Err("Not a command here.".into()),
    }
}

fn page_wait(words: &[String]) -> Result<Command, String> {
    let mut params = Params::new();
    let mut json = false;
    let mut words = words.iter();
    while let Some(word) = words.next() {
        match word.as_str() {
            "--json" => json = true,
            "--ms" => drop(params.insert("ms".into(), number("--ms", words.next())?.into())),
            "--text" | "--url" | "--js" => {
                let value = words.next().ok_or_else(|| format!("{word} needs a value."))?;
                params.insert(word[2..].to_owned(), value.as_str().into());
            }
            other => return Err(format!("Unexpected {other}.")),
        }
    }
    Ok(Command { method: "page-wait".into(), params, json })
}

fn insert_target(params: &mut Params, words: &[String]) {
    if !words.is_empty() {
        params.insert("target".into(), target(words).into());
    }
}

fn target(words: &[String]) -> String {
    match words {
        // `button "New Tab"` came as two words.
        [role, name] => format!("{role} \"{}\"", name.trim_matches('"')),
        words => words.join(" "),
    }
}

/// `20`, which half a point more or less still is, or `8..24`.
pub fn range(text: &str) -> Option<(f64, f64)> {
    match text.split_once("..") {
        Some((from, to)) => from.parse().ok().zip(to.parse().ok()),
        None => text.parse::<f64>().ok().map(|number| (number - 0.5, number + 0.5)),
    }
}

/// `#1e90ff` as its three parts.
pub fn color(text: &str) -> Option<[u8; 3]> {
    let digits = text.strip_prefix('#').filter(|digits| digits.len() == 6 && digits.is_ascii())?;
    let part = |index: usize| u8::from_str_radix(&digits[index..index + 2], 16).ok();
    Some([part(0)?, part(2)?, part(4)?])
}

fn one<'a>(command: &str, words: &'a [String], what: &str) -> Result<&'a str, String> {
    match words {
        [word] => Ok(word),
        _ => Err(format!("{command} takes {what}.")),
    }
}

/// A point as the app takes it, or with a share of the screen, `50%`, which only the shown screen settles.
fn point(word: &str) -> Result<Value, String> {
    let one = |text: &str| match text.strip_suffix('%') {
        Some(share) => share.parse::<f64>().ok().map(|_| json!(text)),
        None => text.parse::<f64>().ok().map(Value::from),
    };
    let both = word.split_once(',').and_then(|(x, y)| one(x).zip(one(y)));
    both.map(|(x, y)| json!([x, y])).ok_or_else(|| format!("{word} is no point: write 200,400 or 50%,10%."))
}

fn number(option: &str, word: Option<&String>) -> Result<f64, String> {
    word.and_then(|word| word.parse::<f64>().ok())
        .filter(|number| number.is_finite() && *number >= 0.)
        .ok_or_else(|| format!("{option} needs a number."))
}

/// An option in milliseconds as the app takes it, in seconds.
fn milliseconds(option: &str, word: Option<&String>) -> Result<f64, String> {
    Ok((number(option, word)? / 1000.).min(30.))
}

#[derive(Default)]
struct Options {
    words: Vec<String>,
    params: Params,
    json: bool,
}

impl Options {
    fn take(arguments: &[String]) -> Result<Self, String> {
        let mut options = Self::default();
        let mut arguments = arguments.iter();
        while let Some(argument) = arguments.next() {
            let params = &mut options.params;
            match argument.as_str() {
                "--json" => options.json = true,
                "--up" => drop(params.insert("up".into(), true.into())),
                "--no-changes" => drop(params.insert("changes".into(), false.into())),
                "--annotate" => return Err("--annotate is the desktop's; `snapshot` lists the refs.".into()),
                "--hold" => drop(params.insert("hold".into(), milliseconds(argument, arguments.next())?.into())),
                "--ms" => drop(params.insert("duration".into(), milliseconds(argument, arguments.next())?.into())),
                "--after" => drop(params.insert("after".into(), milliseconds(argument, arguments.next())?.into())),
                "--taps" => drop(params.insert("count".into(), number(argument, arguments.next())?.into())),
                "--in" | "--element" | "--is" => {
                    let value = arguments.next().ok_or_else(|| format!("{argument} needs a value."))?;
                    params.insert(argument[2..].to_owned(), value.as_str().into());
                }
                _ => options.words.push(argument.clone()),
            }
        }
        Ok(options)
    }
}

/// A line's words. JavaScript that is not in quotes as a whole keeps the quotes of its own, as in
/// `eval document.querySelector('#name').value --is Ada`.
fn line_words(line: &str) -> Result<Vec<String>, String> {
    let script = line.strip_prefix("eval ").map(str::trim).filter(|script| !script.starts_with(['"', '\'']));
    let Some(script) = script else { return words(line) };
    let end = script.find(" --is ").or_else(|| script.find(" --json")).unwrap_or(script.len());
    let mut all = vec!["eval".to_owned(), script[..end].to_owned()];
    all.extend(words(&script[end..])?);
    Ok(all)
}

/// The commands of a file. A word in front keeps a line to where it holds: `ios:`, `android:`, `phone:`, `tablet:`, or two
/// of them. `here` is what this app runs on.
pub fn steps(text: &str, here: &[&str]) -> Result<Vec<Step>, String> {
    let mut steps = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut line = line;
        let mut holds = true;
        while let Some((place @ ("ios" | "android" | "phone" | "tablet"), rest)) = line.split_once(": ") {
            holds &= here.contains(&place);
            line = rest.trim();
        }
        if !holds {
            continue;
        }
        let (refused, command) = line.strip_prefix("! ").map_or((false, line), |command| (true, command));
        let command = parse(&line_words(command)?).map_err(|message| format!("{line}: {message}"))?;
        steps.push(Step { line: line.to_owned(), refused, command });
    }
    if steps.is_empty() { Err("The file has no commands.".into()) } else { Ok(steps) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(line: &str) -> Value {
        match parse(&words(line).unwrap()) {
            Ok(command) => json!([command.method, command.params]),
            Err(message) => json!(message),
        }
    }

    #[test]
    fn commands_read_as_on_the_desktop() {
        for (line, want) in [
            ("ui click button \"New Tab\"", json!(["click", {"target": "button \"New Tab\""}])),
            ("click browser.newTab --no-changes", json!(["click", {"target": "browser.newTab", "changes": false}])),
            ("snapshot -i", json!(["snapshot", {"interactive": true}])),
            ("drag a.b 0,-40 --hold 600", json!(["drag", {"target": "a.b", "to": "0,-40", "hold": 0.6}])),
            ("drag a.b 0,300 --ms 120", json!(["drag", {"target": "a.b", "to": "0,300", "duration": 0.12}])),
            ("openarc open https://a.test/", json!(["open", {"url": "https://a.test/"}])),
            ("wait a.b --gone", json!(["wait", {"target": "a.b", "gone": true}])),
            ("wait --url /two --ms 500", json!(["page-wait", {"url": "/two", "ms": 500.0}])),
            ("hover a.b", json!("A finger does not hover.")),
            ("jump", json!("Unknown command jump; --help lists them.")),
        ] {
            assert_eq!(parsed(line), want, "{line}");
        }
    }

    #[test]
    fn fingers_have_their_own_commands() {
        for (line, want) in [
            ("tap 10,20", json!(["tap", {"fingers": [[[10.0, 20.0]]]}])),
            (
                "touch 10,20 30,40 + 5,6 --hold 500 --ms 200",
                json!(["touch", {"fingers": [[[10.0, 20.0], [30.0, 40.0]], [[5.0, 6.0]]], "hold": 0.5, "duration": 0.2}]),
            ),
            (
                "tap 10%,20 --then 30,40 --after 120",
                json!(["tap", {"fingers": [[["10%", 20.0]]], "then": [[[[30.0, 40.0]]]], "after": 0.12}]),
            ),
            (
                "touch 1,9 1,2 --then 3,9 3,2 --then 5,6 --ms 80",
                json!(["touch", {
                    "fingers": [[[1.0, 9.0], [1.0, 2.0]]],
                    "then": [[[[3.0, 9.0], [3.0, 2.0]]], [[[5.0, 6.0]]]],
                    "duration": 0.08,
                }]),
            ),
            ("tap 1,2 --then", json!("tap needs a point: 200,400.")),
            ("swipe from-left-edge", json!(["swipe", {"to": "from-left-edge"}])),
            ("swipe left row Mail", json!(["swipe", {"to": "left", "target": "row \"Mail\""}])),
            ("pinch out browser.page", json!(["pinch", {"to": "out", "target": "browser.page"}])),
            ("reveal browser.settings.about --in browser.settingsList", {
                json!(["reveal", {"target": "browser.settings.about", "in": "browser.settingsList"}])
            }),
            ("tap 50%,10", json!(["tap", {"fingers": [[["50%", 10.0]]]}])),
            ("measure left row Mail left row \"In Box\" --is 20", {
                json!(["measure", {"parts": [["left", "row \"Mail\""], ["left", "row \"In Box\""]], "is": "20"}])
            }),
            ("measure width browser.page", json!(["measure", {"parts": [["width", "browser.page"]]}])),
            (
                "measure left",
                json!("measure needs a side (left, right, top, bottom, width, height) and a control, once or twice."),
            ),
            ("measure top a.b --is x", json!("x is no length: write 20 or 8..24.")),
            ("pixel 50%,1 --is #0a0b0c", json!(["pixel", {"point": ["50%", 1.0], "is": "#0a0b0c"}])),
            ("pixel 1,1 --is red", json!("red is no color: write #1e90ff.")),
            ("tap 10", json!("10 is no point: write 200,400 or 50%,10%.")),
            ("tap", json!("tap needs a point: 200,400.")),
            ("swipe away", json!("swipe goes left, right, up, down, from-left-edge, from-right-edge, not away.")),
        ] {
            assert_eq!(parsed(line), want, "{line}");
        }
    }

    #[test]
    fn a_page_is_touched_and_asked_by_selector_and_script() {
        for (line, want) in [
            ("page-tap #next", json!(["page-tap", {"selector": "#next"}])),
            ("page-tap \"ul > li\"", json!(["page-tap", {"selector": "ul > li"}])),
            ("page-tap", json!("page-tap takes a CSS selector.")),
        ] {
            assert_eq!(parsed(line), want, "{line}");
        }
        for (line, script, is) in [
            ("eval \"scrollY > 200\" --is true", "scrollY > 200", Some("true")),
            ("eval a('#b').id + ' ' + \"c\" --is \"b c\"", "a('#b').id + ' ' + \"c\"", Some("b c")),
            ("eval scrollY", "scrollY", None),
        ] {
            let params = &steps(line, &["ios"]).unwrap()[0].command.params;
            assert_eq!(params["script"], script);
            assert_eq!(params.get("is").and_then(Value::as_str), is, "{line}");
        }
    }

    #[test]
    fn a_file_keeps_lines_to_where_they_hold() {
        let text =
            "# start\nclick @u1\nios: rotate landscape\nandroid: press Back\n! click @u2\nios: tablet: click @u3\n";
        let lines =
            |here: &[&str]| steps(text, here).unwrap().into_iter().map(|step| (step.line, step.refused)).collect();
        let ios: Vec<(String, bool)> = lines(&["ios", "phone"]);
        assert_eq!(ios[1], ("rotate landscape".into(), false));
        assert_eq!(ios[2], ("! click @u2".into(), true));
        assert_eq!(ios.len(), 3);
        assert_eq!(lines(&["ios", "tablet"])[3].0, "click @u3");
        let android: Vec<(String, bool)> = lines(&["android", "tablet"]);
        assert_eq!(android.len(), 3);
        assert_eq!(android[1].0, "press Back");
        assert_eq!(steps("# nothing", &["ios"]).unwrap_err(), "The file has no commands.");
        assert!(steps("jump", &["ios"]).unwrap_err().starts_with("jump: Unknown command"));
    }
}
