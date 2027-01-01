//! Reads the interface, presses it and waits for it: what a command does with the app.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use openarc_core::agent::{
    report,
    ui::{self, UiWindow},
};
use serde_json::{Map, Value, json};

use crate::{
    command::{self, Command, Params, Step},
    tree::{KEYBOARD, Place, Point, Reading, Rect},
};

/// How often a wait reads the interface again, and how long an action waits for it to stop changing.
const POLL: Duration = Duration::from_millis(25);
const SETTLE_LIMIT: Duration = Duration::from_millis(2500);
/// How long an action that changed nothing so far is given to.
const CHANGE_LIMIT: Duration = Duration::from_millis(500);
/// The short side a tablet's screen has at least, in points. An unfolded phone has it too.
const TABLET: f64 = 600.;
/// How long the app takes at most to come back to the front.
const RETURN_LIMIT: Duration = Duration::from_secs(5);
/// Equal reads in a row that count as settled.
const STILL_READS: i32 = 3;
/// How long `wait` and `expect` look unless told.
const WAIT_LIMIT_MS: f64 = 10_000.;
const EXPECT_LIMIT_MS: f64 = 1_000.;
/// What a system calls a long press.
const LONG_PRESS: f64 = 0.7;
const REVEAL_TRIES: usize = 40;

/// The app under check and the device it runs on.
pub trait App {
    /// `ios` or `android`.
    fn platform(&self) -> &str;
    /// Asks the check server inside the app.
    fn ask(&self, method: &str, params: Value) -> Result<Value, String>;
    /// Does what only the device can: `screenshot`, `appearance`, `leave`.
    fn device(&self, method: &str, params: &Params) -> Result<Value, String>;
}

pub struct Checker<'a> {
    pub app: &'a dyn App,
    /// What each ref was when it was last printed: its role and name.
    pub shown: HashMap<String, (String, String)>,
}

fn flag(params: &Params, key: &str) -> bool {
    params.get(key).and_then(Value::as_bool).unwrap_or_default()
}

fn text<'a>(params: &'a Params, key: &str) -> Option<&'a str> {
    params.get(key).and_then(Value::as_str)
}

fn needed<'a>(params: &'a Params, key: &str) -> Result<&'a str, String> {
    text(params, key).ok_or_else(|| format!("Missing {key}."))
}

/// A path on which the finger comes to a stop, so that a list does not run on: a system keeps the last speed of one
/// that stops at once.
fn still_path(from: Point, to: Point) -> Value {
    const PARTS: i32 = 12;
    let path: Vec<Value> = (0..=PARTS)
        .map(|part| {
            let way = 1. - (1. - f64::from(part) / f64::from(PARTS)).powi(3);
            json!([from.x + (to.x - from.x) * way, from.y + (to.y - from.y) * way])
        })
        .collect();
    json!([path])
}

/// Where the middle of a page's element is, from the corner of what the page shows; it scrolls there first.
fn element_script(selector: &str) -> String {
    format!(
        "(() => {{ const element = document.querySelector({}); if (!element) return null; \
         let box = element.getBoundingClientRect(); \
         if (box.top < 0 || box.bottom > innerHeight) {{ \
         element.scrollIntoView({{block: 'center', behavior: 'instant'}}); box = element.getBoundingClientRect(); }} \
         const view = visualViewport; return [(box.x + box.width / 2 - view.offsetLeft) * view.scale, \
         (box.y + box.height / 2 - view.offsetTop) * view.scale]; }})()",
        json!(selector)
    )
}

impl<'a> Checker<'a> {
    /// Runs a command and answers with what the desktop's tool prints for it.
    pub fn run(&mut self, command: &Command) -> Result<Value, String> {
        let params = &command.params;
        match command.method.as_str() {
            "snapshot" => self.snapshot(params),
            "find" => {
                let reading = self.settled(params)?;
                self.note(&reading.windows);
                Ok(json!({"snapshot": ui::found(&reading.windows, needed(params, "query")?)}))
            }
            "windows" => self.window_list(params),
            "coverage" => self.coverage(params),
            "wait" => self.wait(params, WAIT_LIMIT_MS),
            "expect" => self.wait(params, EXPECT_LIMIT_MS),
            "page-wait" => self.page_wait(params),
            "tabs" => self.tabs(),
            "eval" => self.evaluate(params),
            "screenshot" => self.screenshot(params),
            "measure" => self.measure(params),
            "pixel" => self.pixel(params),
            method => self.act(method, params),
        }
    }

    /// Runs a file's steps up to the first that fails, in the form of a batch.
    pub fn run_steps(&mut self, steps: &[Step]) -> Value {
        let mut answers = Vec::new();
        let mut failed = false;
        for step in steps {
            let mut answer = json!({"line": step.line, "method": printed(&step.command.method)});
            if failed {
                answer["skipped"] = true.into();
            } else {
                match (self.run(&step.command), step.refused) {
                    (Ok(result), false) => answer["result"] = result,
                    (Err(message), true) => answer["refused"] = message.into(),
                    (Ok(_), true) => answer["error"] = "It was not refused.".into(),
                    (Err(message), false) => answer["error"] = message.into(),
                }
                failed = answer.get("error").is_some();
            }
            answers.push(answer);
        }
        answers.into()
    }

    // MARK: Reading

    fn whole(&self) -> Result<Reading, String> {
        Ok(Reading::parse(&self.app.ask("tree", json!({}))?))
    }

    fn read(&self, params: &Params) -> Result<Reading, String> {
        self.whole()?.only(text(params, "window"))
    }

    /// The interface as a person looks at it: after what moves has come to its place.
    fn settled(&self, params: &Params) -> Result<Reading, String> {
        self.settle(SETTLE_LIMIT, None)?.0.only(text(params, "window"))
    }

    fn note(&mut self, windows: &[UiWindow]) {
        for control in windows.iter().flat_map(|window| &window.controls).filter(|one| !one.reference.is_empty()) {
            self.shown.insert(control.reference.clone(), (control.role.clone(), control.name.clone()));
        }
    }

    fn located(&self, reading: &Reading, target: &str) -> Result<(usize, usize), String> {
        let (window, index) = reading.locate(target)?;
        let control = &reading.windows[window].controls[index];
        // A list gives a row's view to another row.
        if target.starts_with('@')
            && let Some((role, name)) = self.shown.get(&control.reference)
            && ui::is_another((role, name), control)
        {
            return Err(format!(
                "{target} was {role} \"{name}\" and is {} now. Read the snapshot again.",
                control.title()
            ));
        }
        Ok((window, index))
    }

    fn snapshot(&mut self, params: &Params) -> Result<Value, String> {
        let reading = self.settled(params)?;
        let (interactive, ids) = (flag(params, "interactive"), flag(params, "ids"));
        let windows = match text(params, "target") {
            Some(target) => {
                let (window, index) = self.located(&reading, target)?;
                reading.part(window, index)
            }
            None if interactive && !flag(params, "full") => reading.in_sight(),
            None => reading.windows.clone(),
        };
        self.note(&windows);
        let mut outline = ui::outline(&windows, interactive, ids);
        if !flag(params, "full") {
            outline = report::budget(outline, report::snapshot_budget());
        }
        outline += away(&reading);
        Ok(json!({"snapshot": outline}))
    }

    fn window_list(&self, params: &Params) -> Result<Value, String> {
        let reading = self.read(params)?;
        let windows: Vec<Value> = reading
            .windows
            .iter()
            .zip(&reading.frames)
            .map(|(window, frame)| {
                json!({
                    "window": window.reference, "title": window.title, "front": window.front, "width": frame.width,
                    "height": frame.height, "controls": window.controls.len(),
                })
            })
            .collect();
        Ok(json!({"windows": windows}))
    }

    /// What takes a tap and says nothing of itself: neither a check nor VoiceOver or TalkBack can name it.
    fn coverage(&self, params: &Params) -> Result<Value, String> {
        let reading = self.settled(params)?;
        let mut named = 0;
        let mut list = Vec::new();
        for (window, places) in reading.windows.iter().zip(&reading.places) {
            for (control, place) in window.controls.iter().zip(places).filter(|(_, place)| place.acts) {
                let Some(point) = place.point else { continue };
                if control.name.is_empty() {
                    list.push(format!("{} at {},{}", control.title(), point.x.round(), point.y.round()));
                } else {
                    named += 1;
                }
            }
        }
        Ok(json!({"named": named, "unnamed": list.len(), "list": list}))
    }

    // MARK: Waiting

    fn wait(&mut self, params: &Params, limit: f64) -> Result<Value, String> {
        let limit = params.get("ms").and_then(Value::as_f64).unwrap_or(limit).clamp(0., 120_000.);
        let start = Instant::now();
        if flag(params, "settled") {
            let (reading, still) = self.settle(Duration::from_millis(limit as u64), None)?;
            self.note(&reading.windows);
            if !still {
                return Err(format!("The interface still changes after {limit} ms."));
            }
            if text(params, "target").is_none() {
                return Ok(json!({"waited": start.elapsed().as_millis() as u64}));
            }
        }
        loop {
            match self.check(params) {
                Err(_) if start.elapsed().as_secs_f64() * 1000. < limit => std::thread::sleep(POLL),
                outcome => return outcome,
            }
        }
    }

    /// Whether the control is as `wait` and `expect` ask, once.
    fn check(&mut self, params: &Params) -> Result<Value, String> {
        let target = needed(params, "target")?;
        let gone = flag(params, "gone");
        let reading = self.read(params)?;
        let (window, index) = match self.located(&reading, target) {
            Ok(place) if gone => {
                return Err(format!("{} still shows.", reading.windows[place.0].controls[place.1].title()));
            }
            Err(error) if gone && error.contains("controls match") => return Err(error),
            Err(_) if gone => return Ok(json!({"gone": target})),
            found => found?,
        };
        let control = &reading.windows[window].controls[index];
        if let Some(wanted) = text(params, "value") {
            let empty = ["textbox", "searchbox"].contains(&control.role.as_str());
            let now = control.value.as_deref().unwrap_or(if empty { "" } else { &control.name });
            if now != wanted {
                return Err(format!("{} has \"{now}\", not \"{wanted}\".", control.title()));
            }
        }
        for state in text(params, "state").into_iter().flat_map(|states| states.split(',')) {
            let (state, wanted) = state.strip_prefix("not-").map_or((state, true), |state| (state, false));
            let is = if state == "offscreen" { control.offscreen } else { control.states.contains(&state) };
            if is != wanted {
                return Err(format!("{} {} {state}.", control.title(), if wanted { "is not" } else { "is" }));
            }
        }
        let answer = json!({"found": control.title(), "value": control.value, "states": control.states});
        self.note(&reading.windows);
        Ok(answer)
    }

    /// A side of a control, or how far it is from another's, once the interface stands still.
    fn measure(&self, params: &Params) -> Result<Value, String> {
        let start = Instant::now();
        loop {
            let reading = self.settled(params)?;
            let mut sides = Vec::new();
            for part in params["parts"].as_array().into_iter().flatten() {
                let (side, target) = (part[0].as_str().unwrap_or_default(), part[1].as_str().unwrap_or_default());
                let frame = if target == "screen" {
                    reading.screen
                } else {
                    let (window, index) = self.located(&reading, target)?;
                    reading.places[window][index].frame
                };
                sides.push(frame.side(side));
            }
            let length = sides[sides.len() - 1] - if sides.len() == 2 { sides[0] } else { 0. };
            let length = (length * 10.).round() / 10.;
            match text(params, "is").and_then(|wanted| command::range(wanted).zip(Some(wanted))) {
                Some(((from, to), wanted)) if !(from..=to).contains(&length) => {
                    if start.elapsed().as_secs_f64() * 1000. >= EXPECT_LIMIT_MS {
                        return Err(format!("It is {length}, not {wanted}."));
                    }
                }
                _ => return Ok(json!({"value": length})),
            }
        }
    }

    /// The color of the screen at a point. A picture is seldom to the level what was asked to be drawn.
    fn pixel(&self, params: &Params) -> Result<Value, String> {
        const NEAR: i16 = 6;
        let start = Instant::now();
        loop {
            let screen = self.settled(params)?.screen;
            let axis = |index: usize, size: f64| {
                let part = &params["point"][index];
                part.as_f64().or_else(|| part.as_str().and_then(|text| length(text, size))).unwrap_or_default()
            };
            let mut asked = Params::new();
            asked.insert("point".into(), json!([axis(0, screen.width), axis(1, screen.height)]));
            asked.insert("screen".into(), json!([screen.width, screen.height]));
            let answer = self.app.device("pixel", &asked)?;
            let color = answer["color"].as_str().unwrap_or_default().to_owned();
            let Some(wanted) = text(params, "is") else { return Ok(json!({"value": color})) };
            let is_near = command::color(&color).zip(command::color(wanted)).is_some_and(|(is, wanted)| {
                is.iter().zip(wanted).all(|(is, wanted)| (i16::from(*is) - i16::from(wanted)).abs() <= NEAR)
            });
            if is_near {
                return Ok(json!({"value": color}));
            }
            if start.elapsed().as_secs_f64() * 1000. >= EXPECT_LIMIT_MS {
                return Err(format!("It is {color}, not {wanted}."));
            }
        }
    }

    fn page_wait(&self, params: &Params) -> Result<Value, String> {
        let limit = params.get("ms").and_then(Value::as_f64).unwrap_or(WAIT_LIMIT_MS);
        let start = Instant::now();
        loop {
            let mut missing = None;
            if let Some(part) = text(params, "url") {
                let tabs = self.app.ask("tabs", json!({}))?;
                let active = tabs["tabs"].as_array().into_iter().flatten().find(|tab| tab["active"] == true);
                let url = active.and_then(|tab| tab["url"].as_str()).unwrap_or_default().to_owned();
                if !url.contains(part) {
                    missing = Some(format!("The tab is at \"{url}\", not at {part}."));
                } else if !self.has_loaded(part) {
                    missing = Some(format!("The page at \"{url}\" still loads."));
                }
            }
            for (key, script) in [
                ("text", text(params, "text").map(|text| format!("document.body.innerText.includes({})", json!(text)))),
                ("js", text(params, "js").map(|script| format!("Boolean({script})"))),
            ] {
                let Some(script) = script else { continue };
                // The page may be on its way.
                match self.app.ask("eval", json!({"script": script})) {
                    Ok(answer) if answer["value"] == "true" => {}
                    Ok(_) => missing = Some(format!("The page has no {}.", needed(params, key)?)),
                    Err(error) => missing = Some(error),
                }
            }
            match missing {
                None => return Ok(json!({"found": "the page"})),
                Some(message) if start.elapsed().as_secs_f64() * 1000. >= limit => return Err(message),
                Some(_) => std::thread::sleep(POLL * 4),
            }
        }
    }

    /// The tab has its new address before the page does: until then an empty page or the last one answers.
    fn has_loaded(&self, part: &str) -> bool {
        let page = self.page_value("[document.readyState, location.href]").unwrap_or_default();
        page[0] == "complete" && page[1].as_str().is_some_and(|address| address.contains(part))
    }

    fn page_value(&self, script: &str) -> Result<Value, String> {
        let answer = self.app.ask("eval", json!({"script": script}))?;
        Ok(answer["value"].as_str().and_then(|text| serde_json::from_str(text).ok()).unwrap_or_default())
    }

    /// What the lines of a file kept to one place name this app by.
    pub fn here(&self) -> Result<Vec<&'a str>, String> {
        let screen = self.whole()?.screen;
        Ok(vec![self.app.platform(), if screen.width.min(screen.height) >= TABLET { "tablet" } else { "phone" }])
    }

    /// Waits until the app that has just started shows what it starts with.
    pub fn start(&self) -> Result<(), String> {
        let first = self.whole()?;
        self.settle(RETURN_LIMIT, Some(&first)).map(drop)
    }

    /// The interface once it stops changing, and whether it did. After an action that has changed nothing yet, it is
    /// given a moment to.
    fn settle(&self, limit: Duration, before: Option<&Reading>) -> Result<(Reading, bool), String> {
        let start = Instant::now();
        let mut last = self.whole()?;
        let mut equal = i32::from(last.moving.is_none());
        loop {
            let waits = before.is_some_and(|before| *before == last) && start.elapsed() < CHANGE_LIMIT;
            if equal >= STILL_READS && !waits {
                return Ok((last, true));
            }
            if start.elapsed() >= limit {
                return Ok((last, false));
            }
            std::thread::sleep(POLL);
            let next = self.whole()?;
            equal = if next == last && next.moving.is_none() { equal + 1 } else { 1 };
            last = next;
        }
    }

    // MARK: Acting

    fn act(&mut self, method: &str, params: &Params) -> Result<Value, String> {
        let before = self.whole()?;
        let mut result = self.send(method, params)?;
        if params.get("changes").and_then(Value::as_bool) == Some(false) {
            return Ok(result.into());
        }
        let (after, still) = self.settle(SETTLE_LIMIT, Some(&before))?;
        let (was, is) = (before.in_sight(), after.in_sight());
        self.note(&is);
        let mut changes =
            report::changes(ui::outline(&was, true, false), ui::outline(&is, true, false), report::changes_budget());
        let mut also = Vec::new();
        match (before.keyboard, after.keyboard) {
            (None, Some(_)) => also.push("+ the keyboard".to_owned()),
            (Some(_), None) => also.push("- the keyboard".to_owned()),
            _ => {}
        }
        if before.screen != after.screen {
            also.push(format!("~ the screen is {} by {} now", after.screen.width.round(), after.screen.height.round()));
        }
        if let Some(page) = page(&after).filter(|now| page(&before).as_ref() != Some(now)) {
            also.push(format!("~ {page}"));
        }
        if !also.is_empty() {
            let also = also.join("\n");
            changes = if changes == report::NO_CHANGES { also } else { format!("{changes}\n{also}") };
        }
        if !still {
            let what = after.moving.as_ref().map(|what| format!(": {what} moves")).unwrap_or_default();
            changes += &format!("\n(still changing{what})");
        }
        changes += away(&after);
        result.insert("changes".into(), changes.into());
        Ok(result.into())
    }

    fn send(&mut self, method: &str, params: &Params) -> Result<Map<String, Value>, String> {
        let mut result = Map::new();
        match method {
            "click" | "rclick" | "dblclick" => {
                let point = self.aim(needed(params, "target")?, params)?;
                if flag(params, "where") {
                    result.insert("x".into(), point.x.into());
                    result.insert("y".into(), point.y.into());
                    return Ok(result);
                }
                let touch = json!({
                    "fingers": [[[point.x, point.y]]], "count": if method == "dblclick" { 2. } else { 1. },
                    "hold": if method == "rclick" { LONG_PRESS } else { 0. },
                });
                self.app.ask("touch", touch)?;
            }
            "tap" | "touch" => {
                let screen = self.whole()?.screen;
                let place = |point: &mut Value| {
                    for (axis, size) in [screen.width, screen.height].into_iter().enumerate() {
                        if let Some(length) = point[axis].as_str().and_then(|text| length(text, size)) {
                            point[axis] = length.into();
                        }
                    }
                };
                let place_all = |fingers: &mut Value| {
                    for path in fingers.as_array_mut().into_iter().flatten() {
                        path.as_array_mut().into_iter().flatten().for_each(place);
                    }
                };
                let mut touch = params.clone();
                let next = touch.remove("then");
                let after = touch.remove("after").and_then(|after| after.as_f64()).unwrap_or(0.1);
                touch.get_mut("fingers").map(place_all);
                let duration = touch.get("duration").cloned();
                self.app.ask("touch", touch.into())?;
                // A hurried person's next touch, which waits for nothing to come to rest.
                for mut fingers in next.as_ref().and_then(Value::as_array).into_iter().flatten().cloned() {
                    place_all(&mut fingers);
                    let mut touch = json!({"fingers": fingers});
                    if let Some(duration) = &duration {
                        touch["duration"] = duration.clone();
                    }
                    std::thread::sleep(Duration::from_secs_f64(after));
                    self.app.ask("touch", touch)?;
                }
            }
            // Android's gesture is the system's, which takes no finger an app makes: it gives the app Back.
            "swipe" if self.app.platform() == "android" && needed(params, "to")?.starts_with("from-") => {
                self.app.ask("key", json!({"key": "Back", "modifiers": []}))?;
            }
            "swipe" => {
                let area = self.area(params)?;
                let screen = self.whole()?.screen;
                let middle = area.at(0.5, 0.5);
                let (from, to) = match needed(params, "to")? {
                    "left" => (area.at(0.85, 0.5), area.at(0.15, 0.5)),
                    "right" => (area.at(0.15, 0.5), area.at(0.85, 0.5)),
                    "up" => (area.at(0.5, 0.8), area.at(0.5, 0.2)),
                    "down" => (area.at(0.5, 0.2), area.at(0.5, 0.8)),
                    "from-left-edge" => (Point { x: 1., ..middle }, Point { x: screen.width * 0.8, ..middle }),
                    _ => (Point { x: screen.width - 1., ..middle }, Point { x: screen.width * 0.2, ..middle }),
                };
                let duration = params.get("duration").and_then(Value::as_f64).unwrap_or(0.25);
                let hold = params.get("hold").and_then(Value::as_f64).unwrap_or_default();
                let path = json!([[[from.x, from.y], [to.x, to.y]]]);
                self.app.ask("touch", json!({"fingers": path, "duration": duration, "hold": hold}))?;
            }
            "page-tap" => {
                let selector = needed(params, "selector")?;
                let start = Instant::now();
                let mut place = self.page_value(&element_script(selector))?;
                while place.is_null() && start.elapsed() < CHANGE_LIMIT {
                    std::thread::sleep(POLL);
                    place = self.page_value(&element_script(selector))?;
                }
                let (Some(x), Some(y)) = (place[0].as_f64(), place[1].as_f64()) else {
                    return Err(format!("The page has no {selector}."));
                };
                let (reading, _) = self.settle(SETTLE_LIMIT, None)?;
                let page = reading.page.ok_or("No page shows.")?;
                let point = Point { x: page.x + x, y: page.y + y };
                if let Some(keyboard) = reading.keyboard.filter(|keyboard| point.y >= keyboard.y) {
                    return Err(format!("{selector} is under the keyboard, which starts at {}.", keyboard.y.round()));
                }
                self.app.ask("touch", json!({"fingers": [[[point.x, point.y]]]}))?;
            }
            "pinch" => {
                let area = self.area(params)?;
                let (near, far) = ([area.at(0.45, 0.5), area.at(0.55, 0.5)], [area.at(0.15, 0.5), area.at(0.85, 0.5)]);
                let (from, to) = if needed(params, "to")? == "in" { (far, near) } else { (near, far) };
                let fingers: Vec<Value> =
                    from.iter().zip(to).map(|(from, to)| json!([[from.x, from.y], [to.x, to.y]])).collect();
                self.app.ask("touch", json!({"fingers": fingers, "duration": 0.4}))?;
            }
            "fill" => {
                let target = needed(params, "target")?;
                let point = self.aim(target, params)?;
                let reading = self.read(params)?;
                let (window, index) = self.located(&reading, target)?;
                if !reading.windows[window].controls[index].states.contains(&"focused") {
                    self.app.ask("touch", json!({"fingers": [[[point.x, point.y]]]}))?;
                    self.settle(SETTLE_LIMIT, Some(&reading))?;
                }
                let reading = self.read(params)?;
                let (window, index) = self.located(&reading, target)?;
                let key = reading.places[window][index].key;
                self.app.ask("fill", json!({"key": key, "text": needed(params, "text")?}))?;
            }
            "press" => {
                let (key, modifiers) = keystroke(needed(params, "key")?, self.app.platform())?;
                self.app.ask("key", json!({"key": key, "modifiers": modifiers}))?;
            }
            "scroll" => {
                let amount = -params.get("dy").and_then(Value::as_f64).unwrap_or_default();
                let area = self.area(params)?;
                self.scroll(area, amount)?;
            }
            "drag" => {
                let from = self.aim(needed(params, "target")?, params)?;
                let to = needed(params, "to")?;
                let to = match offset(to, self.whole()?.screen) {
                    Some((x, y)) => Point { x: from.x + x, y: from.y + y },
                    None => self.aim(to, params)?,
                };
                let hold = params.get("hold").and_then(Value::as_f64).unwrap_or_default();
                // Given a time, it is a flick, which leaves at its speed.
                let touch = match params.get("duration").and_then(Value::as_f64) {
                    Some(duration) => {
                        json!({"fingers": [[[from.x, from.y], [to.x, to.y]]], "duration": duration, "hold": hold})
                    }
                    None => json!({"fingers": still_path(from, to), "duration": 0.6, "hold": hold}),
                };
                self.app.ask("touch", touch)?;
            }
            "reveal" => self.reveal(params)?,
            "rotate" if self.app.platform() == "android" => drop(self.app.device(method, params)?),
            "rotate" | "open" | "navigate" | "select" => drop(self.app.ask(method, params.clone().into())?),
            "close" => {
                if params["tab"] == "all" {
                    let tabs = self.app.ask("tabs", json!({}))?;
                    for tab in tabs["tabs"].as_array().into_iter().flatten() {
                        self.app.ask("close", json!({"tab": tab["id"]}))?;
                    }
                } else {
                    self.app.ask("close", params.clone().into())?;
                }
            }
            "appearance" => drop(self.app.device(method, params)?),
            "relaunch" => {
                self.app.device(method, params)?;
                self.start()?;
            }
            "leave" => {
                self.app.device(method, params)?;
                let start = Instant::now();
                while !self.whole()?.active && start.elapsed() < RETURN_LIMIT {
                    std::thread::sleep(POLL);
                }
            }
            _ => return Err(format!("Unknown command {method}.")),
        }
        Ok(result)
    }

    /// Where a finger reaches the control, once it stands still; scrolls it into view first.
    fn aim(&self, target: &str, params: &Params) -> Result<Point, String> {
        let start = Instant::now();
        let mut last = None;
        let mut revealed = false;
        loop {
            let reading = self.read(params)?;
            let (window, index) = match self.located(&reading, target) {
                // What the last step opened may still be on its way.
                Err(_)
                    if last.is_none()
                        && (reading.moving.is_some() || start.elapsed() < CHANGE_LIMIT)
                        && start.elapsed() < SETTLE_LIMIT =>
                {
                    std::thread::sleep(POLL);
                    continue;
                }
                found => found?,
            };
            let control = &reading.windows[window].controls[index];
            let place = &reading.places[window][index];
            if control.states.contains(&"disabled") {
                return Err(format!("{} is disabled.", control.title()));
            }
            let is_still = last.as_ref() == Some(place) && (reading.moving.is_none() || start.elapsed() > SETTLE_LIMIT);
            if let Some(point) = place.point
                && (is_still || start.elapsed() > SETTLE_LIMIT)
            {
                return Ok(point);
            }
            if place.point.is_none() && is_still {
                // Half a row under a bar is covered too, and scrolls out from under it.
                if !revealed {
                    self.app.ask("reveal", json!({"key": place.key}))?;
                    revealed = true;
                } else if start.elapsed() > CHANGE_LIMIT {
                    return Err(match &place.over {
                        Some(over) if place.is_covered() => format!("{} is covered by {over}.", control.title()),
                        _ => format!("{} is not in view and nothing scrolls it there.", control.title()),
                    });
                }
            }
            last = Some(Place::clone(place));
            std::thread::sleep(POLL);
        }
    }

    /// The part of the screen a swipe, a pinch or a scroll goes over.
    fn area(&self, params: &Params) -> Result<Rect, String> {
        let Some(target) = text(params, "target") else { return Ok(self.whole()?.screen) };
        self.aim(target, params)?;
        let reading = self.read(params)?;
        let (window, index) = self.located(&reading, target)?;
        reading.places[window][index].visible.ok_or_else(|| format!("{target} is not in view."))
    }

    /// Moves what is in `area` by `amount` points: positive goes down the list.
    fn scroll(&self, area: Rect, amount: f64) -> Result<(), String> {
        let mut left = amount;
        while left.abs() >= 1. {
            let part = left.clamp(-area.height * 0.6, area.height * 0.6);
            let middle = area.at(0.5, 0.5);
            let from = Point { y: middle.y + part / 2., ..middle };
            let to = Point { y: middle.y - part / 2., ..middle };
            self.app.ask("touch", json!({"fingers": still_path(from, to), "duration": 0.6}))?;
            left -= part;
        }
        Ok(())
    }

    /// Scrolls until the control is in view. A long list makes its rows only as they come, so one not yet made is
    /// looked for by swiping on.
    fn reveal(&self, params: &Params) -> Result<(), String> {
        let target = needed(params, "target")?;
        let up = flag(params, "up");
        self.settle(SETTLE_LIMIT, None)?;
        for _ in 0..REVEAL_TRIES {
            let reading = self.read(params)?;
            if reading.locate(target).is_ok() {
                return self.aim(target, params).map(drop);
            }
            let list = match text(params, "in") {
                Some(list) => {
                    let (window, index) = self.located(&reading, list)?;
                    reading.places[window][index].visible
                }
                None => longest_list(&reading),
            };
            let list = list.ok_or("Nothing here scrolls. Name what does with --in.")?;
            self.scroll(list, if up { -list.height * 0.6 } else { list.height * 0.6 })?;
            let (after, _) = self.settle(SETTLE_LIMIT, Some(&reading))?;
            if after == reading {
                break;
            }
        }
        Err(self.whole()?.locate(target).err().unwrap_or_else(|| format!("{target} did not come into view.")))
    }

    // MARK: The page and the picture

    fn tabs(&self) -> Result<Value, String> {
        let mut answer = self.app.ask("tabs", json!({}))?;
        for tab in answer["tabs"].as_array_mut().into_iter().flatten() {
            tab["selected"] = tab["active"].take();
        }
        Ok(answer["tabs"].take())
    }

    fn evaluate(&self, params: &Params) -> Result<Value, String> {
        let value = self.page_value(needed(params, "script")?)?;
        if let Some(wanted) = text(params, "is") {
            let now = value.as_str().map_or_else(|| value.to_string(), str::to_owned);
            if now != wanted {
                return Err(format!("It is \"{now}\", not \"{wanted}\"."));
            }
        }
        Ok(json!({"value": value}))
    }

    fn screenshot(&self, params: &Params) -> Result<Value, String> {
        let mut params = params.clone();
        if let Some(target) = text(&params, "element").map(str::to_owned) {
            params.insert("target".into(), target.into());
            let area = self.area(&params)?;
            params.insert("area".into(), json!([area.x, area.y, area.width, area.height]));
            params.insert("screen".into(), json!(self.whole()?.screen.width));
        }
        self.app.device("screenshot", &params)
    }
}

/// How the desktop's tool, which prints the answers, calls a method.
pub fn printed(method: &str) -> String {
    match method {
        "tabs" | "eval" => method.to_owned(),
        // Each answers with a value, as `eval` does.
        "measure" | "pixel" => "eval".to_owned(),
        "page-wait" => "ui.wait".to_owned(),
        _ => format!("ui.{method}"),
    }
}

/// The page in sight, as a line.
fn page(reading: &Reading) -> Option<String> {
    let control = reading.windows.iter().flat_map(|window| &window.controls).find(|one| one.id == "browser.page")?;
    Some(format!("page \"{}\" {}", control.name, control.value.as_deref().unwrap_or_default()))
}

fn away(reading: &Reading) -> &'static str {
    if reading.active {
        ""
    } else {
        "\n(something of the system's is over the app: `screenshot` shows it, `tap x,y` answers it)"
    }
}

/// The tallest list or page in sight that is not the keyboard.
fn longest_list(reading: &Reading) -> Option<Rect> {
    let window = reading.windows.first()?;
    window
        .controls
        .iter()
        .zip(&reading.places[0])
        .filter(|(control, place)| {
            ["table", "scrollview"].contains(&control.role.as_str()) && control.id != KEYBOARD && place.point.is_some()
        })
        .filter_map(|(_, place)| place.visible)
        .max_by(|one, other| one.height.total_cmp(&other.height))
}

/// `dx,dy`
fn offset(text: &str, screen: Rect) -> Option<(f64, f64)> {
    let (x, y) = text.split_once(',')?;
    length(x.trim(), screen.width).zip(length(y.trim(), screen.height))
}

/// Points, or with `%` a share of the screen's `size`.
fn length(text: &str, size: f64) -> Option<f64> {
    match text.strip_suffix('%') {
        Some(share) => share.parse::<f64>().ok().map(|share| size * share / 100.),
        None => text.parse().ok(),
    }
}

/// `Shift+Tab` as a key and its modifiers; `Mod` is the platform's own.
fn keystroke(text: &str, platform: &str) -> Result<(String, Vec<String>), String> {
    let mut parts: Vec<&str> = text.split('+').collect();
    let key = parts.pop().filter(|key| !key.is_empty()).ok_or_else(|| format!("{text} is no key."))?;
    let modifiers = parts
        .into_iter()
        .map(|name| match name {
            "Mod" if platform == "ios" => "Meta".to_owned(),
            "Mod" => "Control".to_owned(),
            other => other.to_owned(),
        })
        .collect();
    Ok((key.to_owned(), modifiers))
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use super::*;
    use crate::tree::tests::sheet;

    /// A list of forty rows, ten in sight, of which only those in sight exist.
    #[derive(Default)]
    struct Fake {
        top: Cell<usize>,
        asked: RefCell<Vec<(String, Value)>>,
        closed: Cell<bool>,
        sheet: bool,
    }

    impl App for Fake {
        fn platform(&self) -> &str {
            "ios"
        }

        fn ask(&self, method: &str, params: Value) -> Result<Value, String> {
            if method != "tree" {
                self.asked.borrow_mut().push((method.to_owned(), params.clone()));
            }
            match method {
                "tree" if self.sheet => Ok(sheet()),
                "tree" => Ok(self.list()),
                "touch" => {
                    let path = &params["fingers"][0];
                    let y = |index: usize| path[index][1].as_f64();
                    let moved = y(1).zip(y(0)).map_or(0., |(to, from)| to - from);
                    if moved == 0. {
                        self.closed.set(true);
                    }
                    let rows = (-moved / 50.) as isize;
                    self.top.set(self.top.get().saturating_add_signed(rows).min(30));
                    Ok(json!({}))
                }
                "eval" => Ok(json!({"value": "\"Two\""})),
                _ => Ok(json!({})),
            }
        }

        fn device(&self, method: &str, _: &Params) -> Result<Value, String> {
            Ok(if method == "pixel" { json!({"color": "#102830"}) } else { json!({}) })
        }
    }

    impl Fake {
        fn list(&self) -> Value {
            let mut controls = vec![json!({"key": 1, "depth": 0, "role": "table", "id": "a.list",
                "frame": [0, 0, 400, 500], "visible": [0, 0, 400, 500], "point": [200, 250]})];
            for row in self.top.get()..self.top.get() + 10 {
                let y = (row - self.top.get()) * 50;
                controls.push(json!({"key": 10 + row % 12, "depth": 1, "role": "row", "name": format!("Row {row}"),
                    "acts": true, "frame": [0, y, 400, 50], "visible": [0, y, 400, 50], "point": [200, y + 25]}));
            }
            if !self.closed.get() {
                controls.push(json!({"key": 99, "depth": 0, "role": "button", "name": "Tip", "acts": true,
                    "frame": [0, 600, 40, 40], "visible": [0, 600, 40, 40], "point": [20, 620]}));
            }
            json!({"width": 400, "height": 800, "windows": [{"key": 7, "frame": [0, 0, 400, 800], "controls": controls}]})
        }
    }

    fn run(app: &Fake, line: &str) -> Result<Value, String> {
        let command = command::parse(&openarc_agent_cli::words(line).unwrap()).unwrap();
        Checker { app, shown: HashMap::new() }.run(&command)
    }

    #[test]
    fn a_click_lands_where_a_finger_reaches_and_tells_what_changed() {
        let app = Fake::default();
        let answer = run(&app, "click button Tip").unwrap();
        assert_eq!(answer["changes"], "- button \"Tip\" [ref=u99]");
        assert_eq!(app.asked.borrow()[0].1["fingers"], json!([[[20.0, 620.0]]]));
        assert_eq!(run(&app, "click \"Row 3\"").unwrap()["changes"], report::NO_CHANGES);
    }

    #[test]
    fn a_share_of_the_screen_is_a_point_on_any() {
        let app = Fake::default();
        assert_eq!(Checker { app: &app, shown: HashMap::new() }.here().unwrap(), ["ios", "phone"]);
        run(&app, "touch 50%,10% 25,600").unwrap();
        assert_eq!(app.asked.borrow()[0].1["fingers"], json!([[[200.0, 80.0], [25.0, 600.0]]]));
    }

    #[test]
    fn a_second_tap_follows_the_first() {
        let app = Fake::default();
        run(&app, "tap 5,5 --then 50%,10% --after 10").unwrap();
        let asked = app.asked.borrow();
        assert_eq!(asked.len(), 2);
        assert_eq!(asked[1].1["fingers"], json!([[[200.0, 80.0]]]));
    }

    #[test]
    fn flicks_follow_each_other_at_the_same_speed() {
        let app = Fake::default();
        run(&app, "touch 5,50 5,5 --then 50%,50 50%,5 --then 7,7 --ms 80 --after 10").unwrap();
        let asked = app.asked.borrow();
        assert_eq!(asked.len(), 3);
        assert_eq!(asked[1].1, json!({"fingers": [[[200.0, 50.0], [200.0, 5.0]]], "duration": 0.08}));
        assert_eq!(asked[2].1["fingers"], json!([[[7.0, 7.0]]]));
    }

    #[test]
    fn a_length_is_a_side_or_from_one_side_to_another() {
        let app = Fake::default();
        assert_eq!(run(&app, "measure height row \"Row 3\" --is 50").unwrap()["value"], 50.0);
        assert_eq!(run(&app, "measure bottom a.list top button Tip --is 80..120").unwrap()["value"], 100.0);
        assert_eq!(run(&app, "measure right button Tip right screen").unwrap()["value"], 360.0);
        assert_eq!(run(&app, "measure left button Tip --is 8").unwrap_err(), "It is 0, not 8.");
    }

    #[test]
    fn a_pixel_is_near_enough_or_named() {
        let app = Fake::default();
        assert_eq!(run(&app, "pixel 50%,10 --is #102a30").unwrap()["value"], "#102830");
        assert_eq!(run(&app, "pixel 50%,10 --is #103030").unwrap_err(), "It is #102830, not #103030.");
    }

    #[test]
    fn a_covered_or_disabled_control_is_refused() {
        let app = Fake { sheet: true, ..Fake::default() };
        assert_eq!(run(&app, "click bar.done").unwrap_err(), "button \"Done\" (@u2) is covered by settings.list.");
        assert!(run(&app, "click switch Tips").unwrap_err().ends_with("is not in view and nothing scrolls it there."));
        assert_eq!(app.asked.borrow().iter().filter(|(method, _)| method == "touch").count(), 0);
    }

    #[test]
    fn reveal_swipes_on_until_the_row_exists() {
        let app = Fake::default();
        run(&app, "reveal \"Row 25\"").unwrap();
        assert!((16..=25).contains(&app.top.get()), "{}", app.top.get());
        run(&app, "reveal \"Row 1\" --up --in a.list").unwrap();
        assert!(
            run(&app, "reveal \"Row 77\"").unwrap_err().starts_with("No control is called \"Row 77\". `snapshot -i`")
        );
    }

    #[test]
    fn a_ref_whose_row_went_to_another_is_refused() {
        let app = Fake::default();
        let mut checker = Checker { app: &app, shown: HashMap::new() };
        checker.run(&command::parse(&["snapshot".into()]).unwrap()).unwrap();
        app.top.set(12);
        let click = command::parse(&["click".into(), "@u12".into()]).unwrap();
        assert!(checker.run(&click).unwrap_err().starts_with("@u12 was row \"Row 2\" and is row \"Row 14\""));
    }

    #[test]
    fn a_file_stops_at_the_first_step_that_fails() {
        let app = Fake::default();
        let steps = command::steps(
            "! click button Save\nexpect button Tip --state not-disabled\neval document.title --is Two\n\
             expect button Tip --gone --ms 60\nclick button Tip",
            &["ios"],
        )
        .unwrap();
        let answers = Checker { app: &app, shown: HashMap::new() }.run_steps(&steps);
        assert!(answers[0]["refused"].is_string() && answers[1]["result"].is_object());
        assert_eq!(answers[2]["result"]["value"], "Two");
        assert_eq!(answers[3]["error"], "button \"Tip\" (@u99) still shows.");
        assert_eq!(answers[4]["skipped"], true);
        assert!(openarc_agent_cli::ui::run_failed("ui.run", &answers));
    }

    #[test]
    fn mod_is_the_platforms_own_modifier() {
        assert_eq!(keystroke("Mod+Shift+K", "ios"), Ok(("K".into(), vec!["Meta".into(), "Shift".into()])));
        assert_eq!(keystroke("Mod+K", "android"), Ok(("K".into(), vec!["Control".into()])));
        assert!(keystroke("Shift+", "ios").is_err());
    }
}
