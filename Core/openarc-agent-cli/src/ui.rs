//! `openarc ui`, `openarc settings` and `openarc chat`: the commands that act on OpenArc itself, not on a page.

use serde_json::{Map, Value};

use crate::{CoreAgentCliCommand, customize, swift_double, words};

pub(crate) const UI_USAGE: &str = "openarc ui: OpenArc's own interface, in the app itself: no screen access, no pointer, and covered windows work too.

Reading
  ui snapshot [-i] [--ids] [--full] [<target>]
                           Every window's controls with refs such as [ref=u3]; -i lists only what can be acted on,
                           --ids adds the ids that stay the same in every language
  ui find <text>           The controls whose name, value or id holds the text
  ui windows               The windows, front first
  ui wait <target> [--gone] [--value <text>] [--state checked,not-disabled] [--ms <n>]
  ui wait … --gone         Until it is nowhere to see; scrolled out of sight counts
  ui wait --settled        Until nothing changes any more
  ui expect <target> …     As wait, for a second: fails when it is not so
                           Both also take where it is, within a point: --width <n>, --height <n>, --inside <other>,
                           --left-of <other>, --above <other>, --level-with <other> (their middles), and since
                           `ui mark`: --moved <dx>,<dy> and --grew <dw>,<dh>. Quote a role and a name as one word
  ui mark <target>         Notes where it is, for --moved and --grew
  ui screenshot [path] [--element <target>] [--annotate]
                           The interface only; `openarc screenshot` pictures the page
  ui coverage              What takes a click and has no role or name

Acting. Each prints what it changed, as page commands do: + added, ~ changed, - removed
  ui click <target> | rclick <target> | dblclick <target> | hover <target>
                           With --where only says where in its window it would land, for a check that sends the
                           system's own click there
  ui fill <target> <text>  Replace a field's contents
  ui press <key>           Enter, Escape, Shift+Tab, Mod+K (Mod is Command on the Mac, Control elsewhere)
                           --hold keeps its modifiers down until the next press without it, as Control+Tab
                           needs to walk the tab switcher
                           click, rclick, dblclick and drag take --with Shift+Mod, held meanwhile
  ui scroll <target> <dy>  A wheel; <dx>,<dy> is two fingers on a trackpad, a page to the right for 200,0
  ui drag <target> <target> | ui drag <target> <dx>,<dy>
                           --at <x>,<y> ends elsewhere than in the middle of the control: 0.5,0.1 is by its top.
                           --hold keeps the button down for `ui move <target>` or `ui move <dx>,<dy>`, then `ui drop`
  ui resize <w>x<h>        The browser window; `ui resize back` gives it its size back

  ui run <file...>         Run commands from files, one per line without `openarc ui`; a line that starts with
                           `openarc` is any other command, one that starts with ! must be refused. Stops at the
                           first that fails and then exits with 1

A target is @u3 from a snapshot, an id (browser.sidebar.new-tab, or its start and *), or a role and a name: button \"New Tab\".
'browser.sidebar.tab.* \"Work\"' is the one of that name among those ids.
`page` is where the front window shows its page, page \"Title\" a pane of its Split View, and `window` the whole window: the
pointer can go there (hover, drag), and other things be measured against them. `sidebar` is the empty place under its
rows, which takes clicks too.
--window <w1|title> keeps to one window; p1 is a menu, a question or a panel over one. A menu or question an action opens
shows in the next lines; click its item.
A covered or disabled control is refused with what covers it. Controls marked [person only] approve, sign in or change
what agents may do: only the person presses them.
";

pub(crate) const SETTINGS_USAGE: &str = "openarc settings: OpenArc's settings by key.

  settings list [text]     The settings with their values and what each takes
  settings get <key>       One value
  settings set <key> <value>
                           Change it, as its control in Settings does; it applies at once

Settings marked [person only] (what agents may do, passwords, accounts) are for the person to change.
";

pub(crate) const CHAT_USAGE: &str = "openarc chat: the chats in OpenArc's own chat.

  chat list                The chats, latest first
  chat new [message]       Start one, and send the message
  chat send <message> [--chat <id>] [--wait]
                           Send to a chat, the latest unless named; --wait prints the answer when it is done
  chat read [id]           A chat's messages

A question the chat asks before it acts is answered by the person, in the chat.
";

/// The roles a target may start with, apart from its name: `click button \"New Tab\"`.
const ROLES: [&str; 31] = [
    "button",
    "cell",
    "checkbox",
    "combobox",
    "dialog",
    "group",
    "heading",
    "image",
    "label",
    "link",
    "menu",
    "menuitem",
    "option",
    "page",
    "radio",
    "row",
    "scrollview",
    "searchbox",
    "slider",
    "spinbutton",
    "splitter",
    "status",
    "switch",
    "tab",
    "table",
    "tablist",
    "textbox",
    "toolbar",
    "tooltip",
    "treeitem",
    "window",
];

pub(crate) type Parsed = Result<(String, Map<String, Value>, bool), String>;

/// A target off the front of the words, a role with the name after it as one, and the words left.
fn target<'a>(command: &str, args: &'a [String]) -> Result<(String, &'a [String]), String> {
    match args {
        [] => Err(format!("ui {command} needs a control: @u3, an id, or a role and a name.")),
        [page, rest @ ..] if page == "page" && rest.first().is_none_or(|next| pair(next).is_some()) => {
            Ok((page.clone(), rest))
        }
        [role, name, rest @ ..] if ROLES.contains(&role.as_str()) => {
            Ok((format!("{role} \"{}\"", name.trim_matches('"')), rest))
        }
        [target, rest @ ..] => Ok((target.clone(), rest)),
    }
}

/// `40,-12`
fn pair(text: &str) -> Option<(f64, f64)> {
    let (x, y) = text.split_once(',')?;
    Some((swift_double(x.trim())?, swift_double(y.trim())?)).filter(|(x, y)| x.is_finite() && y.is_finite())
}

/// `openarc ui …`, `openarc settings …` and `openarc chat …` as a request.
pub(crate) fn parse(area: &str, arguments: &[String]) -> Parsed {
    let mut params = Map::new();
    let mut json = false;
    let mut args: Vec<String> = Vec::new();
    let mut remaining = arguments.iter();
    while let Some(argument) = remaining.next() {
        let mut value = || remaining.next().cloned().ok_or_else(|| format!("{argument} needs a value."));
        match argument.as_str() {
            "--json" => json = true,
            "-i" => drop(params.insert("interactive".into(), true.into())),
            "--ids" | "--full" | "--gone" | "--settled" | "--annotate" | "--wait" | "--where" | "--hold" => {
                params.insert(argument[2..].to_owned(), true.into());
            }
            "--no-changes" => drop(params.insert("changes".into(), false.into())),
            "--window" | "--value" | "--state" | "--chat" | "--profile" | "--with" | "--inside" | "--left-of"
            | "--above" | "--level-with" => {
                let value = value()?;
                params.insert(argument[2..].to_owned(), value.into());
            }
            "--element" => {
                let value = value()?;
                params.insert("target".into(), value.into());
            }
            "--ms" | "--width" | "--height" => {
                let value = swift_double(&value()?).ok_or_else(|| format!("{argument} needs a number."))?;
                params.insert(argument[2..].to_owned(), crate::number(value, argument)?);
            }
            "--at" | "--moved" | "--grew" => {
                let (x, y) = pair(&value()?).ok_or_else(|| format!("{argument} needs two numbers, such as 0,40."))?;
                params.insert(argument[2..].to_owned(), Value::from(vec![x, y]));
            }
            _ => args.push(argument.clone()),
        }
    }
    let usage = match area {
        "ui" => UI_USAGE,
        "settings" => SETTINGS_USAGE,
        _ => CHAT_USAGE,
    };
    let Some((command, args)) = args.split_first() else { return Err(usage.to_owned()) };
    let request = |params: Map<String, Value>| Ok((format!("{area}.{command}"), params, json));
    let nothing_left = |rest: &[String]| match rest {
        [] => Ok(()),
        [extra, ..] => Err(format!("Unexpected {extra}. Quote a name with spaces.")),
    };
    match (area, command.as_str()) {
        ("ui", "windows" | "coverage" | "drop") => nothing_left(args)?,
        ("ui", "snapshot") => {
            if !args.is_empty() {
                let (target, rest) = target(command, args)?;
                nothing_left(rest)?;
                params.insert("target".into(), target.into());
            }
        }
        ("ui", "find") => {
            if args.is_empty() {
                return Err("ui find needs a text.".into());
            }
            params.insert("query".into(), args.join(" ").into());
        }
        ("ui", "wait") if args.is_empty() && params.contains_key("settled") => {}
        ("ui", "click" | "rclick" | "dblclick" | "hover" | "wait" | "expect" | "mark") => {
            let (target, rest) = target(command, args)?;
            nothing_left(rest)?;
            params.insert("target".into(), target.into());
        }
        ("ui", "fill") => {
            let (target, rest) = target(command, args)?;
            params.insert("target".into(), target.into());
            params.insert("text".into(), rest.join(" ").into());
        }
        ("ui", "press") => {
            let [key] = args else { return Err("ui press needs one key, such as Enter or Mod+K.".into()) };
            params.insert("key".into(), key.as_str().into());
        }
        ("ui", "scroll") => {
            let (target, rest) = target(command, args)?;
            let [amount] = rest else { return Err("ui scroll needs a control and an amount in points.".into()) };
            params.insert("target".into(), target.into());
            if let Some((dx, dy)) = pair(amount) {
                params.insert("fingers".into(), Value::from(vec![-dx, -dy]));
            } else {
                let amount = swift_double(amount).ok_or("ui scroll needs an amount in points.")?;
                params.insert("dy".into(), crate::number(-amount, "The amount")?);
            }
        }
        ("ui", "move") => {
            if args.is_empty() {
                return Err("ui move needs where to: a control, or dx,dy in points.".into());
            }
            let (to, rest) = target(command, args)?;
            nothing_left(rest)?;
            params.insert("to".into(), to.into());
        }
        ("ui", "resize") => {
            let size = match args {
                [back] if back == "back" => Value::Null,
                [size] => size
                    .split_once('x')
                    .and_then(|(width, height)| Some(vec![swift_double(width)?, swift_double(height)?]))
                    .filter(|size| size.iter().all(|side| (200. ..=8000.).contains(side)))
                    .map(Value::from)
                    .ok_or("ui resize needs a size, such as 900x600, or back.")?,
                _ => return Err("ui resize needs a size, such as 900x600, or back.".into()),
            };
            params.insert("size".into(), size);
        }
        ("ui", "drag") => {
            let (from, rest) = target(command, args)?;
            if rest.is_empty() {
                return Err("ui drag needs where to: a control, or dx,dy in points.".into());
            }
            let (to, rest) = target(command, rest)?;
            nothing_left(rest)?;
            params.insert("target".into(), from.into());
            params.insert("to".into(), to.into());
        }
        ("ui", "screenshot") => {
            if let Some(path) = args.first() {
                params.insert("path".into(), path.as_str().into());
            }
        }
        ("settings", "list") => {
            if !args.is_empty() {
                params.insert("query".into(), args.join(" ").into());
            }
        }
        ("settings", "get") => {
            let [key] = args else { return Err("settings get needs one key; settings list shows them.".into()) };
            params.insert("key".into(), key.as_str().into());
        }
        ("settings", "set") => {
            let [key, value @ ..] = args else { return Err("settings set needs a key and a value.".into()) };
            if value.is_empty() {
                return Err("settings set needs a key and a value.".into());
            }
            params.insert("key".into(), key.as_str().into());
            params.insert("value".into(), value.join(" ").into());
        }
        ("chat", "list") => nothing_left(args)?,
        ("chat", "new") => {
            if !args.is_empty() {
                params.insert("text".into(), args.join(" ").into());
            }
        }
        ("chat", "send") => {
            if args.is_empty() {
                return Err("chat send needs a message.".into());
            }
            params.insert("text".into(), args.join(" ").into());
        }
        ("chat", "read") => {
            if let Some(id) = args.first() {
                params.insert("chat".into(), id.as_str().into());
            }
        }
        _ => return Err(format!("Unknown command {area} {command}.\n\n{usage}")),
    }
    request(params)
}

/// `openarc ui …` as the tool runs it: the help, a file of commands, or a request.
pub(crate) fn command(area: &str, arguments: &[String]) -> CoreAgentCliCommand {
    let first = arguments.iter().find(|argument| !argument.starts_with("--")).map(String::as_str);
    let help = arguments.is_empty() || first == Some("help") || arguments.iter().any(|argument| argument == "--help");
    if help {
        let text = match area {
            "ui" => UI_USAGE,
            "settings" => SETTINGS_USAGE,
            _ => CHAT_USAGE,
        };
        return CoreAgentCliCommand::Print { text: text.to_owned() };
    }
    let parsed = if area == "ui" && first == Some("run") { run(arguments) } else { parse(area, arguments) };
    match parsed {
        Ok((method, params, json)) => {
            let path_keys = params.contains_key("path").then(|| "path".to_owned()).into_iter().collect();
            customize::request_with_paths(&method, params, json, path_keys)
        }
        Err(message) => CoreAgentCliCommand::Failure { message },
    }
}

/// The steps of `ui run`'s files as one batch.
fn run(arguments: &[String]) -> Parsed {
    let json = arguments.iter().any(|argument| argument == "--json");
    let keep_going = arguments.iter().any(|argument| argument == "--keep-going");
    let files: Vec<&String> = arguments.iter().filter(|argument| !argument.starts_with("--")).skip(1).collect();
    if files.is_empty() {
        return Err("ui run needs a file of commands; - reads them from standard input.".into());
    }
    let mut lines = Vec::new();
    for file in files {
        let text = if file == "-" { std::io::read_to_string(std::io::stdin()) } else { std::fs::read_to_string(file) };
        let text = text.map_err(|error| format!("{file} could not be read: {error}."))?;
        lines.extend(text.lines().filter_map(script_line));
    }
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    Ok(("ui.run".into(), crate::batch(&lines, keep_going)?, json))
}

/// A line of a `ui run` file as a batch takes it; none for a blank line or a comment.
fn script_line(line: &str) -> Option<String> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let (refused, line) = line.strip_prefix("! ").map_or(("", line), |line| ("! ", line.trim_start()));
    let area = if line.starts_with("openarc ") || line.starts_with("ui ") { "" } else { "ui " };
    Some(format!("{refused}{area}{line}"))
}

/// The command an MCP tool's `command` holds, for `browser_ui`, `browser_settings` and `browser_chat`.
pub(crate) fn from_tool(area: &str, arguments: &Map<String, Value>) -> Result<(String, Map<String, Value>), String> {
    let line = arguments.get("command").and_then(Value::as_str).ok_or("Missing command.")?;
    let words = words(line)?;
    let words = words.strip_prefix(&[area.to_owned()]).unwrap_or(&words);
    if words.first().is_some_and(|word| word == "run") {
        return Err("Send several commands with browser_batch, each with `ui` in front.".into());
    }
    let (method, params, _) = parse(area, words)?;
    if params.contains_key("path") {
        return Err("Leave out the path: the picture comes back with the answer.".into());
    }
    Ok((method, params))
}

/// Whether a run of commands stopped at one that failed, which the tool's exit code then says.
pub fn run_failed(method: &str, result: &Value) -> bool {
    method == "ui.run" && result.as_array().is_some_and(|steps| steps.iter().any(|step| step.get("error").is_some()))
}

/// What these commands print; none for the ones that read as a page's do.
pub(crate) fn output(method: &str, value: &Value) -> Option<String> {
    let text = |value: &Value, key: &str| value[key].as_str().unwrap_or_default().to_owned();
    Some(match method {
        "ui.run" => crate::batch_output(value),
        "ui.snapshot" | "ui.find" => text(value, "snapshot") + "\n",
        "ui.windows" => {
            let mut lines = String::new();
            for window in value["windows"].as_array().into_iter().flatten() {
                let number = |key: &str| window[key].as_f64().unwrap_or_default().round();
                lines += &format!(
                    "{}{} \"{}\" {}×{}, {} controls\n",
                    if window["front"] == Value::Bool(true) { "* " } else { "  " },
                    text(window, "window"),
                    text(window, "title"),
                    number("width"),
                    number("height"),
                    window["controls"],
                );
            }
            match value["leftOut"].as_u64() {
                Some(count) if count > 0 => lines + &format!("{count} private or of another profile left out\n"),
                _ => lines,
            }
        }
        "ui.wait" | "ui.expect" => {
            if let Some(gone) = value["gone"].as_str() {
                format!("{gone} is gone\n")
            } else if let Some(waited) = value["waited"].as_u64() {
                format!("settled after {waited} ms\n")
            } else {
                let states: Vec<&str> =
                    value["states"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                let value_shown =
                    value["value"].as_str().map(|value| format!(" value=\"{value}\"")).unwrap_or_default();
                let states = states.iter().map(|state| format!(" [{state}]")).collect::<String>();
                format!("{}{value_shown}{states}\n", text(value, "found"))
            }
        }
        "ui.mark" => format!(
            "{} at {},{} {}×{}\n",
            text(value, "target"),
            value["x"],
            value["y"],
            value["width"],
            value["height"]
        ),
        "ui.screenshot" => text(value, "path") + "\n",
        "ui.coverage" => {
            let list: Vec<&str> = value["list"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            let lines = list.iter().map(|line| format!("{line}\n")).collect::<String>();
            format!("{lines}{} controls have a role and a name, {} do not\n", value["named"], value["unnamed"])
        }
        "settings.list" => {
            let mut lines = String::new();
            for setting in value["settings"].as_array().into_iter().flatten() {
                lines += &setting_line(setting);
            }
            if lines.is_empty() { "No settings match.\n".to_owned() } else { lines }
        }
        "ui.click" | "ui.rclick" | "ui.dblclick" | "ui.hover" if value["x"].is_number() => {
            format!("{} at {},{} in \"{}\"\n", text(value, "target"), value["x"], value["y"], text(value, "window"))
        }
        "settings.get" | "settings.set" => setting_line(value),
        "chat.list" => {
            let mut lines = String::new();
            for chat in value["chats"].as_array().into_iter().flatten() {
                let busy = if chat["running"] == Value::Bool(true) { " (answering)" } else { "" };
                lines += &format!("{}  {}{busy}\n", text(chat, "id"), text(chat, "title"));
            }
            if lines.is_empty() { "No chats yet.\n".to_owned() } else { lines }
        }
        "chat.new" | "chat.send" | "chat.read" => {
            let mut lines = format!("chat {}\n", text(value, "chat"));
            for message in value["messages"].as_array().into_iter().flatten() {
                lines += &format!("{}: {}\n", text(message, "from"), text(message, "text"));
            }
            lines
        }
        _ => return None,
    })
}

/// `key = value  (what it takes)  Title`
fn setting_line(setting: &Value) -> String {
    let value = match &setting["value"] {
        Value::String(text) => text.clone(),
        Value::Null => "unset".to_owned(),
        other => other.to_string(),
    };
    let choices: Vec<&str> = setting["choices"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let takes =
        if choices.is_empty() { setting["type"].as_str().unwrap_or_default().to_owned() } else { choices.join("|") };
    let person_only = if setting["personOnly"] == Value::Bool(true) { " [person only]" } else { "" };
    let title = setting["title"].as_str().unwrap_or_default();
    let was = setting["was"].as_str().map(|was| format!(" (was {was})")).unwrap_or_default();
    let takes = if was.is_empty() { format!("  ({takes})") } else { String::new() };
    format!("{} = {value}{was}{takes}  {title}{person_only}\n", setting["key"].as_str().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn parsed(area: &str, line: &str) -> Value {
        match parse(area, &words(line).unwrap()) {
            Ok((method, params, _)) => json!([method, params]),
            Err(error) => json!(error.lines().next()),
        }
    }

    #[test]
    fn targets_take_a_role_and_a_name_or_one_word() {
        for (line, want) in [
            (r#"click button "New Tab""#, json!(["ui.click", {"target": "button \"New Tab\""}])),
            ("click @u3 --window w1", json!(["ui.click", {"target": "@u3", "window": "w1"}])),
            (
                r#"fill textbox Search hello there"#,
                json!(["ui.fill", {"target": "textbox \"Search\"", "text": "hello there"}]),
            ),
            ("drag @u3 40,-12", json!(["ui.drag", {"target": "@u3", "to": "40,-12"}])),
            ("drag tab One tab Two", json!(["ui.drag", {"target": "tab \"One\"", "to": "tab \"Two\""}])),
            ("click @u3 --where", json!(["ui.click", {"target": "@u3", "where": true}])),
            ("scroll @u3 200", json!(["ui.scroll", {"target": "@u3", "dy": -200.0}])),
            ("scroll @u3 200,0", json!(["ui.scroll", {"target": "@u3", "fingers": [-200.0, -0.0]}])),
            ("click @u3 --with Shift+Mod", json!(["ui.click", {"target": "@u3", "with": "Shift+Mod"}])),
            (
                "drag @u3 page --hold --at 0.5,0.1",
                json!(["ui.drag", {"target": "@u3", "to": "page", "hold": true, "at": [0.5, 0.1]}]),
            ),
            ("move 0,30", json!(["ui.move", {"to": "0,30"}])),
            (r#"hover page "Red""#, json!(["ui.hover", {"target": "page \"Red\""}])),
            ("drop", json!(["ui.drop", {}])),
            ("resize 900x600", json!(["ui.resize", {"size": [900.0, 600.0]}])),
            ("resize back", json!(["ui.resize", {"size": null}])),
            ("resize 9x6", json!("ui resize needs a size, such as 900x600, or back.")),
            (
                r#"expect @u3 --width 228 --left-of 'button "New Tab"' --moved 0,-4"#,
                json!(["ui.expect", {"target": "@u3", "width": 228.0, "left-of": "button \"New Tab\"", "moved": [0.0, -4.0]}]),
            ),
            (
                "wait browser.new-tab --gone --ms 500",
                json!(["ui.wait", {"target": "browser.new-tab", "gone": true, "ms": 500.0}]),
            ),
            ("wait --settled", json!(["ui.wait", {"settled": true}])),
            ("snapshot -i --ids", json!(["ui.snapshot", {"interactive": true, "ids": true}])),
            ("press Mod+K", json!(["ui.press", {"key": "Mod+K"}])),
            ("click New Tab", json!("Unexpected Tab. Quote a name with spaces.")),
            ("jump", json!("Unknown command ui jump.")),
        ] {
            assert_eq!(parsed("ui", line), want, "{line}");
        }
    }

    #[test]
    fn settings_and_chats_read_their_words() {
        assert_eq!(
            parsed("settings", "set sidebar-position right"),
            json!(["settings.set", {"key": "sidebar-position", "value": "right"}])
        );
        assert_eq!(parsed("settings", "set sidebar-position"), json!("settings set needs a key and a value."));
        assert_eq!(parsed("chat", "send Sum it up --wait"), json!(["chat.send", {"text": "Sum it up", "wait": true}]));
        assert_eq!(parsed("chat", "read c1"), json!(["chat.read", {"chat": "c1"}]));
    }

    #[test]
    fn a_file_mixes_interface_and_other_commands() {
        let lines: Vec<String> = "# start\nclick @u3\n\nopenarc open https://example.com\n! ui click @u4\n! openarc settings set agent-access on".lines().filter_map(script_line).collect();
        assert_eq!(
            lines,
            [
                "ui click @u3",
                "openarc open https://example.com",
                "! ui click @u4",
                "! openarc settings set agent-access on"
            ]
        );
        let steps = crate::batch(&lines.iter().map(String::as_str).collect::<Vec<_>>(), false).unwrap();
        assert_eq!(steps["steps"][0]["method"], "ui.click");
        assert_eq!(steps["steps"][1]["method"], "open");
        assert_eq!(steps["steps"][1].get("refused"), None);
        assert_eq!((&steps["steps"][2]["method"], &steps["steps"][2]["refused"]), (&json!("ui.click"), &json!(true)));
        assert_eq!(steps["steps"][3]["method"], "settings.set");
        assert!(run_failed("ui.run", &json!([{"result": {}}, {"error": "gone"}])));
        assert!(!run_failed("ui.run", &json!([{"result": {}}])));
    }
}
