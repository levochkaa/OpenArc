//! The interface as the app under check tells it, in the form `openarc ui` has on the desktop.

use openarc_core::agent::ui::{self, UiControl, UiTarget, UiWindow};
use serde_json::Value;

/// A place on the screen, in points (dp on Android).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    fn read(value: &Value) -> Option<Self> {
        let number = |index: usize| value.get(index).and_then(Value::as_f64);
        Some(Self { x: number(0)?, y: number(1)?, width: number(2)?, height: number(3)? })
    }

    pub fn side(&self, side: &str) -> f64 {
        match side {
            "left" => self.x,
            "right" => self.x + self.width,
            "top" => self.y,
            "bottom" => self.y + self.height,
            "width" => self.width,
            _ => self.height,
        }
    }

    pub fn at(&self, x: f64, y: f64) -> Point {
        Point { x: self.x + self.width * x, y: self.y + self.height * y }
    }
}

/// What the app tells of a control besides its line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Place {
    /// The app's number of it, the same while the control lives.
    pub key: i64,
    /// Whether a tap on it does something.
    pub acts: bool,
    /// All of it, also what is clipped away or off the screen.
    pub frame: Rect,
    /// The part of it on the screen that no container clips away.
    pub visible: Option<Rect>,
    /// Where a finger reaches it.
    pub point: Option<Point>,
    /// What lies over it.
    pub over: Option<String>,
}

impl Place {
    pub fn is_covered(&self) -> bool {
        self.visible.is_some() && self.point.is_none()
    }
}

/// One reading of the interface. `places` goes with `windows`: a list a window, an entry a control.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reading {
    pub windows: Vec<UiWindow>,
    pub places: Vec<Vec<Place>>,
    pub frames: Vec<Rect>,
    pub screen: Rect,
    pub keyboard: Option<Rect>,
    /// Where the page's viewport is.
    pub page: Option<Rect>,
    /// Whether the app takes touches: a system question over it does not leave it any.
    pub active: bool,
    /// Whether something is still on its way to where the app says it is.
    /// What is on its way somewhere.
    pub moving: Option<String>,
}

const KNOWN_STATES: [&str; 7] = ["checked", "selected", "expanded", "collapsed", "disabled", "focused", "covered"];
/// The id of the on-screen keyboard, which no app names.
pub const KEYBOARD: &str = "system.keyboard";

impl Reading {
    pub fn parse(answer: &Value) -> Self {
        let mut reading = Self {
            screen: Rect {
                width: answer["width"].as_f64().unwrap_or_default(),
                height: answer["height"].as_f64().unwrap_or_default(),
                ..Rect::default()
            },
            keyboard: Rect::read(&answer["keyboard"]),
            page: Rect::read(&answer["page"]),
            active: answer["active"].as_bool().unwrap_or(true),
            moving: answer["moving"].as_str().map(str::to_owned),
            ..Self::default()
        };
        for (index, window) in answer["windows"].as_array().into_iter().flatten().enumerate() {
            let mut controls = Vec::new();
            let mut places = Vec::new();
            for control in window["controls"].as_array().into_iter().flatten() {
                let (line, place) = read_control(control);
                controls.push(line);
                places.push(place);
            }
            reading.windows.push(UiWindow {
                reference: format!("w{}", window["key"].as_i64().unwrap_or_default()),
                title: window["title"].as_str().unwrap_or_default().to_owned(),
                front: index == 0,
                controls,
            });
            reading.places.push(places);
            reading.frames.push(Rect::read(&window["frame"]).unwrap_or(reading.screen));
        }
        if let (Some(frame), Some(window)) = (reading.keyboard, reading.windows.first_mut()) {
            window.controls.push(UiControl {
                role: "group".into(),
                name: "Keyboard".into(),
                id: KEYBOARD.into(),
                ..UiControl::default()
            });
            let place = Place { frame, visible: Some(frame), point: Some(frame.at(0.5, 0.5)), ..Place::default() };
            reading.places[0].push(place);
        }
        reading
    }

    /// The one window a command keeps to: by its ref or a part of its title.
    pub fn only(mut self, name: Option<&str>) -> Result<Self, String> {
        let Some(name) = name else { return Ok(self) };
        let wanted = name.to_lowercase();
        let index = self
            .windows
            .iter()
            .position(|window| window.reference == name || window.title.to_lowercase().contains(&wanted))
            .ok_or_else(|| format!("No window {name}."))?;
        self.windows = vec![self.windows.swap_remove(index)];
        self.places = vec![self.places.swap_remove(index)];
        self.frames = vec![self.frames.swap_remove(index)];
        Ok(self)
    }

    /// Where the control a target names is. Of several matches the one a finger reaches is meant: a sheet leaves the
    /// controls under it in place.
    pub fn locate(&self, target: &str) -> Result<(usize, usize), String> {
        let target = UiTarget::parse(target)?;
        let mut windows = self.windows.clone();
        for (window, places) in windows.iter_mut().zip(&self.places) {
            for (control, place) in window.controls.iter_mut().zip(places) {
                control.offscreen = control.offscreen || place.is_covered();
            }
        }
        // The desktop's tool is `openarc ui`; here its commands stand alone.
        ui::locate(&windows, &target).map_err(|message| message.replace("`openarc ui ", "`"))
    }

    /// What a person sees: without the controls that something covers whole or that are scrolled away.
    pub fn in_sight(&self) -> Vec<UiWindow> {
        self.windows
            .iter()
            .zip(&self.places)
            .map(|(window, places)| UiWindow {
                controls: window
                    .controls
                    .iter()
                    .zip(places)
                    .filter(|(_, place)| place.point.is_some())
                    .map(|(control, _)| control.clone())
                    .collect(),
                ..window.clone()
            })
            .collect()
    }

    /// The control at a place and what it holds, as the only window.
    pub fn part(&self, window: usize, index: usize) -> Vec<UiWindow> {
        let controls = &self.windows[window].controls;
        let depth = controls[index].depth;
        let end = controls[index + 1..]
            .iter()
            .position(|control| control.depth <= depth)
            .map_or(controls.len(), |count| index + 1 + count);
        let controls = controls[index..end]
            .iter()
            .map(|control| UiControl { depth: control.depth - depth, ..control.clone() })
            .collect();
        vec![UiWindow { controls, ..self.windows[window].clone() }]
    }
}

fn read_control(control: &Value) -> (UiControl, Place) {
    let text = |key: &str| control[key].as_str().unwrap_or_default().to_owned();
    let place = Place {
        key: control["key"].as_i64().unwrap_or_default(),
        acts: control["acts"].as_bool().unwrap_or_default(),
        frame: Rect::read(&control["frame"]).unwrap_or_default(),
        visible: Rect::read(&control["visible"]),
        point: control["point"][0].as_f64().zip(control["point"][1].as_f64()).map(|(x, y)| Point { x, y }),
        over: control["over"].as_str().map(str::to_owned),
    };
    let mut states: Vec<&'static str> = control["states"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|state| KNOWN_STATES.into_iter().find(|known| state == known))
        .collect();
    if place.is_covered() {
        states.push("covered");
    }
    let line = UiControl {
        depth: control["depth"].as_u64().unwrap_or_default() as usize,
        role: text("role"),
        name: text("name"),
        id: text("id"),
        reference: if place.acts { format!("u{}", place.key) } else { String::new() },
        value: control["value"].as_str().map(str::to_owned),
        states,
        person_only: false,
        offscreen: place.visible.is_none(),
    };
    (line, place)
}

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::json;

    use super::*;

    /// A page's bar under a sheet with a list that scrolls.
    pub(crate) fn sheet() -> Value {
        json!({"width": 400, "height": 800, "active": true, "keyboard": [0, 600, 400, 200], "windows": [{
            "key": 1, "title": "", "frame": [0, 0, 400, 800], "controls": [
                {"key": 2, "depth": 0, "role": "button", "name": "Done", "id": "bar.done", "acts": true,
                 "frame": [0, 700, 400, 50], "visible": [0, 700, 400, 50], "over": "settings.list"},
                {"key": 3, "depth": 0, "role": "table", "id": "settings.list", "frame": [0, 100, 400, 700],
                 "visible": [0, 100, 400, 700], "point": [200, 450]},
                {"key": 4, "depth": 1, "role": "button", "name": "Done", "id": "settings.done", "acts": true,
                 "frame": [300, 100, 100, 40], "visible": [300, 100, 100, 40], "point": [350, 120]},
                {"key": 5, "depth": 1, "role": "switch", "name": "Tips", "acts": true, "states": ["checked", "odd"],
                 "frame": [0, 900, 400, 50]},
            ],
        }]})
    }

    #[test]
    fn a_name_means_the_control_a_finger_reaches() {
        let reading = Reading::parse(&sheet());
        assert_eq!(reading.locate("button \"Done\""), Ok((0, 2)));
        assert_eq!(reading.locate("bar.done"), Ok((0, 0)));
        assert_eq!(reading.locate(KEYBOARD), Ok((0, 4)));
        assert!(reading.locate("button \"Save\"").is_err());
    }

    #[test]
    fn an_outline_marks_what_is_covered_or_scrolled_away() {
        let reading = Reading::parse(&sheet());
        let outline = ui::outline(&reading.windows, false, true);
        assert!(outline.contains("- button \"Done\" [ref=u2] [id=bar.done] [covered]"), "{outline}");
        assert!(outline.contains("- switch \"Tips\" [ref=u5] [checked] [offscreen]"), "{outline}");
        let sight = ui::outline(&reading.in_sight(), true, false);
        assert!(!sight.contains("u2") && sight.contains("u4") && !sight.contains("u5"), "{sight}");
    }

    #[test]
    fn a_part_ends_with_the_control_that_holds_it() {
        let reading = Reading::parse(&sheet());
        let part = reading.part(0, 1);
        let names: Vec<_> = part[0].controls.iter().map(|control| (control.depth, &*control.id)).collect();
        assert_eq!(names, [(0, "settings.list"), (1, "settings.done"), (1, "")]);
    }

    #[test]
    fn a_window_goes_by_its_ref_or_title() {
        let reading = Reading::parse(&sheet());
        assert!(reading.clone().only(Some("w1")).is_ok());
        assert_eq!(reading.only(Some("w9")).unwrap_err(), "No window w9.");
    }
}
