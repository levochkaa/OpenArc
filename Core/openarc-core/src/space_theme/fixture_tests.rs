//! The Swift theme's answers for made-up colors, hues, wheels, themes edited on the pad and stored strings
//! (`tests/fixtures/space-theme-cases.json.gz`). `OPENARC_SPACE_THEME_FIXTURE` names a larger fixture.

use std::io::Read;

use serde_json::{Value, json};

use super::*;

fn color_of(value: &Value) -> CoreThemeColor {
    let channels: Vec<f64> = value.as_array().unwrap().iter().map(|value| value.as_f64().unwrap()).collect();
    color(channels[0], channels[1], channels[2])
}

fn value_of(color: &CoreThemeColor) -> Value {
    json!([color.red, color.green, color.blue])
}

fn wheel(name: &str) -> CoreThemeWheel {
    if name == "analogous" { CoreThemeWheel::Analogous } else { CoreThemeWheel::Complementary }
}

fn theme_of(value: &Value) -> CoreSpaceTheme {
    let text = |key: &str| value[key].as_str().unwrap();
    CoreSpaceTheme {
        colors: value["colors"].as_array().unwrap().iter().map(color_of).collect(),
        wheel: wheel(text("wheel")),
        lightness_at_center: value["lightnessAtCenter"].as_f64().unwrap(),
        saturation: value["saturation"].as_f64().unwrap(),
        intensity: value["intensity"].as_f64().unwrap(),
        noise: value["noise"].as_f64().unwrap(),
        texture: match text("texture") {
            "sand" => CoreThemeTexture::Sand,
            "denim" => CoreThemeTexture::Denim,
            "tweed" => CoreThemeTexture::Tweed,
            _ => CoreThemeTexture::Grain,
        },
        light_backdrop: false,
        pad_position: None,
        mode: match text("mode") {
            "light" => CoreThemeMode::Light,
            "dark" => CoreThemeMode::Dark,
            _ => CoreThemeMode::Automatic,
        },
    }
}

fn theme_value(theme: &CoreSpaceTheme) -> Value {
    json!({
        "colors": theme.colors.iter().map(value_of).collect::<Vec<_>>(), "wheel": wheel_name(theme.wheel),
        "lightnessAtCenter": theme.lightness_at_center, "saturation": theme.saturation, "intensity": theme.intensity,
        "noise": theme.noise, "texture": texture_name(theme.texture), "mode": mode_name(theme.mode),
    })
}

fn spoken(name: CoreThemeColorName) -> String {
    let hue = format!("{:?}", name.hue).to_lowercase();
    match name.shade {
        CoreThemeShade::Plain => hue,
        CoreThemeShade::Light => format!("light {hue}"),
        CoreThemeShade::Dark => format!("dark {hue}"),
    }
}

/// Numbers compare as doubles, so `1` and `1.0` are equal, and agree to the last digits
/// (`crate::fixture_numbers_agree`).
fn same_value(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(a), Value::Number(b)) => match (a.as_f64(), b.as_f64()) {
            (Some(a), Some(b)) => crate::fixture_numbers_agree(a, b),
            (a, b) => a == b,
        },
        (Value::Array(a), Value::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same_value(a, b)),
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len() && a.iter().all(|(key, value)| b.get(key).is_some_and(|other| same_value(value, other)))
        }
        _ => left == right,
    }
}

fn check(failures: &mut Vec<String>, label: String, got: Value, wanted: &Value) {
    if !same_value(&got, wanted) {
        failures.push(format!("{label}: {got} != {wanted}"));
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn themes_match_the_swift_ones() {
    let path = std::env::var("OPENARC_SPACE_THEME_FIXTURE")
        .map_or_else(|_| crate::manifest_dir().join("tests/fixtures/space-theme-cases.json.gz"), Into::into);
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut text).unwrap();
    let fixture: Value = serde_json::from_str(&text).unwrap();
    let (cases, want) = (&fixture["cases"], &fixture["expected"]);
    let mut failures = Vec::new();
    for (index, (input, expected)) in
        cases["colors"].as_array().unwrap().iter().zip(want["colors"].as_array().unwrap()).enumerate()
    {
        let color = color_of(input);
        let h = hsl(color.clone());
        let oklab: Vec<f64> = oklab(color.clone()).into_iter().map(f64::from).collect();
        let got = json!({
            "hsl": [h.hue, h.saturation, h.lightness], "luminance": luminance(color.clone()), "oklab": oklab,
            "css": [css_value(color.clone(), 1.0), css_value(color.clone(), 0.48)], "spoken": spoken(color_name(color.clone())),
            "white": value_of(&mixed_with_white(&color, 0.47)), "scaled": value_of(&scaled(&color, 0.3)),
            "lightness": value_of(&with_lightness(&color, 0.94)),
        });
        check(&mut failures, format!("color {index} {input}"), got, expected);
    }
    for (index, (input, expected)) in
        cases["hsls"].as_array().unwrap().iter().zip(want["hsls"].as_array().unwrap()).enumerate()
    {
        let [hue, saturation, lightness] = [0, 1, 2].map(|i| input[i].as_f64().unwrap());
        check(&mut failures, format!("hsl {index}"), value_of(&from_hsl(hue, saturation, lightness)), expected);
    }
    for (index, (input, expected)) in
        cases["wheels"].as_array().unwrap().iter().zip(want["wheels"].as_array().unwrap()).enumerate()
    {
        let (key, count, wheel) = (color_of(&input[0]), input[1].as_i64().unwrap(), wheel(input[2].as_str().unwrap()));
        let got = json!({
            "colors": colors(key.clone(), count, wheel).iter().map(value_of).collect::<Vec<_>>(),
            "preset": theme_value(&preset(key, count, wheel)),
        });
        check(&mut failures, format!("wheel {index}"), got, expected);
    }
    for (index, (input, expected)) in
        cases["themes"].as_array().unwrap().iter().zip(want["themes"].as_array().unwrap()).enumerate()
    {
        let mut theme = theme_of(&input[0]);
        let first = &expected[0];
        if Some(stored(theme.clone()).unwrap().as_str()) != first["stored"].as_str() {
            failures.push(format!("theme {index} stored: {:?} != {}", stored(theme.clone()), first["stored"]));
        }
        let palette_value = theme.colors.first().map_or(Value::Null, |key| {
            let palette = palette(key.clone());
            json!({
                "light": palette.is_light_content, "tinted": value_of(&palette.tinted_light),
                "shaded": value_of(&palette.shaded_dark), "title": value_of(&palette.title), "card": value_of(&palette.card),
                "css": css_variables(key.clone()).into_iter().map(|variable| json!([variable.name, variable.value])).collect::<Vec<_>>(),
            })
        });
        check(&mut failures, format!("theme {index} palette"), palette_value, &first["palette"]);
        check(&mut failures, format!("theme {index} script"), json!(page_script(theme.clone())), &first["script"]);
        for (step, point) in input[1].as_array().unwrap().iter().enumerate() {
            let (x, y) = (point[0].as_f64().unwrap(), point[1].as_f64().unwrap());
            theme = moving_key(theme, x - 170.0, y - 170.0);
            check(&mut failures, format!("theme {index} move {step}"), theme_value(&theme), &expected[step + 1]);
        }
        theme = match input[2].as_str().unwrap() {
            "add" => adding_color(theme),
            "remove" => removing_color(theme),
            _ => theme,
        };
        check(
            &mut failures,
            format!("theme {index} edit"),
            theme_value(&theme),
            expected.as_array().unwrap().last().unwrap(),
        );
    }
    for (index, (input, expected)) in
        cases["stored"].as_array().unwrap().iter().zip(want["stored"].as_array().unwrap()).enumerate()
    {
        let got = from_stored(input.as_str().unwrap().to_owned()).as_ref().map_or(Value::Null, theme_value);
        check(&mut failures, format!("stored {index} {input}"), got, expected);
    }
    let pages: Vec<Vec<Value>> = presets()
        .iter()
        .map(|page| {
            page.iter()
                .map(|swatch| json!({"key": value_of(&swatch.key), "count": swatch.color_count, "wheel": wheel_name(swatch.wheel)}))
                .collect()
        })
        .collect();
    check(&mut failures, "presets".to_owned(), json!(pages), &want["presets"]);
    assert!(failures.is_empty(), "{} mismatches:\n{}", failures.len(), failures[..failures.len().min(20)].join("\n"));
}
