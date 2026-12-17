//! Engine input for a single page. Coordinates are viewport CSS pixels.
use serde_json::{Value, json};

fn keys(name: &str) -> Option<Vec<Value>> {
    let mut mask = 0;
    let mut rest = name;
    while rest != "+"
        && let Some((modifier, tail)) = rest.split_once('+')
    {
        mask |= match modifier.to_ascii_lowercase().as_str() {
            "alt" | "option" => 1,
            "ctrl" | "control" => 2,
            "meta" | "cmd" | "command" => 4,
            "shift" => 8,
            _ => return None,
        };
        rest = tail;
    }
    let key = super::key(rest.to_owned())?;
    let mut event = json!({"key":key.key,"code":key.code,"windowsVirtualKeyCode":key.virtual_code,
        "nativeVirtualKeyCode":key.virtual_code,"type":"keyUp"});
    if mask != 0 {
        event["modifiers"] = mask.into();
    }
    let up = event.clone();
    event["type"] = "rawKeyDown".into();
    if mask & 7 == 0
        && let Some(text) = key.text
    {
        event["type"] = "keyDown".into();
        event["text"] = if mask == 8 { text.to_uppercase() } else { text }.into();
    }
    Some(vec![event, up])
}

fn mouse(p: &Value) -> Option<Vec<Value>> {
    let coord = |key: &str| p[key].as_f64().filter(|n| (0.0..=100_000.0).contains(n));
    let (x, y) = (coord("x")?, coord("y")?);
    let mut events = vec![json!({"type":"mouseMoved","buttons":0,"x":x,"y":y})];
    let action = p["action"].as_str()?;
    match action {
        "move" => (),
        "click" | "double" | "drag" => {
            let mut end = (x, y);
            for count in 1..=if action == "double" { 2 } else { 1 } {
                events.push(json!({"type":"mousePressed","button":"left","buttons":1,"clickCount":count,"x":x,"y":y}));
                if action == "drag" {
                    end = (coord("toX")?, coord("toY")?);
                    for step in 1..=12 {
                        let t = step as f64 / 12.;
                        events.push(json!({"type":"mouseMoved","button":"left","buttons":1,
                            "x":x+(end.0-x)*t,"y":y+(end.1-y)*t}));
                    }
                }
                events.push(
                    json!({"type":"mouseReleased","button":"left","buttons":0,"clickCount":count,"x":end.0,"y":end.1}),
                );
            }
        }
        "scroll" => events.push(json!({"type":"mouseWheel","x":x,"y":y,"deltaY":p["dy"].as_f64()?,
            "deltaX":p["dx"].as_f64().unwrap_or(0.)})),
        _ => return None,
    }
    Some(events)
}

pub fn events(method: &str, params: &Value) -> Option<Vec<Value>> {
    match method {
        "press" => keys(params["key"].as_str()?),
        "mouse" => mouse(params),
        _ => None,
    }
}

#[uniffi::export(name = "core_agent_input_events")]
pub fn input_events(method: String, params_json: String) -> Option<String> {
    let params = serde_json::from_str(&params_json).ok()?;
    serde_json::to_string(&events(&method, &params)?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chords_and_drags_release_input() {
        let k = keys("Ctrl+Shift+k").unwrap();
        assert_eq!(k[0]["modifiers"], 10);
        assert!(k[0].get("text").is_none());
        assert_eq!(k[1]["type"], "keyUp");
        assert!(keys("Oops+Enter").is_none());
        let drag = mouse(&json!({"action":"drag","x":3,"y":4,"toX":30,"toY":20})).unwrap();
        assert_eq!(drag[2]["buttons"], 1);
        assert_eq!(drag.last().unwrap()["x"], 30.);
        assert_eq!(drag.last().unwrap()["buttons"], 0);
        assert!(mouse(&json!({"action":"click","x":-1,"y":1})).is_none());
    }
}
