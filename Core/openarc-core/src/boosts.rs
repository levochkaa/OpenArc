//! Boosts: a site's own look and behavior (colors, a font, text size and case, its own CSS and JavaScript,
//! and elements the user hid) for a host and its subdomains, the scripts that add one to pages, and the
//! rules between this device's boosts and the synced ones. Strings compare as Swift's `==` does.

use std::sync::{Arc, Mutex, PoisonError};

use unicode_segmentation::UnicodeSegmentation;

use crate::fasthash::FastSet;
use crate::import::foundation::{lowercased, trim};
use crate::sync::boosts::{CoreSyncBoostState, non_empty_style};
use crate::sync::json::{Format, Json, Object};
use crate::sync::model::{
    CoreBoostColors, CoreBoostTextCase, CoreBoostTint, CoreSyncBoostEntry, CoreSyncBoostOperation, CoreSyncBoostRecord,
    CoreSyncBoostStyle,
};
use crate::sync::text::{canonical, has_prefix, has_suffix, order, same, same_option};
use crate::web::components::UrlComponents;

/// A site's boost as this device keeps it.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreBoost {
    /// The boost's identity across devices.
    pub sync_id: String,
    pub host: String,
    pub is_enabled: bool,
    pub css: String,
    pub java_script: String,
    /// CSS selectors of hidden elements, in the order they were zapped.
    pub zapped_selectors: Vec<String>,
    pub title: Option<String>,
    pub colors: Option<CoreBoostColors>,
    pub font_family: Option<String>,
    pub text_case: Option<CoreBoostTextCase>,
    pub text_zoom: Option<f64>,
    /// JavaScript that came from another device and waits for this one: the boost stays off here until it is turned
    /// on here. Never synced; a boost that is on holds nothing.
    pub script_held: bool,
}

impl PartialEq for CoreBoost {
    fn eq(&self, other: &Self) -> bool {
        same(&self.sync_id, &other.sync_id)
            && same(&self.host, &other.host)
            && self.is_enabled == other.is_enabled
            && same(&self.css, &other.css)
            && same(&self.java_script, &other.java_script)
            && strings_equal(&self.zapped_selectors, &other.zapped_selectors)
            && same_option(self.title.as_deref(), other.title.as_deref())
            && self.colors == other.colors
            && same_option(self.font_family.as_deref(), other.font_family.as_deref())
            && self.text_case == other.text_case
            && self.text_zoom == other.text_zoom
            && self.script_held == other.script_held
    }
}

fn strings_equal(left: &[String], right: &[String]) -> bool {
    left.len() == right.len() && left.iter().zip(right).all(|(left, right)| same(left, right))
}

/// `allSatisfy(\.isWhitespace)`: every character's first scalar is white space.
fn is_blank(text: &str) -> bool {
    text.graphemes(true).all(|character| character.chars().next().is_some_and(char::is_whitespace))
}

// MARK: - Style

/// The selector that keeps icon fonts out of the font and case rules.
pub const TEXT_SELECTOR: &str = "*:not(i, .material-symbols-outlined, .material-icons)";
pub const TEXT_ZOOM_MINIMUM: f64 = 0.9;
pub const TEXT_ZOOM_MAXIMUM: f64 = 1.5;
const TINT_DARKEST: f64 = 0.06;
const TINT_LIGHTEST: f64 = 0.97;
const TINT_STOPS: usize = 7;
const DEFAULT_SECONDARY_HUE_OFFSET: f64 = 30.0;
const INVERT_FUNCTIONS: &str = "invert(1) hue-rotate(180deg)";

pub const STYLE_ELEMENT_ID: &str = "openarc-boost-style";
pub const FILTER_ELEMENT_ID: &str = "openarc-boost-filters";
pub const TINT_FILTER_ID: &str = "openarc-boost-tint";
/// The id and name of the meta element that asks an engine to paint the colors itself (Chromium/chromium_src,
/// `openarc_boost_colors.h`), which keeps pictures out of the tint.
pub const COLORS_ELEMENT_ID: &str = "openarc-boost-colors";
/// What such an engine marks the meta element with; without it the page takes the CSS filter.
pub const PAINTED_COLORS_ATTRIBUTE: &str = "data-openarc-painted";

/// The fonts the editor's grid offers and the generic family each falls back to.
const FONTS: [(&str, &str); 20] = [
    ("Helvetica Neue", "sans-serif"),
    ("Avenir Next", "sans-serif"),
    ("Futura", "sans-serif"),
    ("Gill Sans", "sans-serif"),
    ("Optima", "sans-serif"),
    ("Arial Rounded MT Bold", "sans-serif"),
    ("Verdana", "sans-serif"),
    ("Trebuchet MS", "sans-serif"),
    ("Menlo", "monospace"),
    ("Courier New", "monospace"),
    ("Georgia", "serif"),
    ("Times New Roman", "serif"),
    ("Baskerville", "serif"),
    ("Didot", "serif"),
    ("Palatino", "serif"),
    ("Snell Roundhand", "cursive"),
    ("Bradley Hand", "cursive"),
    ("American Typewriter", "serif"),
    ("Copperplate", "serif"),
    ("Marker Felt", "fantasy"),
];

/// The family quoted, then its generic family as the fallback.
#[uniffi::export(name = "core_boost_font_css_value")]
pub fn font_css_value(family: String) -> String {
    let escaped = family.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', " ");
    let generic = FONTS.iter().find(|(name, _)| same(name, &family)).map_or("sans-serif", |(_, generic)| generic);
    format!("\"{escaped}\", {generic}")
}

/// `hue.truncatingRemainder(dividingBy: 360)`, moved into 0 up to 360.
pub fn normalized_hue(hue: f64) -> f64 {
    let value = hue % 360.0;
    if value < 0.0 { value + 360.0 } else { value }
}

/// A number as CSS takes it: at most three decimals, no trailing zeros.
#[uniffi::export(name = "core_boost_css_number")]
pub fn css_number(value: f64) -> String {
    let rounded = (value * 1000.0).round() / 1000.0;
    if rounded == rounded.round() {
        return format!("{}", rounded as i64);
    }
    let text = format!("{rounded:.3}");
    text.trim_end_matches('0').to_owned()
}

fn rgb(hue: f64, saturation: f64, lightness: f64) -> (f64, f64, f64) {
    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let sector = normalized_hue(hue) / 60.0;
    let x = chroma * (1.0 - ((sector % 2.0) - 1.0).abs());
    let (red, green, blue) = match sector as i64 {
        0 => (chroma, x, 0.0),
        1 => (x, chroma, 0.0),
        2 => (0.0, chroma, x),
        3 => (0.0, x, chroma),
        4 => (x, 0.0, chroma),
        _ => (chroma, 0.0, x),
    };
    let m = lightness - chroma / 2.0;
    (red + m, green + m, blue + m)
}

/// The tint's color for a lightness of the page, from 0 (black) to 1 (white): the dark color at the dark end,
/// turning toward the light one.
fn tint_rgb(tint: &CoreBoostTint, lightness: f64) -> (f64, f64, f64) {
    let t = lightness.clamp(0.0, 1.0);
    let secondary = normalized_hue(tint.hue + tint.secondary_hue_offset);
    let mut delta = tint.hue - secondary;
    if delta > 180.0 {
        delta -= 360.0;
    }
    if delta < -180.0 {
        delta += 360.0;
    }
    let shade = normalized_hue(secondary + delta * t);
    rgb(shade, tint.saturation, TINT_DARKEST + (TINT_LIGHTEST - TINT_DARKEST) * t)
}

/// `min(max(value, low), high)` as Swift computes it.
fn clamped(value: f64, low: f64, high: f64) -> f64 {
    let raised = if low >= value { low } else { value };
    if high < raised { high } else { raised }
}

/// The SVG filter of a tint: the page's lightness mapped onto the tint's colors, one table per channel,
/// mixed with its own colors by `original`.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreBoostTintFilter {
    pub red: Vec<f64>,
    pub green: Vec<f64>,
    pub blue: Vec<f64>,
    pub original: f64,
}

fn rounded_channel(value: f64) -> f64 {
    (clamped(value, 0.0, 1.0) * 10000.0).round() / 10000.0
}

fn tint_filter(tint: &CoreBoostTint, original_saturation: f64) -> CoreBoostTintFilter {
    let mut filter = CoreBoostTintFilter { red: Vec::new(), green: Vec::new(), blue: Vec::new(), original: 0.0 };
    for index in 0..TINT_STOPS {
        let (red, green, blue) = tint_rgb(tint, index as f64 / (TINT_STOPS - 1) as f64);
        filter.red.push(rounded_channel(red));
        filter.green.push(rounded_channel(green));
        filter.blue.push(rounded_channel(blue));
    }
    filter.original = rounded_channel(clamped(original_saturation, 0.0, 1.0));
    filter
}

fn colors_are_original(colors: &CoreBoostColors) -> bool {
    colors.tint.is_none() && !colors.inverts_lightness && colors.contrast == 1.0 && colors.brightness == 1.0
}

/// The root's filter, and media turned back so pictures keep their own lightness. The tint's map is the SVG
/// filter with `filter_id`.
fn color_rules(colors: &CoreBoostColors, filter_id: &str) -> Vec<String> {
    let mut functions = Vec::new();
    if colors.inverts_lightness {
        functions.push(INVERT_FUNCTIONS.to_owned());
    }
    if colors.tint.is_some() {
        functions.push(format!("url(#{filter_id})"));
    }
    if colors.contrast != 1.0 {
        functions.push(format!("contrast({})", css_number(colors.contrast)));
    }
    if colors.brightness != 1.0 {
        functions.push(format!("brightness({})", css_number(colors.brightness)));
    }
    if functions.is_empty() {
        return Vec::new();
    }
    let mut rules = vec![format!("html {{ filter: {} !important; }}", functions.join(" "))];
    if colors.inverts_lightness {
        rules.push(format!(
            "img, video, canvas, iframe, embed, object, svg image {{ filter: {INVERT_FUNCTIONS} !important; }}"
        ));
    }
    rules
}

/// The colors as the meta element names them for an engine that paints them: `invert`, the tint's tables
/// (`red`, `green`, `blue`) and how much of a color stays (`original`), `contrast` and `brightness`.
fn colors_content(colors: &CoreBoostColors) -> String {
    let mut parts = Vec::new();
    if colors.inverts_lightness {
        parts.push("invert".to_owned());
    }
    if let Some(tint) = &colors.tint {
        let filter = tint_filter(tint, colors.original_saturation);
        for (name, values) in [("red", &filter.red), ("green", &filter.green), ("blue", &filter.blue)] {
            let values: Vec<String> = values.iter().map(ToString::to_string).collect();
            parts.push(format!("{name} {}", values.join(" ")));
        }
        parts.push(format!("original {}", filter.original));
    }
    if colors.contrast != 1.0 {
        parts.push(format!("contrast {}", css_number(colors.contrast)));
    }
    if colors.brightness != 1.0 {
        parts.push(format!("brightness {}", css_number(colors.brightness)));
    }
    parts.join("; ")
}

impl CoreBoost {
    /// Off here because its JavaScript came from another device and waits for this one.
    pub fn holds_script(&self) -> bool {
        self.script_held && !self.is_enabled
    }

    fn has_style(&self) -> bool {
        self.colors.as_ref().is_some_and(|colors| !colors_are_original(colors))
            || self.font_family.is_some()
            || self.text_case.is_some()
            || self.zoom() != 1.0
    }

    /// Something to add to pages, whether or not the boost is on.
    fn has_content(&self) -> bool {
        !is_blank(&self.css) || !is_blank(&self.java_script) || !self.zapped_selectors.is_empty() || self.has_style()
    }

    /// Nothing worth keeping: no content and no name of its own.
    pub fn is_empty(&self) -> bool {
        !self.has_content() && self.title.is_none()
    }

    /// The page's size, 1 when the site keeps its own.
    fn zoom(&self) -> f64 {
        self.text_zoom.map_or(1.0, |zoom| clamped(zoom, TEXT_ZOOM_MINIMUM, TEXT_ZOOM_MAXIMUM))
    }

    fn active_java_script(&self) -> &str {
        if self.is_enabled && !is_blank(&self.java_script) { &self.java_script } else { "" }
    }

    /// The rules every frame of the site gets, empty while the boost is off: the font and case, the user's
    /// CSS, then one rule per zapped element.
    fn active_stylesheet(&self) -> String {
        if !self.is_enabled {
            return String::new();
        }
        let mut parts = Vec::new();
        if let Some(family) = &self.font_family {
            parts.push(format!("{TEXT_SELECTOR} {{ font-family: {} !important; }}", font_css_value(family.clone())));
        }
        if let Some(text_case) = self.text_case {
            parts.push(format!("{TEXT_SELECTOR} {{ text-transform: {} !important; }}", text_case.raw()));
        }
        if !is_blank(&self.css) {
            parts.push(self.css.clone());
        }
        parts
            .extend(self.zapped_selectors.iter().map(|selector| format!("{selector} {{ display: none !important; }}")));
        parts.join("\n")
    }

    /// The rules only the top document gets, empty while the boost is off: the page's size and its colors.
    fn active_page_stylesheet(&self) -> String {
        [self.active_zoom_stylesheet(), self.active_color_stylesheet()]
            .into_iter()
            .filter(|sheet| !sheet.is_empty())
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn active_zoom_stylesheet(&self) -> String {
        let zoom = self.zoom();
        if !self.is_enabled || zoom == 1.0 {
            return String::new();
        }
        format!("html {{ zoom: {} !important; }}", css_number(zoom))
    }

    fn active_colors(&self) -> Option<&CoreBoostColors> {
        self.colors.as_ref().filter(|colors| self.is_enabled && !colors_are_original(colors))
    }

    /// The colors as CSS filters, for an engine that does not paint them.
    fn active_color_stylesheet(&self) -> String {
        self.active_colors().map(|colors| color_rules(colors, TINT_FILTER_ID).join("\n")).unwrap_or_default()
    }

    /// The colors for an engine that paints them, empty when the page keeps its own.
    fn active_colors_content(&self) -> String {
        self.active_colors().map(colors_content).unwrap_or_default()
    }

    fn active_tint_filter(&self) -> Option<CoreBoostTintFilter> {
        if !self.is_enabled {
            return None;
        }
        let colors = self.colors.as_ref()?;
        Some(tint_filter(colors.tint.as_ref()?, colors.original_saturation))
    }
}

/// What a boost adds to pages, and what the editor reads of it.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreBoostFacts {
    pub has_content: bool,
    pub has_style: bool,
    pub is_empty: bool,
    pub zoom: f64,
    pub active_java_script: String,
    pub active_stylesheet: String,
    pub active_page_stylesheet: String,
    pub active_tint_filter: Option<CoreBoostTintFilter>,
}

#[uniffi::export(name = "core_boost_facts")]
pub fn boost_facts(boost: CoreBoost) -> CoreBoostFacts {
    CoreBoostFacts {
        has_content: boost.has_content(),
        has_style: boost.has_style(),
        is_empty: boost.is_empty(),
        zoom: boost.zoom(),
        active_java_script: boost.active_java_script().to_owned(),
        active_stylesheet: boost.active_stylesheet(),
        active_page_stylesheet: boost.active_page_stylesheet(),
        active_tint_filter: boost.active_tint_filter(),
    }
}

/// The SVG filter of a tint.
#[uniffi::export(name = "core_boost_tint_filter")]
pub fn boost_tint_filter(tint: CoreBoostTint, original_saturation: f64) -> CoreBoostTintFilter {
    tint_filter(&tint, original_saturation)
}

/// The root's filter rules of the colors.
#[uniffi::export(name = "core_boost_color_rules")]
pub fn boost_color_rules(colors: CoreBoostColors, filter_id: String) -> Vec<String> {
    color_rules(&colors, &filter_id)
}

/// The red, green and blue of a hue, saturation and lightness, each 0 to 1.
#[uniffi::export(name = "core_boost_rgb")]
pub fn boost_rgb(hue: f64, saturation: f64, lightness: f64) -> Vec<f64> {
    let (red, green, blue) = rgb(hue, saturation, lightness);
    vec![red, green, blue]
}

/// The tint's color for a lightness of the page.
#[uniffi::export(name = "core_boost_tint_rgb")]
pub fn boost_tint_rgb(tint: CoreBoostTint, lightness: f64) -> Vec<f64> {
    let (red, green, blue) = tint_rgb(&tint, lightness);
    vec![red, green, blue]
}

/// Whether the colors change nothing on the page.
#[uniffi::export(name = "core_boost_colors_are_original")]
pub fn boost_colors_are_original(colors: CoreBoostColors) -> bool {
    colors_are_original(&colors)
}

/// A hue moved into 0 up to 360.
#[uniffi::export(name = "core_boost_normalized_hue")]
pub fn boost_normalized_hue(hue: f64) -> f64 {
    normalized_hue(hue)
}

/// A tint as the editor makes one: its hue on the wheel and its saturation from 0 to 1.
#[uniffi::export(name = "core_boost_tint")]
pub fn boost_tint(hue: f64, saturation: f64, secondary_hue_offset: f64) -> CoreBoostTint {
    CoreBoostTint { hue: normalized_hue(hue), saturation: clamped(saturation, 0.0, 1.0), secondary_hue_offset }
}

/// A font the editor's grid offers and its generic family.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreBoostFont {
    pub family: String,
    pub generic: String,
}

/// The fonts the editor's grid offers, five to a row: sans, rounded and monospaced, serif, then display faces.
#[uniffi::export(name = "core_boost_fonts")]
pub fn boost_fonts() -> Vec<CoreBoostFont> {
    FONTS
        .iter()
        .map(|(family, generic)| CoreBoostFont { family: (*family).to_owned(), generic: (*generic).to_owned() })
        .collect()
}

/// The IDs a boost's elements take in a page.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreBoostElementIds {
    pub style: String,
    pub filter: String,
    pub tint: String,
    pub colors: String,
}

#[uniffi::export(name = "core_boost_element_ids")]
pub fn boost_element_ids() -> CoreBoostElementIds {
    CoreBoostElementIds {
        style: STYLE_ELEMENT_ID.to_owned(),
        filter: FILTER_ELEMENT_ID.to_owned(),
        tint: TINT_FILTER_ID.to_owned(),
        colors: COLORS_ELEMENT_ID.to_owned(),
    }
}

/// The name lists and the editor show: the boost's own unless blank.
#[uniffi::export(name = "core_boost_display_title")]
pub fn boost_display_title(title: Option<String>) -> Option<String> {
    title.filter(|title| !is_blank(title))
}

/// The scripts that let the user hide page elements by clicking them.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreBoostZapScripts {
    /// Starts zapping: the element under the pointer is outlined, a click hides it and records its
    /// selector, Escape ends. Answers "started", or "active" when the page already zaps.
    pub start: String,
    /// The elements zapped since the last poll, and whether zapping ended.
    pub poll: String,
    /// Ends zapping and answers as the poll does.
    pub stop: String,
}

#[uniffi::export(name = "core_boost_zap_scripts")]
pub fn boost_zap_scripts() -> CoreBoostZapScripts {
    CoreBoostZapScripts { start: ZAP_START.to_owned(), poll: ZAP_POLL.to_owned(), stop: ZAP_STOP.to_owned() }
}

const ZAP_START: &str = r#"(function () {
  if (window.__openArcZap) return 'active';
  var picked = [];
  var done = false;
  var current = null;
  var box = document.createElement('div');
  box.setAttribute('aria-hidden', 'true');
  box.style.cssText = 'position:fixed;z-index:2147483647;pointer-events:none;display:none;box-sizing:border-box;'
    + 'border:2px solid #ff453a;background:rgba(255,69,58,0.16);border-radius:4px;';
  (document.body || document.documentElement).appendChild(box);
  function stable(name) { return /^[A-Za-z_-][\w-]*$/.test(name) && !/\d{4,}/.test(name); }
  function part(element) {
    if (element.id && stable(element.id)) return '#' + CSS.escape(element.id);
    var text = element.tagName.toLowerCase();
    var classes = Array.prototype.filter.call(element.classList, stable).slice(0, 2);
    for (var i = 0; i < classes.length; i++) text += '.' + CSS.escape(classes[i]);
    var parent = element.parentElement;
    if (parent) {
      var same = Array.prototype.filter.call(parent.children, function (child) { return child.matches(text); });
      if (same.length > 1) {
        var tag = element.tagName.toLowerCase();
        var index = Array.prototype.filter.call(parent.children, function (child) {
          return child.tagName === element.tagName;
        }).indexOf(element) + 1;
        text = tag + ':nth-of-type(' + index + ')';
        for (var j = 0; j < classes.length; j++) text += '.' + CSS.escape(classes[j]);
      }
    }
    return text;
  }
  function selectorFor(element) {
    var parts = [];
    while (element && element.nodeType === 1 && element !== document.documentElement) {
      parts.unshift(part(element));
      var selector = parts.join(' > ');
      try { if (document.querySelectorAll(selector).length === 1) return selector; } catch (e) {}
      if (element === document.body) break;
      element = element.parentElement;
    }
    return parts.length ? parts.join(' > ') : null;
  }
  function target(event) {
    var element = event.target;
    if (!(element instanceof Element) || element === box) return null;
    if (element === document.documentElement || element === document.body) return null;
    return element;
  }
  function onMove(event) {
    current = target(event);
    if (!current) { box.style.display = 'none'; return; }
    var rect = current.getBoundingClientRect();
    box.style.display = 'block';
    box.style.left = rect.left + 'px';
    box.style.top = rect.top + 'px';
    box.style.width = rect.width + 'px';
    box.style.height = rect.height + 'px';
  }
  function swallow(event) {
    event.preventDefault();
    event.stopPropagation();
    event.stopImmediatePropagation();
  }
  function onClick(event) {
    swallow(event);
    var element = target(event);
    if (!element) return;
    var selector = selectorFor(element);
    if (selector) {
      picked.push(selector);
      element.style.setProperty('display', 'none', 'important');
    }
    current = null;
    box.style.display = 'none';
  }
  function onKey(event) {
    if (event.key === 'Escape') { swallow(event); stop(); }
  }
  var listeners = [
    ['mousemove', onMove], ['mouseover', onMove], ['click', onClick], ['keydown', onKey],
    ['mousedown', swallow], ['mouseup', swallow], ['pointerdown', swallow], ['pointerup', swallow],
    ['auxclick', swallow], ['dblclick', swallow], ['contextmenu', swallow],
  ];
  listeners.forEach(function (pair) { window.addEventListener(pair[0], pair[1], true); });
  function stop() {
    if (done) return;
    done = true;
    listeners.forEach(function (pair) { window.removeEventListener(pair[0], pair[1], true); });
    box.remove();
  }
  Object.defineProperty(window, '__openArcZap', { configurable: true, value: {
    take: function () { return JSON.stringify({ picked: picked.splice(0), done: done }); },
    stop: stop,
  } });
  return 'started';
})()"#;

const ZAP_POLL: &str = r#"(function () {
  var zap = window.__openArcZap;
  if (!zap) return JSON.stringify({ picked: [], done: true });
  var answer = zap.take();
  if (JSON.parse(answer).done) delete window.__openArcZap;
  return answer;
})()"#;

const ZAP_STOP: &str = r#"(function () {
  var zap = window.__openArcZap;
  if (!zap) return JSON.stringify({ picked: [], done: true });
  zap.stop();
  var answer = zap.take();
  delete window.__openArcZap;
  return answer;
})()"#;

// MARK: - Hosts

/// A host as boosts store it: lowercased, without trailing dots or a leading `www.`; `None` when nothing is
/// left.
#[uniffi::export(name = "core_boost_normalized_host")]
pub fn normalized_host(host: String) -> Option<String> {
    let mut host = lowercased(trim(&host));
    while has_suffix(&host, ".") {
        let mut characters: Vec<&str> = host.graphemes(true).collect();
        characters.pop();
        host = characters.concat();
    }
    if has_prefix(&host, "www.") {
        let rest: String = host.graphemes(true).skip(4).collect();
        if rest.graphemes(true).any(|character| character == ".") {
            host = rest;
        }
    }
    (!host.is_empty()).then_some(host)
}

/// The site of a web address: its normalized host. `None` for other schemes.
#[uniffi::export(name = "core_boost_host")]
pub fn host_of_url(url: String) -> Option<String> {
    let components = UrlComponents::parse(&url)?;
    let scheme = lowercased(&components.scheme()?);
    if scheme != "http" && scheme != "https" {
        return None;
    }
    normalized_host(components.host()?)
}

/// The host, then each parent domain: `a.b.c`, `b.c`, `c`.
#[uniffi::export(name = "core_boost_candidate_hosts")]
pub fn candidate_hosts(host: String) -> Vec<String> {
    let mut candidates = Vec::new();
    let mut rest = host.as_str();
    while !rest.is_empty() {
        candidates.push(rest.to_owned());
        let Some((dot, _)) = rest.grapheme_indices(true).find(|(_, character)| *character == ".") else {
            break;
        };
        rest = &rest[dot + 1..];
    }
    candidates
}

/// The places of `host`'s boosts, in list order.
fn positions(boosts: &[CoreBoost], host: &str) -> Vec<usize> {
    boosts.iter().enumerate().filter(|(_, boost)| same(&boost.host, host)).map(|(index, _)| index).collect()
}

/// The boosts of the closest domain that has any, on or off, in list order.
fn matching(boosts: &[CoreBoost], url: &str) -> Vec<usize> {
    let Some(host) = host_of_url(url.to_owned()) else { return Vec::new() };
    candidate_hosts(host)
        .iter()
        .map(|candidate| positions(boosts, candidate))
        .find(|found| !found.is_empty())
        .unwrap_or_default()
}

/// The boosts a page applies: those of the closest domain with a boost that is on and adds something, each
/// of them that is on and adds something, in list order.
fn applicable(boosts: &[CoreBoost], url: &str) -> Vec<usize> {
    let Some(host) = host_of_url(url.to_owned()) else { return Vec::new() };
    candidate_hosts(host)
        .iter()
        .map(|candidate| {
            positions(boosts, candidate)
                .into_iter()
                .filter(|&index| boosts[index].is_enabled && boosts[index].has_content())
                .collect::<Vec<_>>()
        })
        .find(|found| !found.is_empty())
        .unwrap_or_default()
}

#[cfg(test)]
pub fn boosts_matching(boosts: Vec<CoreBoost>, url: String) -> Option<u32> {
    matching(&boosts, &url).first().map(|&index| index as u32)
}

#[cfg(test)]
pub fn boosts_applicable(boosts: Vec<CoreBoost>, url: String) -> Option<u32> {
    applicable(&boosts, &url).first().map(|&index| index as u32)
}

/// The host whose boost a page edits: the closest existing one, else the page's own site.
#[cfg(test)]
pub fn boosts_editable_host(boosts: Vec<CoreBoost>, url: String) -> Option<String> {
    matching(&boosts, &url).first().map(|&index| boosts[index].host.clone()).or_else(|| host_of_url(url))
}

/// The boosts with `boost`, just changed, kept under `host` in the place of the boost with its identity: zapped
/// selectors once each and none blank, colors and size that change nothing and a blank name left out. A boost
/// left with nothing to add and no name goes. A site may have several boosts.
#[uniffi::export(name = "core_boosts_putting")]
pub fn boosts_putting(mut boosts: Vec<CoreBoost>, mut boost: CoreBoost, host: String) -> Vec<CoreBoost> {
    boost.host.clone_from(&host);
    let mut seen = FastSet::default();
    boost.zapped_selectors.retain(|selector| !is_blank(selector) && seen.insert(canonical(selector).into_owned()));
    if boost.colors.as_ref().is_some_and(colors_are_original) {
        boost.colors = None;
    }
    if boost.text_zoom == Some(1.0) {
        boost.text_zoom = None;
    }
    if boost.title.as_deref().is_some_and(is_blank) {
        boost.title = None;
    }
    match boosts.iter().position(|existing| same(&existing.sync_id, &boost.sync_id)) {
        Some(index) if boost.is_empty() => {
            boosts.remove(index);
        }
        Some(index) => boosts[index] = boost,
        None if !boost.is_empty() => boosts.push(boost),
        None => {}
    }
    boosts
}

// MARK: - Scripts

/// What a page's style element, colors meta element and SVG filter hold for a boost. The top document takes
/// the page's size and its colors: painted by the engine when it can (`colors`), else as CSS filters
/// (`color_stylesheet`, with the tint's SVG filter).
#[derive(Clone, Debug, Default, PartialEq, uniffi::Record)]
pub struct CoreBoostStyle {
    pub stylesheet: String,
    pub page_stylesheet: String,
    pub color_stylesheet: String,
    pub colors: String,
    pub tint: Option<CoreBoostTintFilter>,
}

impl CoreBoostStyle {
    fn of(boost: Option<&CoreBoost>) -> Self {
        boost.map_or_else(Self::default, |boost| Self {
            stylesheet: boost.active_stylesheet(),
            page_stylesheet: boost.active_zoom_stylesheet(),
            color_stylesheet: boost.active_color_stylesheet(),
            colors: boost.active_colors_content(),
            tint: boost.active_tint_filter(),
        })
    }

    /// Several boosts on one page: every stylesheet in list order, so a later boost wins ties, and the page's
    /// size and colors and the tint of the last boost that has them.
    fn of_all(boosts: &[&CoreBoost]) -> Self {
        match boosts {
            [] => Self::default(),
            [boost] => Self::of(Some(boost)),
            _ => {
                let page = boosts.iter().rev().find(|boost| !boost.active_page_stylesheet().is_empty());
                Self {
                    stylesheet: boosts
                        .iter()
                        .map(|boost| boost.active_stylesheet())
                        .filter(|sheet| !sheet.is_empty())
                        .collect::<Vec<_>>()
                        .join("\n"),
                    page_stylesheet: page.map(|boost| boost.active_zoom_stylesheet()).unwrap_or_default(),
                    color_stylesheet: page.map(|boost| boost.active_color_stylesheet()).unwrap_or_default(),
                    colors: page.map(|boost| boost.active_colors_content()).unwrap_or_default(),
                    tint: boosts.iter().rev().find_map(|boost| boost.active_tint_filter()),
                }
            }
        }
    }

    fn is_empty(&self) -> bool {
        self.stylesheet.is_empty()
            && self.page_stylesheet.is_empty()
            && self.color_stylesheet.is_empty()
            && self.colors.is_empty()
            && self.tint.is_none()
    }
}

/// A JavaScript literal for a JSON value, as `JSONEncoder` with `.withoutEscapingSlashes` writes it, line and
/// paragraph separators escaped.
fn literal(value: &Json) -> String {
    value
        .write(Format { sorted_keys: false, escapes_slashes: false })
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .map_or_else(|| "null".to_owned(), |text| text.replace('\u{2028}', "\\u2028").replace('\u{2029}', "\\u2029"))
}

fn string_literal(text: &str) -> String {
    literal(&Json::String(text.to_owned()))
}

fn numbers(values: &[f64]) -> Json {
    Json::Array(values.iter().map(|value| Json::Double(*value)).collect())
}

fn tint_literal(tint: Option<&CoreBoostTintFilter>) -> String {
    tint.map_or_else(
        || "null".to_owned(),
        |tint| {
            literal(
                &Object::new()
                    .put("red", numbers(&tint.red))
                    .put("green", numbers(&tint.green))
                    .put("blue", numbers(&tint.blue))
                    .put("original", Json::Double(tint.original))
                    .build(),
            )
        },
    )
}

/// Puts the stylesheet last in the document, replacing an earlier one, and moves it last again once the
/// page is parsed, so its rules win ties. The top document also takes the page rules and the colors: a meta
/// element an engine that paints them marks, else the CSS filters and the tint's SVG filter. An empty style
/// removes them all.
#[uniffi::export(name = "core_boost_style_script")]
pub fn style_script(style: CoreBoostStyle) -> String {
    format!(
        r#"(function () {{
  var isTop = !window.top || window.top === window;
  var css = {css};
  var pageCSS = {page};
  if (isTop && pageCSS) css = css ? css + '\n' + pageCSS : pageCSS;
  var colorCSS = isTop ? {color_css} : '';
  var colors = isTop ? {colors} : '';
  var tint = isTop ? {tint} : null;
  var id = {id};
  var filterID = {filter};
  var tintID = {tint_id};
  var colorsID = {colors_id};
  var painted = {painted};
  var tintKey = tint ? JSON.stringify(tint) : '';
  function node(name, attributes, parent) {{
    var element = document.createElementNS('http://www.w3.org/2000/svg', name);
    for (var key in attributes) element.setAttribute(key, attributes[key]);
    if (parent) parent.appendChild(element);
    return element;
  }}
  function filterElement() {{
    var svg = node('svg', {{
      id: filterID, 'aria-hidden': 'true', 'data-key': tintKey, width: '0', height: '0',
      style: 'position:absolute;width:0;height:0;overflow:hidden;pointer-events:none',
    }});
    var filter = node('filter', {{
      id: tintID, 'color-interpolation-filters': 'sRGB', x: '0', y: '0', width: '100%', height: '100%',
    }}, svg);
    node('feColorMatrix', {{
      type: 'matrix', result: 'lightness',
      values: '0.2126 0.7152 0.0722 0 0 0.2126 0.7152 0.0722 0 0 0.2126 0.7152 0.0722 0 0 0 0 0 1 0',
    }}, filter);
    var map = node('feComponentTransfer', {{ in: 'lightness', result: 'tinted' }}, filter);
    node('feFuncR', {{ type: 'table', tableValues: tint.red.join(' ') }}, map);
    node('feFuncG', {{ type: 'table', tableValues: tint.green.join(' ') }}, map);
    node('feFuncB', {{ type: 'table', tableValues: tint.blue.join(' ') }}, map);
    node('feComposite', {{
      in: 'tinted', in2: 'SourceGraphic', operator: 'arithmetic',
      k1: '0', k2: String(1 - tint.original), k3: String(tint.original), k4: '0',
    }}, filter);
    return svg;
  }}
  function paintsColors(root) {{
    var meta = document.getElementById(colorsID);
    if (!colors || !root) {{ if (meta) meta.remove(); return false; }}
    if (!meta) {{
      meta = document.createElement('meta');
      meta.setAttribute('id', colorsID);
      meta.setAttribute('name', colorsID);
    }}
    if (meta.getAttribute('content') !== colors) meta.setAttribute('content', colors);
    if (meta.parentNode !== root) root.appendChild(meta);
    if (meta.hasAttribute(painted)) return true;
    meta.remove();
    return false;
  }}
  function apply() {{
    var root = document.documentElement;
    var style = document.getElementById(id);
    var svg = document.getElementById(filterID);
    var native = paintsColors(root);
    var sheet = native || !colorCSS ? css : css ? css + '\n' + colorCSS : colorCSS;
    var filter = native ? null : tint;
    if (svg && (!filter || svg.getAttribute('data-key') !== tintKey)) {{ svg.remove(); svg = null; }}
    if (!sheet && !colors) {{ if (style) style.remove(); return; }}
    if (!root) {{ document.addEventListener('readystatechange', apply, {{ once: true }}); return; }}
    if (!sheet) {{ if (style) style.remove(); return; }}
    if (filter && !svg) svg = filterElement();
    if (svg && svg.parentNode !== root) root.appendChild(svg);
    if (!style) {{ style = document.createElement('style'); style.id = id; }}
    if (style.textContent !== sheet) style.textContent = sheet;
    if (style.parentNode !== root || style.nextSibling) root.appendChild(style);
  }}
  apply();
  if ((css || colorCSS || colors) && document.readyState === 'loading') {{
    document.addEventListener('DOMContentLoaded', apply, {{ once: true }});
  }}
}})();"#,
        css = string_literal(&style.stylesheet),
        page = string_literal(&style.page_stylesheet),
        color_css = string_literal(&style.color_stylesheet),
        colors = string_literal(&style.colors),
        tint = tint_literal(style.tint.as_ref()),
        id = string_literal(STYLE_ELEMENT_ID),
        filter = string_literal(FILTER_ELEMENT_ID),
        tint_id = string_literal(TINT_FILTER_ID),
        colors_id = string_literal(COLORS_ELEMENT_ID),
        painted = string_literal(PAINTED_COLORS_ATTRIBUTE),
    )
}

/// Runs the user's JavaScript once per document, after the page is parsed.
#[uniffi::export(name = "core_boost_java_script_script")]
pub fn java_script_script(java_script: String) -> String {
    format!(
        r"(function () {{
  if (window.__openArcBoostRan) return;
  window.__openArcBoostRan = true;
  function run() {{
    try {{
{java_script}
    }} catch (error) {{
      console.error('Boost:', error);
    }}
  }}
  if (document.readyState === 'loading') {{
    document.addEventListener('DOMContentLoaded', run, {{ once: true }});
  }} else {{
    run();
  }}
}})();"
    )
}

/// The JavaScript of every boost on a page, each in its own `try`, so one boost's mistake leaves the others
/// running.
fn combined_java_script(boosts: &[&CoreBoost]) -> String {
    let scripts: Vec<&str> =
        boosts.iter().map(|boost| boost.active_java_script()).filter(|script| !script.is_empty()).collect();
    match scripts.as_slice() {
        [] => String::new(),
        [script] => (*script).to_owned(),
        _ => scripts
            .iter()
            .map(|script| format!("try {{\n{script}\n}} catch (error) {{\n  console.error('Boost:', error);\n}}"))
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

fn document_scripts(boosts: &[&CoreBoost]) -> Vec<String> {
    let mut scripts = Vec::new();
    let style = CoreBoostStyle::of_all(boosts);
    if !style.is_empty() {
        scripts.push(style_script(style));
    }
    let java_script = combined_java_script(boosts);
    if !java_script.is_empty() {
        scripts.push(java_script_script(java_script));
    }
    scripts
}

/// The scripts a new document of the boost runs, stylesheet first.
#[uniffi::export(name = "core_boost_document_scripts")]
pub fn boost_document_scripts(boost: CoreBoost) -> Vec<String> {
    document_scripts(&[&boost])
}

/// WebKit's user scripts: every boost's scripts, each run only where its boost is the one that applies. They
/// run in every frame at document start.
#[uniffi::export(name = "core_boost_webkit_user_scripts")]
pub fn webkit_user_scripts(boosts: Vec<CoreBoost>) -> Vec<String> {
    let active: Vec<&CoreBoost> = boosts.iter().filter(|boost| boost.is_enabled && boost.has_content()).collect();
    if active.is_empty() {
        return Vec::new();
    }
    let hosts = literal(&Json::Array(active.iter().map(|boost| Json::String(boost.host.clone())).collect()));
    // The boosts of one site run as one set of scripts: they share the page's style element.
    let mut sites: Vec<Vec<&CoreBoost>> = Vec::new();
    for boost in active {
        match sites.iter_mut().find(|site| same(&site[0].host, &boost.host)) {
            Some(site) => site.push(boost),
            None => sites.push(vec![boost]),
        }
    }
    sites
        .into_iter()
        .flat_map(|site| {
            let host = string_literal(&site[0].host);
            let hosts = hosts.clone();
            document_scripts(&site).into_iter().map(move |script| {
                format!(
                    r"(function () {{
  var hosts = {hosts};
  var host = location.hostname.toLowerCase().replace(/\.+$/, '');
  for (;;) {{
    if (hosts.indexOf(host) >= 0) break;
    var dot = host.indexOf('.');
    if (dot < 0) return;
    host = host.slice(dot + 1);
  }}
  if (host !== {host}) return;
{script}
}})();"
                )
            })
        })
        .collect()
}

/// What an open page needs after the boosts changed.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreBoostRefresh {
    None,
    /// The page's stylesheet changed: this script puts the new one in place.
    Restyle {
        script: String,
    },
    /// The page's JavaScript changed, which only a new document undoes or runs.
    Reload,
}

fn refresh(url: &str, old: &[CoreBoost], new: &[CoreBoost]) -> CoreBoostRefresh {
    let before: Vec<&CoreBoost> = applicable(old, url).into_iter().map(|index| &old[index]).collect();
    let after: Vec<&CoreBoost> = applicable(new, url).into_iter().map(|index| &new[index]).collect();
    if before == after {
        return CoreBoostRefresh::None;
    }
    if !same(&combined_java_script(&before), &combined_java_script(&after)) {
        return CoreBoostRefresh::Reload;
    }
    let style = CoreBoostStyle::of_all(&after);
    let old_style = CoreBoostStyle::of_all(&before);
    if same(&style.stylesheet, &old_style.stylesheet)
        && same(&style.page_stylesheet, &old_style.page_stylesheet)
        && same(&style.color_stylesheet, &old_style.color_stylesheet)
        && style.colors == old_style.colors
        && style.tint == old_style.tint
    {
        return CoreBoostRefresh::None;
    }
    CoreBoostRefresh::Restyle { script: style_script(style) }
}

#[cfg(test)]
pub fn boost_refresh(url: String, old: Vec<CoreBoost>, new: Vec<CoreBoost>) -> CoreBoostRefresh {
    refresh(&url, &old, &new)
}

/// The elements zapped since the last poll, and whether zapping ended.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreZapPoll {
    pub picked: Vec<String>,
    pub done: bool,
}

/// A zap poll's answer as `JSONDecoder` reads it.
#[uniffi::export(name = "core_boost_zap_poll")]
pub fn zap_poll(json: Option<String>) -> Option<CoreZapPoll> {
    let value = crate::foundation_json::parse(json?.as_bytes(), false)?;
    let object = value.as_object()?;
    let picked = object
        .get("picked")?
        .as_array()?
        .iter()
        .map(|item| item.as_str().map(str::to_owned))
        .collect::<Option<Vec<_>>>()?;
    let done = object.get("done")?.as_bool()?;
    Some(CoreZapPoll { picked, done })
}

/// The boosts both page engines read as documents start, kept on this side so a document does not send them
/// across again.
#[derive(Default, uniffi::Object)]
pub struct CoreBoostCatalog {
    boosts: Mutex<Vec<CoreBoost>>,
}

#[uniffi::export]
impl CoreBoostCatalog {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn update(&self, boosts: Vec<CoreBoost>) {
        *self.boosts.lock().unwrap_or_else(PoisonError::into_inner) = boosts;
    }

    /// The scripts a new document of the address runs, stylesheet first.
    pub fn document_scripts(&self, url: String) -> Vec<String> {
        let boosts = self.boosts();
        let applied: Vec<&CoreBoost> = applicable(&boosts, &url).into_iter().map(|index| &boosts[index]).collect();
        document_scripts(&applied)
    }

    /// The places of the boosts of the closest domain that has any, on or off.
    pub fn matching(&self, url: String) -> Vec<u32> {
        matching(&self.boosts(), &url).into_iter().map(|index| index as u32).collect()
    }

    /// The places of the boosts a page applies: the closest domain's boosts that are on and add something.
    pub fn applicable(&self, url: String) -> Vec<u32> {
        applicable(&self.boosts(), &url).into_iter().map(|index| index as u32).collect()
    }

    /// The host whose boosts a page edits: the closest one that has any, else the page's own site.
    pub fn editable_host(&self, url: String) -> Option<String> {
        let boosts = self.boosts();
        matching(&boosts, &url).first().map(|&index| boosts[index].host.clone()).or_else(|| host_of_url(url))
    }

    /// What each open page needs when these boosts become `updated`.
    pub fn refreshes(&self, updated: Arc<CoreBoostCatalog>, urls: Vec<String>) -> Vec<CoreBoostRefresh> {
        // Each list is copied out under its own lock, so one catalog may be both.
        let old = self.boosts().clone();
        let new = updated.boosts().clone();
        urls.iter().map(|url| refresh(url, &old, &new)).collect()
    }
}

impl CoreBoostCatalog {
    fn boosts(&self) -> std::sync::MutexGuard<'_, Vec<CoreBoost>> {
        self.boosts.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

// MARK: - Sharing

/// The request that shares a boost by link (`POST /v1/shares`, kind `boost`), as JSON: the site and everything the
/// boost changes there, on for whoever adds it.
#[uniffi::export(name = "core_boost_share_request")]
pub fn boost_share_request(boost: CoreBoost) -> String {
    let mut record = sync_record(&boost);
    record.is_enabled = true;
    let request = Object::new()
        .put("kind", Json::string("boost"))
        .put("sourceID", Json::string(&boost.sync_id))
        .put("boost", crate::sync::codec::boost_record_json(&record))
        .build();
    String::from_utf8(request.write(Format::SORTED).unwrap_or_default()).unwrap_or_default()
}

/// A shared boost (the link's `boost`, as JSON) as this device keeps it under `sync_id`: on, and without its
/// JavaScript unless `keeps_java_script`. `None` when it does not read or names no site.
#[uniffi::export(name = "core_boost_from_share")]
pub fn boost_from_share(boost_json: String, sync_id: String, keeps_java_script: bool) -> Option<CoreBoost> {
    let value = crate::sync::json::parse(boost_json.as_bytes()).ok()?;
    let record = crate::sync::codec::boost_record(&value).ok()?;
    let host = normalized_host(record.host)?;
    let style = record.style.unwrap_or_default();
    Some(CoreBoost {
        sync_id,
        host,
        is_enabled: true,
        script_held: false,
        css: record.css,
        java_script: if keeps_java_script { record.java_script } else { String::new() },
        zapped_selectors: record.zapped_selectors,
        title: record.title.filter(|title| !is_blank(title)),
        colors: style.colors,
        font_family: style.font_family,
        text_case: style.text_case,
        text_zoom: style.text_zoom,
    })
}

/// Shuffle: a new tint at a random hue and saturation, and a random font other than the boost's, from `seed`; the
/// rest of the boost stays.
#[uniffi::export(name = "core_boost_shuffled")]
pub fn boost_shuffled(boost: CoreBoost, seed: u64) -> CoreBoost {
    // SplitMix64: a few well-spread numbers from one seed.
    let mut state = seed;
    let mut next = || {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    };
    let current = boost.colors.clone().unwrap_or(CoreBoostColors {
        tint: None,
        inverts_lightness: false,
        contrast: 1.0,
        brightness: 1.0,
        original_saturation: 0.0,
    });
    let offset = current.tint.as_ref().map_or(DEFAULT_SECONDARY_HUE_OFFSET, |tint| tint.secondary_hue_offset);
    let tint = boost_tint(next() * 360.0, 0.45 + next() * 0.5, offset);
    let choices: Vec<&str> = FONTS
        .iter()
        .map(|(family, _)| *family)
        .filter(|family| !boost.font_family.as_deref().is_some_and(|current| same(current, family)))
        .collect();
    let font = choices[((next() * choices.len() as f64) as usize).min(choices.len() - 1)];
    CoreBoost {
        colors: Some(CoreBoostColors { tint: Some(tint), ..current }),
        font_family: Some(font.to_owned()),
        ..boost
    }
}

// MARK: - Sync

fn bounded(value: f64, low: f64, high: f64, fallback: f64) -> f64 {
    if value.is_finite() { clamped(value, low, high) } else { fallback }
}

/// A boost's style with every number moved into the bounds sync accepts.
fn sync_style(boost: &CoreBoost) -> CoreSyncBoostStyle {
    CoreSyncBoostStyle {
        colors: boost.colors.as_ref().map(|colors| CoreBoostColors {
            tint: colors.tint.as_ref().map(|tint| CoreBoostTint {
                hue: normalized_hue(bounded(tint.hue, 0.0, 360.0, 0.0)),
                saturation: clamped(bounded(tint.saturation, 0.0, 1.0, 0.0), 0.0, 1.0),
                secondary_hue_offset: bounded(tint.secondary_hue_offset, -360.0, 360.0, DEFAULT_SECONDARY_HUE_OFFSET),
            }),
            inverts_lightness: colors.inverts_lightness,
            contrast: bounded(colors.contrast, 0.0, 4.0, 1.0),
            brightness: bounded(colors.brightness, 0.0, 4.0, 1.0),
            original_saturation: bounded(colors.original_saturation, 0.0, 1.0, 0.0),
        }),
        font_family: boost.font_family.clone(),
        text_case: boost.text_case,
        text_zoom: boost.text_zoom.map(|zoom| bounded(zoom, 0.25, 4.0, 1.0)),
    }
}

/// What sync carries besides the identity: the whole boost, name and styling included.
fn sync_record(boost: &CoreBoost) -> CoreSyncBoostRecord {
    CoreSyncBoostRecord {
        host: boost.host.clone(),
        is_enabled: boost.is_enabled,
        css: boost.css.clone(),
        java_script: boost.java_script.clone(),
        zapped_selectors: boost.zapped_selectors.clone(),
        title: boost.title.clone().filter(|title| !is_blank(title)),
        style: non_empty_style(sync_style(boost)),
    }
}

/// A boost's style with every number moved into the bounds sync accepts.
#[uniffi::export(name = "core_boost_sync_style")]
pub fn boost_sync_style(boost: CoreBoost) -> CoreSyncBoostStyle {
    sync_style(&boost)
}

#[uniffi::export(name = "core_boost_sync_record")]
pub fn boost_sync_record(boost: CoreBoost) -> CoreSyncBoostRecord {
    sync_record(&boost)
}

/// A synced boost as this device keeps it.
#[uniffi::export(name = "core_boost_from_sync")]
pub fn boost_from_sync(entry: CoreSyncBoostEntry) -> CoreBoost {
    let style = entry.record.style.unwrap_or_default();
    CoreBoost {
        sync_id: entry.id,
        host: entry.record.host,
        is_enabled: entry.record.is_enabled,
        css: entry.record.css,
        java_script: entry.record.java_script,
        zapped_selectors: entry.record.zapped_selectors,
        title: entry.record.title,
        colors: style.colors,
        font_family: style.font_family,
        text_case: style.text_case,
        text_zoom: style.text_zoom,
        script_held: false,
    }
}

/// Synced JavaScript runs on a device only once it was turned on there: a boost new here, or one whose script changed
/// elsewhere, shows off until it is turned on here. A boost without JavaScript (CSS, zaps, styling) shows as synced.
fn hold_new_script(mut synced: CoreBoost, local: Option<&CoreBoost>) -> CoreBoost {
    if is_blank(&synced.java_script) {
        return synced;
    }
    let approved = local.is_some_and(|local| {
        !local.holds_script() && local.host == synced.host && local.java_script == synced.java_script
    });
    if !approved {
        synced.is_enabled = false;
        synced.script_held = true;
    }
    synced
}

/// Undo an editor change on its own site. A reset may have removed the Boost locally. When sync removed it
/// instead, or another script now awaits permission, discard the stale snapshot. Preserve later edits to code
/// and a later decision to turn the Boost off while undoing a style change.
#[uniffi::export(name = "core_boost_undo")]
pub fn boost_undo(
    id: String,
    host: String,
    previous: Option<CoreBoost>,
    edited: Option<CoreBoost>,
    current: Option<CoreBoost>,
) -> Option<CoreBoost> {
    if [&previous, &edited, &current].into_iter().flatten().any(|boost| boost.sync_id != id || boost.host != host) {
        return current;
    }
    let Some(live) = current else { return if edited.is_none() { previous } else { None } };
    let Some(edited) = edited else { return Some(live) };
    if live.holds_script()
        && previous.as_ref().is_none_or(|old| !old.holds_script() || old.java_script != live.java_script)
    {
        return Some(live);
    }
    if live.java_script == edited.java_script
        && live.holds_script() == edited.holds_script()
        && live.is_enabled == edited.is_enabled
    {
        return previous;
    }
    // The editor created this Boost. Keep code entered in the code panel after that first style change.
    let Some(mut result) = previous else {
        return Some(CoreBoost { colors: None, font_family: None, text_case: None, text_zoom: None, ..live });
    };
    result.script_held = live.holds_script();
    result.java_script = live.java_script;
    result.is_enabled &= live.is_enabled;
    Some(result)
}

/// This device's boosts as sync carries them: the ones it can sync, without those waiting for their script to be
/// turned on here, which came from sync and are off here only.
#[uniffi::export(name = "core_boost_local_sync_entries")]
pub fn boost_local_sync_entries(boosts: Vec<CoreBoost>) -> Vec<CoreSyncBoostEntry> {
    boosts
        .iter()
        .filter(|boost| !boost.holds_script())
        .map(|boost| CoreSyncBoostEntry { id: boost.sync_id.clone(), record: sync_record(boost) })
        .filter(|entry| crate::sync::boosts::record_is_syncable(&entry.record))
        .collect()
}

/// A removed boost's identity and host.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreRemovedBoost {
    pub id: String,
    pub host: String,
}

/// Writes for local edits. A changed boost replaces its synced record and a removed boost is deleted; a site
/// may keep several boosts, each with its own identity. A boost deleted elsewhere stays deleted: the edit does
/// not bring it back.
#[uniffi::export(name = "core_boost_sync_operations")]
pub fn boost_sync_operations(
    changed_ids: Vec<String>,
    mut removed: Vec<CoreRemovedBoost>,
    local: Vec<CoreBoost>,
    state: CoreSyncBoostState,
) -> Vec<CoreSyncBoostOperation> {
    let changed: FastSet<String> = changed_ids.iter().map(|id| canonical(id).into_owned()).collect();
    let deleted: FastSet<String> = state.deleted.iter().map(|id| canonical(id).into_owned()).collect();
    let live = |id: &str| state.live.iter().find(|(key, _)| same(key, id)).map(|(_, live)| live);
    let mut operations = Vec::new();
    let mut deleting: FastSet<String> = FastSet::default();
    let mut written: FastSet<String> = FastSet::default();
    for boost in local.iter().filter(|boost| changed.contains(canonical(&boost.sync_id).as_ref())) {
        let mut record = sync_record(boost);
        if !crate::sync::boosts::record_is_syncable(&record) || deleted.contains(canonical(&boost.sync_id).as_ref()) {
            continue;
        }
        // Off here only while its script waits for this device: the other devices keep it as they have it.
        if boost.holds_script() {
            match live(&boost.sync_id) {
                Some(live) => record.is_enabled = live.record.is_enabled,
                None => continue,
            }
        }
        written.insert(canonical(&boost.sync_id).into_owned());
        if live(&boost.sync_id).is_none_or(|live| live.record != record) {
            operations.push(CoreSyncBoostOperation::Upsert { id: boost.sync_id.clone(), record });
        }
    }
    removed.sort_by(|left, right| order(&left.id, &right.id));
    for entry in removed {
        if live(&entry.id).is_some()
            && !written.contains(canonical(&entry.id).as_ref())
            && deleting.insert(canonical(&entry.id).into_owned())
        {
            operations.push(CoreSyncBoostOperation::Delete { id: entry.id.clone() });
        }
    }
    operations
}

/// Boost edits made on this device that have not gone to sync yet.
#[derive(Clone, Debug, Default, PartialEq, Eq, uniffi::Record)]
pub struct CoreBoostSyncEdits {
    /// Boosts made or changed, in the order they were first changed.
    pub changed_ids: Vec<String>,
    /// Boosts removed, with the host each had.
    pub removed: Vec<CoreRemovedBoost>,
}

/// Adds the change of the boost list from `previous` to `current` to `edits`: a boost that went is removed and no
/// longer changed; one that is new or differs is changed and no longer removed.
#[uniffi::export(name = "core_boost_sync_edits")]
pub fn boost_sync_edits(
    previous: Vec<CoreBoost>,
    current: Vec<CoreBoost>,
    mut edits: CoreBoostSyncEdits,
) -> CoreBoostSyncEdits {
    for boost in &previous {
        if !current.iter().any(|kept| kept.sync_id == boost.sync_id) {
            edits.changed_ids.retain(|id| *id != boost.sync_id);
            edits.removed.retain(|removed| removed.id != boost.sync_id);
            edits.removed.push(CoreRemovedBoost { id: boost.sync_id.clone(), host: boost.host.clone() });
        }
    }
    for boost in &current {
        if previous.iter().find(|known| known.sync_id == boost.sync_id) != Some(boost) {
            edits.removed.retain(|removed| removed.id != boost.sync_id);
            if !edits.changed_ids.contains(&boost.sync_id) {
                edits.changed_ids.push(boost.sync_id.clone());
            }
        }
    }
    edits
}

/// The boosts to show: the synced version of each local boost in this device's order, then synced boosts that
/// are new here. A local boost sync does not know yet stays; one deleted elsewhere goes.
#[uniffi::export(name = "core_boost_sync_merged")]
pub fn boost_sync_merged(local: Vec<CoreBoost>, state: CoreSyncBoostState) -> Vec<CoreBoost> {
    let entries = state.entries();
    let entry = |id: &str| entries.iter().find(|entry| same(&entry.id, id));
    let mut result = Vec::new();
    let mut shown: FastSet<String> = FastSet::default();
    for boost in local {
        if !shown.insert(canonical(&boost.sync_id).into_owned()) {
            continue;
        }
        if let Some(entry) = entry(&boost.sync_id) {
            result.push(hold_new_script(boost_from_sync(entry.clone()), Some(&boost)));
        } else if !state.knows(&boost.sync_id) {
            result.push(boost);
        }
    }
    for entry in &entries {
        if shown.insert(canonical(&entry.id).into_owned()) {
            result.push(hold_new_script(boost_from_sync(entry.clone()), None));
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use serde_json::{Value, json};

    use super::*;
    use crate::sync::boosts::CoreSyncBoostLive;

    fn synced_state(entries: &[(&str, &str, &str, bool)]) -> CoreSyncBoostState {
        let mut state = CoreSyncBoostState::default();
        for (rank, (id, css, script, enabled)) in entries.iter().enumerate() {
            let record = CoreSyncBoostRecord {
                host: format!("{id}.test"),
                is_enabled: *enabled,
                css: (*css).into(),
                java_script: (*script).into(),
                zapped_selectors: Vec::new(),
                title: None,
                style: None,
            };
            state.live.insert((*id).into(), CoreSyncBoostLive { rank: rank as i64, record });
        }
        state
    }

    fn local_boost(id: &str, css: &str, script: &str, enabled: bool) -> CoreBoost {
        CoreBoost {
            sync_id: id.into(),
            host: format!("{id}.test"),
            is_enabled: enabled,
            css: css.into(),
            java_script: script.into(),
            zapped_selectors: Vec::new(),
            title: None,
            colors: None,
            font_family: None,
            text_case: None,
            text_zoom: None,
            script_held: false,
        }
    }

    #[test]
    fn synced_javascript_arrives_off_and_css_arrives_on() {
        let state = synced_state(&[("css", "p {}", "", true), ("js", "", "alert(1)", true)]);
        let merged = boost_sync_merged(Vec::new(), state);
        let css = merged.iter().find(|boost| boost.sync_id == "css").unwrap();
        assert!(css.is_enabled && !css.script_held);
        let js = merged.iter().find(|boost| boost.sync_id == "js").unwrap();
        assert!(!js.is_enabled && js.script_held && js.holds_script());
        // Its catalog runs nothing while it waits.
        assert!(boost_facts(js.clone()).active_java_script.is_empty());
    }

    #[test]
    fn a_script_turned_on_here_stays_on_until_it_changes_elsewhere() {
        // Made here, or turned on here: the same script from sync keeps it on, a CSS change elsewhere too.
        let local = vec![local_boost("js", "", "alert(1)", true)];
        let merged = boost_sync_merged(local.clone(), synced_state(&[("js", "p {}", "alert(1)", true)]));
        assert!(merged[0].is_enabled && !merged[0].script_held && merged[0].css == "p {}");
        // Another script from elsewhere waits again.
        let merged = boost_sync_merged(local, synced_state(&[("js", "", "alert(2)", true)]));
        assert!(merged[0].holds_script());
        // Still waiting: the next pull keeps it off, whatever else changed.
        let merged = boost_sync_merged(merged, synced_state(&[("js", "b {}", "alert(2)", true)]));
        assert!(merged[0].holds_script() && merged[0].css == "b {}");
        // Turned on here, a held flag left on it counts for nothing.
        let on = CoreBoost { is_enabled: true, ..merged[0].clone() };
        let merged = boost_sync_merged(vec![on], synced_state(&[("js", "b {}", "alert(2)", true)]));
        assert!(merged[0].is_enabled && !merged[0].script_held);
    }

    #[test]
    fn script_approval_is_for_one_site_and_exact_script() {
        let local = local_boost("js", "", "run()", true);
        let moved = CoreBoost { host: "other.example".into(), ..local.clone() };
        assert!(hold_new_script(moved, Some(&local)).holds_script());
        let edited = CoreBoost { java_script: "other()".into(), ..local.clone() };
        assert!(hold_new_script(edited, Some(&local)).holds_script());
    }

    #[test]
    fn undo_does_not_reuse_permission_after_sync_changes_a_boost() {
        let saved = local_boost("js", "", "/*é*/", true);
        let undo = |before: Option<CoreBoost>, after: Option<CoreBoost>, current: Option<CoreBoost>| {
            boost_undo(saved.sync_id.clone(), saved.host.clone(), before, after, current)
        };
        let edited = CoreBoost { css: "p {}".into(), ..saved.clone() };
        let restore = |current| undo(Some(saved.clone()), Some(edited.clone()), current);
        let changed = |current| hold_new_script(current, Some(&saved));
        for remote in [
            changed(CoreBoost { host: "test".into(), ..saved.clone() }),
            changed(CoreBoost { java_script: "/*e\u{301}*/".into(), ..saved.clone() }),
            hold_new_script(saved.clone(), None),
            CoreBoost { sync_id: "other".into(), ..saved.clone() },
        ] {
            assert_eq!(restore(Some(remote.clone())), Some(remote));
        }
        assert_eq!(restore(None), None);
        assert_eq!(undo(Some(saved.clone()), None, None), Some(saved.clone()));
        assert_eq!(restore(Some(edited.clone())), Some(saved.clone()));
        let off = CoreBoost { is_enabled: false, ..saved.clone() };
        let disabled = CoreBoost { is_enabled: false, ..edited.clone() };
        assert_eq!(restore(Some(disabled)), Some(off.clone()));
        assert_eq!(undo(Some(off.clone()), Some(edited.clone()), Some(edited.clone())), Some(off));
        let new_code = CoreBoost { java_script: "new()".into(), ..edited.clone() };
        assert_eq!(restore(Some(new_code)), Some(CoreBoost { java_script: "new()".into(), ..saved.clone() }));
        let empty = CoreBoost { java_script: String::new(), ..edited.clone() };
        assert!(restore(Some(empty)).unwrap().active_java_script().is_empty());
        let style = CoreBoost { font_family: Some("Georgia".into()), ..local_boost("js", "", "", true) };
        let live = CoreBoost { font_family: style.font_family.clone(), ..saved.clone() };
        assert_eq!(undo(None, Some(style), Some(live)), Some(saved.clone()));
        let held = hold_new_script(edited.clone(), None);
        assert_eq!(undo(None, Some(edited), Some(held.clone())), Some(held));
    }

    #[test]
    fn a_held_boost_never_turns_off_the_other_devices() {
        let state = synced_state(&[("js", "", "alert(1)", true)]);
        let held = boost_sync_merged(Vec::new(), state.clone());
        // Edited here while it waits (its CSS): the upload keeps the other devices' switch.
        let edited = vec![CoreBoost { css: "p {}".into(), ..held[0].clone() }];
        let operations = boost_sync_operations(vec!["js".into()], Vec::new(), edited.clone(), state.clone());
        let [CoreSyncBoostOperation::Upsert { record, .. }] = operations.as_slice() else { panic!("{operations:?}") };
        assert!(record.is_enabled && record.css == "p {}");
        // It is no local boost to adopt, and its stored form keeps it waiting.
        assert!(boost_local_sync_entries(edited.clone()).is_empty());
        let stored = crate::preferences::boosts_read(crate::preferences::boosts_write(edited).unwrap());
        assert!(stored.boosts[0].holds_script());
        // Turned on here: it goes up on, and is stored without the flag.
        let on = vec![CoreBoost { is_enabled: true, ..held[0].clone() }];
        assert_eq!(boost_local_sync_entries(on.clone()).len(), 1);
        let stored = crate::preferences::boosts_read(crate::preferences::boosts_write(on).unwrap());
        assert!(stored.boosts[0].is_enabled && !stored.boosts[0].script_held);
    }

    #[test]
    fn edits_keep_the_last_word_on_each_boost() {
        let boost = |id: &str, css: &str| CoreBoost {
            sync_id: id.into(),
            host: format!("{id}.test"),
            is_enabled: true,
            css: css.into(),
            java_script: String::new(),
            zapped_selectors: Vec::new(),
            title: None,
            colors: None,
            font_family: None,
            text_case: None,
            text_zoom: None,
            script_held: false,
        };
        let edits = boost_sync_edits(
            vec![boost("a", ""), boost("b", "")],
            vec![boost("a", "p {}"), boost("c", "")],
            CoreBoostSyncEdits::default(),
        );
        assert_eq!(edits.changed_ids, ["a", "c"]);
        assert_eq!(edits.removed, [CoreRemovedBoost { id: "b".into(), host: "b.test".into() }]);
        // A removed boost that comes back is changed again; one changed then removed goes as removed.
        let edits = boost_sync_edits(vec![boost("a", "p {}"), boost("c", "")], vec![boost("b", "")], edits);
        assert_eq!(edits.changed_ids, ["b"]);
        let removed = |id: &str| CoreRemovedBoost { id: id.into(), host: format!("{id}.test") };
        assert_eq!(edits.removed, [removed("a"), removed("c")]);
    }

    /// Equal JSON, numbers compared by value.
    fn same_json(left: &Value, right: &Value) -> bool {
        match (left, right) {
            (Value::Number(left), Value::Number(right)) => left.as_f64() == right.as_f64(),
            (Value::Array(left), Value::Array(right)) => {
                left.len() == right.len() && left.iter().zip(right).all(|(left, right)| same_json(left, right))
            }
            (Value::Object(left), Value::Object(right)) => {
                left.len() == right.len()
                    && left.iter().all(|(key, value)| right.get(key).is_some_and(|other| same_json(value, other)))
            }
            (Value::String(left), Value::String(right)) => normalized_script(left) == normalized_script(right),
            _ => left == right,
        }
    }

    /// `JSONEncoder` orders a struct's keys by a per-process hash seed, so a script's tint literal compares
    /// as a value.
    fn normalized_script(script: &str) -> String {
        const START: &str = "var tint = isTop ? ";
        const END: &str = " : null;";
        let mut result = String::new();
        let mut rest = script;
        while let Some(start) = rest.find(START) {
            let after = &rest[start + START.len()..];
            let Some(end) = after.find(END) else {
                break;
            };
            result += &rest[..start + START.len()];
            let literal = &after[..end];
            result +=
                &serde_json::from_str::<Value>(literal).map_or_else(|_| literal.to_owned(), |value| value.to_string());
            rest = &after[end..];
        }
        result + rest
    }

    #[test]
    fn colors_go_to_the_meta_element_and_stay_as_css_filters_for_other_engines() {
        let boost = CoreBoost {
            sync_id: "a".to_owned(),
            host: "example.com".to_owned(),
            is_enabled: true,
            css: String::new(),
            java_script: String::new(),
            zapped_selectors: Vec::new(),
            title: None,
            colors: Some(CoreBoostColors {
                tint: Some(CoreBoostTint { hue: 200.0, saturation: 0.5, secondary_hue_offset: 30.0 }),
                inverts_lightness: true,
                contrast: 1.2,
                brightness: 1.0,
                original_saturation: 0.25,
            }),
            font_family: None,
            text_case: None,
            text_zoom: Some(1.1),
            script_held: false,
        };
        let style = CoreBoostStyle::of_all(&[&boost]);
        assert_eq!(style.page_stylesheet, "html { zoom: 1.1 !important; }");
        assert!(style.color_stylesheet.starts_with("html { filter: invert(1) hue-rotate(180deg) url(#"));
        let tint = tint_filter(boost.colors.as_ref().unwrap().tint.as_ref().unwrap(), 0.25);
        let numbers = |values: &[f64]| values.iter().map(ToString::to_string).collect::<Vec<_>>().join(" ");
        assert_eq!(
            style.colors,
            format!(
                "invert; red {}; green {}; blue {}; original {}; contrast 1.2",
                numbers(&tint.red),
                numbers(&tint.green),
                numbers(&tint.blue),
                tint.original
            )
        );
        assert_eq!(boost.active_page_stylesheet(), format!("{}\n{}", style.page_stylesheet, style.color_stylesheet));
        let script = style_script(style);
        assert!(script.contains(COLORS_ELEMENT_ID) && script.contains(PAINTED_COLORS_ATTRIBUTE));

        let off = CoreBoost { is_enabled: false, ..boost };
        assert!(CoreBoostStyle::of_all(&[&off]).is_empty());
    }

    fn text(value: &Value) -> String {
        value.as_str().unwrap().to_owned()
    }

    fn colors(value: &Value) -> Option<CoreBoostColors> {
        let colors = value.as_object()?;
        Some(CoreBoostColors {
            tint: colors.get("tint").and_then(Value::as_object).map(|tint| CoreBoostTint {
                hue: tint["hue"].as_f64().unwrap(),
                saturation: tint["saturation"].as_f64().unwrap(),
                secondary_hue_offset: tint["offset"].as_f64().unwrap(),
            }),
            inverts_lightness: colors["invert"].as_bool().unwrap(),
            contrast: colors["contrast"].as_f64().unwrap(),
            brightness: colors["brightness"].as_f64().unwrap(),
            original_saturation: colors["original"].as_f64().unwrap(),
        })
    }

    fn boost(value: &Value) -> CoreBoost {
        CoreBoost {
            sync_id: text(&value["id"]),
            host: text(&value["host"]),
            is_enabled: value["enabled"].as_bool().unwrap(),
            css: text(&value["css"]),
            java_script: text(&value["js"]),
            zapped_selectors: value["zapped"].as_array().unwrap().iter().map(text).collect(),
            title: value["title"].as_str().map(str::to_owned),
            colors: colors(&value["colors"]),
            font_family: value["font"].as_str().map(str::to_owned),
            text_case: value["case"].as_str().and_then(CoreBoostTextCase::from_raw),
            text_zoom: value["zoom"].as_f64(),
            script_held: false,
        }
    }

    fn colors_value(colors: Option<&CoreBoostColors>) -> Value {
        colors.map_or(Value::Null, |colors| {
            json!({
                "tint": colors.tint.as_ref().map(|tint| json!({"hue": tint.hue, "saturation": tint.saturation, "offset": tint.secondary_hue_offset})),
                "invert": colors.inverts_lightness, "contrast": colors.contrast, "brightness": colors.brightness,
                "original": colors.original_saturation,
            })
        })
    }

    fn boost_value(boost: &CoreBoost) -> Value {
        json!({
            "id": boost.sync_id, "host": boost.host, "enabled": boost.is_enabled, "css": boost.css,
            "js": boost.java_script, "zapped": boost.zapped_selectors, "title": boost.title,
            "colors": colors_value(boost.colors.as_ref()), "font": boost.font_family,
            "case": boost.text_case.map(CoreBoostTextCase::raw), "zoom": boost.text_zoom,
        })
    }

    fn tint_value(tint: Option<&CoreBoostTintFilter>) -> Value {
        tint.map_or(
            Value::Null,
            |tint| json!({"red": tint.red, "green": tint.green, "blue": tint.blue, "original": tint.original}),
        )
    }

    fn record_value(record: &CoreSyncBoostRecord) -> Value {
        json!({
            "host": record.host, "enabled": record.is_enabled, "css": record.css, "js": record.java_script,
            "zapped": record.zapped_selectors, "title": record.title,
            "style": record.style.as_ref().map(|style| json!({
                "colors": colors_value(style.colors.as_ref()), "font": style.font_family,
                "case": style.text_case.map(CoreBoostTextCase::raw), "zoom": style.text_zoom,
            })),
        })
    }

    /// The edit a case makes to a host's boost, as the harness's closure makes it.
    fn edit(boosts: &[CoreBoost], edit: &Value) -> Vec<CoreBoost> {
        let mut boosts = boosts.to_vec();
        if let Some(host) = normalized_host(text(&edit["host"])) {
            let mut changed = positions(&boosts, &host).first().copied().map_or_else(
                || CoreBoost {
                    // Each new boost has its own identity, as the app gives it.
                    sync_id: format!("new {host}"),
                    host: host.clone(),
                    is_enabled: true,
                    css: String::new(),
                    java_script: String::new(),
                    zapped_selectors: Vec::new(),
                    title: None,
                    colors: None,
                    font_family: None,
                    text_case: None,
                    text_zoom: None,
                    script_held: false,
                },
                |index| boosts[index].clone(),
            );
            let fields = &edit["fields"];
            if let Some(css) = fields["css"].as_str() {
                changed.css = css.to_owned();
            }
            if let Some(js) = fields["js"].as_str() {
                changed.java_script = js.to_owned();
            }
            if let Some(zapped) = fields["zapped"].as_array() {
                changed.zapped_selectors.extend(zapped.iter().map(text));
            }
            if let Some(title) = fields["title"].as_str() {
                changed.title = Some(title.to_owned());
            }
            if fields.get("clearTitle").is_some() {
                changed.title = None;
            }
            if fields.get("colors").is_some_and(|colors| !colors.is_null()) {
                changed.colors = colors(&fields["colors"]);
            }
            if let Some(zoom) = fields["zoom"].as_f64() {
                changed.text_zoom = Some(zoom);
            }
            if let Some(font) = fields["font"].as_str() {
                changed.font_family = Some(font.to_owned());
            }
            if let Some(enabled) = fields["enabled"].as_bool() {
                changed.is_enabled = enabled;
            }
            if fields.get("reset").is_some() {
                changed.colors = None;
                changed.font_family = None;
                changed.text_case = None;
                changed.text_zoom = None;
                changed.css = String::new();
                changed.java_script = String::new();
                changed.zapped_selectors = Vec::new();
            }
            // An edit keeps the boost's identity; a new boost takes one of its own.
            if changed.sync_id.starts_with("new ") {
                let taken = |id: &str| boosts.iter().any(|boost| boost.sync_id == id);
                changed.sync_id = (1..)
                    .map(|number| if number == 1 { "edited".to_owned() } else { format!("edited {number}") })
                    .find(|id| !taken(id))
                    .unwrap_or_default();
            }
            boosts = boosts_putting(boosts, changed, host);
        }
        if let Some(removed) = edit["remove"].as_str() {
            boosts.retain(|boost| !same(&boost.host, removed));
        }
        boosts
    }

    /// The Swift boosts' answers for made-up boosts, pages, edits and sync states
    /// (`tests/fixtures/boost-cases.json.gz`). Answers that changed when a site could keep several boosts were
    /// written again from the core and checked by hand (2026-12-06), and so were the style scripts when the
    /// colors went to a meta element for engines that paint them (the same day), and the merged boosts when synced
    /// JavaScript began to arrive off (2026-12-13: only `enabled` of boosts with a script changed).
    #[test]
    #[allow(clippy::too_many_lines)]
    fn boosts_match_the_swift_ones() {
        let path = crate::manifest_dir().join("tests/fixtures/boost-cases.json.gz");
        let mut compressed = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut compressed).unwrap();
        let fixture: Value = serde_json::from_str(&compressed).unwrap();
        let want = &fixture["expected"];
        let mut failures = Vec::new();
        let mut check = |label: String, got: Value, expected: &Value| {
            if !same_json(&got, expected) {
                if let Ok(dump) = std::env::var("BOOST_DUMP") {
                    let _ = std::fs::write(
                        format!("{dump}/{}.json", label.replace(' ', "_")),
                        json!({"got": got, "want": expected}).to_string(),
                    );
                }
                failures.push(format!(
                    "{label}: {} != {}",
                    got.to_string().chars().take(300).collect::<String>(),
                    expected.to_string().chars().take(300).collect::<String>()
                ));
            }
        };
        for (number, (case, expected)) in
            fixture["cases"]["cases"].as_array().unwrap().iter().zip(want["cases"].as_array().unwrap()).enumerate()
        {
            let boosts: Vec<CoreBoost> = case["boosts"].as_array().unwrap().iter().map(boost).collect();
            let other: Vec<CoreBoost> = case["other"].as_array().unwrap().iter().map(boost).collect();
            let urls: Vec<String> = case["urls"].as_array().unwrap().iter().map(text).collect();
            let facts: Vec<Value> = boosts
                .iter()
                .map(|boost| {
                    let facts = boost_facts(boost.clone());
                    json!({
                        "hasContent": facts.has_content, "hasStyle": facts.has_style, "isEmpty": facts.is_empty,
                        "zoom": facts.zoom, "js": facts.active_java_script, "sheet": facts.active_stylesheet,
                        "page": facts.active_page_stylesheet, "tint": tint_value(facts.active_tint_filter.as_ref()),
                        "record": record_value(&sync_record(boost)), "scripts": document_scripts(&[boost]),
                        "title": boost.title.clone().filter(|title| !is_blank(title)).unwrap_or_else(|| "DEFAULT".to_owned()),
                    })
                })
                .collect();
            check(format!("case {number} facts"), json!(facts), &expected["facts"]);
            let hosts = |found: Vec<usize>| found.first().map(|&index| boosts[index].host.clone());
            check(
                format!("case {number} matching"),
                json!(urls.iter().map(|url| hosts(matching(&boosts, url))).collect::<Vec<_>>()),
                &expected["matching"],
            );
            check(
                format!("case {number} applicable"),
                json!(urls.iter().map(|url| hosts(applicable(&boosts, url))).collect::<Vec<_>>()),
                &expected["applicable"],
            );
            check(
                format!("case {number} editable"),
                json!(urls.iter().map(|url| boosts_editable_host(boosts.clone(), url.clone())).collect::<Vec<_>>()),
                &expected["editable"],
            );
            check(
                format!("case {number} url hosts"),
                json!(urls.iter().map(|url| host_of_url(url.clone())).collect::<Vec<_>>()),
                &expected["urlHosts"],
            );
            let refreshes: Vec<Value> = urls
                .iter()
                .map(|url| match refresh(url, &boosts, &other) {
                    CoreBoostRefresh::None => json!("none"),
                    CoreBoostRefresh::Reload => json!("reload"),
                    CoreBoostRefresh::Restyle { script } => json!({"restyle": script}),
                })
                .collect();
            check(format!("case {number} refresh"), json!(refreshes), &expected["refresh"]);
            check(format!("case {number} webkit"), json!(webkit_user_scripts(boosts.clone())), &expected["webkit"]);
            let mut list = boosts.clone();
            let mut steps = Vec::new();
            for change in case["edits"].as_array().unwrap() {
                list = edit(&list, change);
                steps.push(json!(list.iter().map(boost_value).collect::<Vec<_>>()));
            }
            check(format!("case {number} edits"), json!(steps), &expected["edits"]);
            let mut state = CoreSyncBoostState::default();
            for (id, live) in case["live"].as_object().unwrap() {
                state.live.insert(
                    id.clone(),
                    CoreSyncBoostLive {
                        rank: live["rank"].as_i64().unwrap(),
                        record: sync_record(&boost(&live["boost"])),
                    },
                );
            }
            state.deleted = case["deleted"].as_array().unwrap().iter().map(text).collect();
            let removed = case["removed"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(id, host)| CoreRemovedBoost { id: id.clone(), host: text(host) })
                .collect();
            let operations: Vec<Value> = boost_sync_operations(
                case["changed"].as_array().unwrap().iter().map(text).collect(),
                removed,
                boosts.clone(),
                state.clone(),
            )
            .into_iter()
            .map(|operation| match operation {
                CoreSyncBoostOperation::Upsert { id, record } => json!({"upsert": id, "record": record_value(&record)}),
                CoreSyncBoostOperation::Delete { id } => json!({"delete": id}),
            })
            .collect();
            check(format!("case {number} operations"), json!(operations), &expected["operations"]);
            check(
                format!("case {number} merged"),
                json!(boost_sync_merged(boosts.clone(), state).iter().map(boost_value).collect::<Vec<_>>()),
                &expected["merged"],
            );
        }
        let cases = &fixture["cases"];
        let hosts: Vec<Value> = cases["hosts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|host| json!({"normalized": normalized_host(text(host)), "candidates": candidate_hosts(text(host))}))
            .collect();
        check("hosts".to_owned(), json!(hosts), &want["hosts"]);
        let numbers: Vec<String> =
            cases["numbers"].as_array().unwrap().iter().map(|number| css_number(number.as_f64().unwrap())).collect();
        check("numbers".to_owned(), json!(numbers), &want["numbers"]);
        let fonts: Vec<String> =
            cases["fonts"].as_array().unwrap().iter().map(|font| font_css_value(text(font))).collect();
        check("fonts".to_owned(), json!(fonts), &want["fonts"]);
        let zaps: Vec<Value> = cases["zaps"]
            .as_array()
            .unwrap()
            .iter()
            .map(|zap| {
                zap_poll(zap.as_str().map(str::to_owned))
                    .map_or(Value::Null, |poll| json!({"picked": poll.picked, "done": poll.done}))
            })
            .collect();
        check("zaps".to_owned(), json!(zaps), &want["zaps"]);
        let colors: Vec<Vec<f64>> = cases["rgb"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| boost_rgb(value[0].as_f64().unwrap(), value[1].as_f64().unwrap(), value[2].as_f64().unwrap()))
            .collect();
        check("rgb".to_owned(), json!(colors), &want["rgb"]);
        assert!(
            failures.is_empty(),
            "{} mismatches:\n{}",
            failures.len(),
            failures[..failures.len().min(12)].join("\n")
        );
    }
}

#[cfg(test)]
mod share_tests {
    use super::*;

    fn boost() -> CoreBoost {
        CoreBoost {
            sync_id: "B".into(),
            host: "example.com".into(),
            is_enabled: false,
            script_held: false,
            css: "a { color: red }".into(),
            java_script: "console.log(1)".into(),
            zapped_selectors: vec!["#ad".into()],
            title: Some("Calm".into()),
            colors: None,
            font_family: Some("Georgia".into()),
            text_case: None,
            text_zoom: Some(1.1),
        }
    }

    #[test]
    fn a_shared_boost_comes_back_on_and_without_script_unless_kept() {
        let request: serde_json::Value = serde_json::from_str(&boost_share_request(boost())).unwrap();
        assert_eq!(request["kind"], "boost");
        assert_eq!(request["sourceID"], "B");
        assert_eq!(request["boost"]["isEnabled"], true);
        let shared = request["boost"].to_string();
        let kept = boost_from_share(shared.clone(), "N".into(), true).unwrap();
        assert_eq!((kept.sync_id.as_str(), kept.is_enabled, kept.java_script.as_str()), ("N", true, "console.log(1)"));
        assert!(!kept.script_held);
        assert_eq!(kept.font_family.as_deref(), Some("Georgia"));
        assert_eq!(kept.zapped_selectors, vec!["#ad".to_owned()]);
        assert_eq!(boost_from_share(shared, "N".into(), false).unwrap().java_script, "");
        assert!(boost_from_share("{\"host\": 1}".into(), "N".into(), true).is_none());
    }

    #[test]
    fn shuffle_picks_a_new_tint_and_another_font_and_keeps_the_rest() {
        let shuffled = boost_shuffled(boost(), 7);
        let tint = shuffled.colors.as_ref().unwrap().tint.as_ref().unwrap();
        assert!((0.0..360.0).contains(&tint.hue) && (0.45..=0.95).contains(&tint.saturation));
        assert_ne!(shuffled.font_family.as_deref(), Some("Georgia"));
        assert_eq!(shuffled.css, boost().css);
        assert_eq!(shuffled.colors.as_ref().unwrap().contrast, 1.0);
        let again = boost_shuffled(boost(), 7);
        assert_eq!(again.font_family, shuffled.font_family);
        assert_ne!(boost_shuffled(boost(), 8).colors, shuffled.colors);
    }
}
