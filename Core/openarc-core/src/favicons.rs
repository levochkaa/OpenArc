//! Choosing a site's icon on a phone: which of the page's declared icons to try first, and whether a drawn icon
//! shows on a dark background. The platform downloads, decodes and draws the icons.

use crate::bytes::Bytes;
use crate::import::foundation::{lowercased, url_scheme, url_string};
use crate::sync::text::{contains, has_prefix, has_suffix};
use crate::web::components::UrlComponents;

/// `Double(_:)` of a size: what `strtod` reads, the whole text.
fn swift_double(text: &str) -> Option<f64> {
    let lowered = text.to_ascii_lowercase();
    let unsigned = lowered.strip_prefix(['+', '-']).unwrap_or(&lowered);
    if let Some(hex) = unsigned.strip_prefix("0x") {
        let value = u64::from_str_radix(hex, 16).ok()? as f64;
        return Some(if lowered.starts_with('-') { -value } else { value });
    }
    if unsigned.is_empty() || unsigned.starts_with(['.', 'e']) && unsigned.len() == 1 {
        return None;
    }
    text.parse().ok()
}

/// How good an icon looks: square icons near 64 pixels first, then touch icons, then the rest; SVG last.
fn score(row: &[String]) -> f64 {
    let field = |index: usize| row.get(index).map(|value| lowercased(value)).unwrap_or_default();
    let (rel, sizes, kind, href) = (field(1), field(2), field(3), field(0));
    if contains(&kind, "svg") || has_suffix(&href, ".svg") {
        return -1.0;
    }
    // An icon drawn by the page is already the right size.
    if has_prefix(&href, "data:image/png") {
        return 100.0;
    }
    let side = sizes
        .split(' ')
        .filter(|size| !size.is_empty())
        .filter_map(|size| {
            let parts: Vec<&str> = size.split('x').filter(|part| !part.is_empty()).collect();
            if parts.len() == 2 { swift_double(parts[0]) } else { None }
        })
        .fold(None, |best: Option<f64>, side| Some(best.map_or(side, |best| if side > best { side } else { best })));
    let mut value = if contains(&rel, "apple-touch-icon") { 50.0 } else { 60.0 };
    if let Some(side) = side {
        value += 40.0 - (side - 64.0).abs().min(64.0) / 64.0 * 40.0;
    }
    value
}

/// The page's declared icons as `[href, rel, sizes, type]` rows, best first, then `/favicon.ico` of the page's
/// site; each address once.
#[uniffi::export(name = "core_favicon_ranked_urls")]
pub fn favicon_ranked_urls(rows: Vec<Vec<String>>, page_url_string: Option<String>) -> Vec<String> {
    // Swift's sort for short lists. A size that reads as no number (`nanxnan`) scores NaN, which Swift's sort
    // places by its own steps; the core keeps such a row where insertion leaves it.
    let rows = crate::extensions::manifest::swift_sorted(
        rows.into_iter().filter(|row| !row.is_empty()).map(|row| (score(&row), row)).collect(),
        |left: &(f64, Vec<String>), right: &(f64, Vec<String>)| left.0 > right.0,
    );
    let mut seen = std::collections::HashSet::new();
    let mut result: Vec<String> = rows
        .into_iter()
        .filter_map(|(_, row)| {
            let url = url_string(&row[0])?;
            let scheme = url_scheme(&url).map(|scheme| scheme.to_lowercase()).unwrap_or_default();
            (matches!(scheme.as_str(), "http" | "https" | "data") && seen.insert(url.clone())).then_some(url)
        })
        .collect();
    let fallback = page_url_string.and_then(|page| url_string(&page)).and_then(|page| {
        let mut components = UrlComponents::parse(&page)?;
        if !matches!(components.scheme()?.to_lowercase().as_str(), "http" | "https") {
            return None;
        }
        components.set_path("/favicon.ico");
        components.clear_query();
        components.clear_fragment();
        url_string(&components.string()?)
    });
    if let Some(fallback) = fallback.filter(|fallback| seen.insert(fallback.clone())) {
        result.push(fallback);
    }
    result
}

/// Whether the opaque part of an icon, drawn as premultiplied RGBA, is dark throughout, like a black logo on a
/// transparent background.
#[uniffi::export(name = "core_favicon_is_too_dark")]
pub fn favicon_is_too_dark(pixels: Bytes) -> bool {
    let (mut opaque, mut light) = (0_u32, 0_u32);
    for pixel in pixels.as_chunks::<4>().0 {
        if pixel[3] <= 128 {
            continue;
        }
        opaque += 1;
        let alpha = f64::from(pixel[3]);
        let value =
            (0.2126 * f64::from(pixel[0]) + 0.7152 * f64::from(pixel[1]) + 0.0722 * f64::from(pixel[2])) / alpha;
        if value > 0.35 {
            light += 1;
        }
    }
    opaque > 0 && f64::from(light) / f64::from(opaque) < 0.1
}

/// Whether nothing of an icon shows, like a canvas a page failed to draw on; an icon that could not be drawn
/// counts as blank.
#[uniffi::export(name = "core_favicon_is_blank")]
pub fn favicon_is_blank(pixels: Option<Bytes>) -> bool {
    pixels.is_none_or(|pixels| !pixels.iter().skip(3).step_by(4).any(|alpha| *alpha > 24))
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use base64::Engine;
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn favicons_match_the_swift_ones() {
        let path = std::env::var("OPENARC_FAVICON_FIXTURE")
            .map_or_else(|_| crate::manifest_dir().join("tests/fixtures/favicon-cases.json.gz"), Into::into);
        let mut raw = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut raw).unwrap();
        let fixture: Value = serde_json::from_str(&raw).unwrap();
        let input = &fixture["input"];
        let mut failures = Vec::new();
        for (item, want) in input["rankings"].as_array().unwrap().iter().zip(fixture["ranked"].as_array().unwrap()) {
            let rows: Vec<Vec<String>> = item["rows"]
                .as_array()
                .unwrap()
                .iter()
                .map(|row| row.as_array().unwrap().iter().map(|value| value.as_str().unwrap().to_owned()).collect())
                .collect();
            let got = json!(favicon_ranked_urls(rows, item["page"].as_str().map(str::to_owned)));
            if got != *want {
                failures.push(format!("rank {item}: {got} != {want}"));
            }
        }
        for (text, want) in input["pixels"].as_array().unwrap().iter().zip(fixture["pixels"].as_array().unwrap()) {
            let bytes = Bytes(base64::engine::general_purpose::STANDARD.decode(text.as_str().unwrap()).unwrap());
            let got = json!([favicon_is_too_dark(bytes.clone()), favicon_is_blank(Some(bytes))]);
            if got != *want {
                failures.push(format!("pixels: {got} != {want}"));
            }
        }
        assert!(
            failures.is_empty(),
            "{} mismatches:\n{}",
            failures.len(),
            failures[..failures.len().min(6)].join("\n")
        );
    }
}
