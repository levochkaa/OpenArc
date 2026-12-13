//! Userscripts: a `==UserScript==` header in the Violentmonkey format, then JavaScript. The core reads the
//! folder of installed scripts and makes from them one Manifest V3 extension with content scripts only (Chromium
//! pages) and page scripts (WebKit pages); the `openarc` tool reads the header before it bundles and installs a
//! script. Nothing here touches files or the network.

pub mod pattern;

use pattern::{GUARD_FUNCTION, MatchPattern, Url};
use serde_json::{Map, Value, json};

/// When a script runs in a document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunAt {
    DocumentStart,
    DocumentEnd,
    DocumentIdle,
}

impl RunAt {
    pub fn manifest_name(self) -> &'static str {
        match self {
            RunAt::DocumentStart => "document_start",
            RunAt::DocumentEnd => "document_end",
            RunAt::DocumentIdle => "document_idle",
        }
    }
}

/// What a script's wrapper waits for before its code runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wait {
    None,
    ContentLoaded,
    Load,
}

/// Which JavaScript world a script runs in: the page's own (`@inject-into page`, and `auto`, since a content
/// script there isn't held to the page's Content Security Policy), or an isolated one (`content`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum World {
    Page,
    Isolated,
}

/// Where a script runs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunRules {
    pub matches: Vec<MatchPattern>,
    pub exclude_matches: Vec<MatchPattern>,
    pub includes: Vec<String>,
    pub excludes: Vec<String>,
}

impl RunRules {
    /// Runs where a `@match` or an `@include` takes the address, unless an `@exclude-match` or `@exclude` does.
    pub fn runs_on(&self, href: &str) -> bool {
        let Some(url) = Url::parse(href) else { return false };
        let included = self.matches.iter().any(|p| p.matches(&url))
            || self.includes.iter().any(|g| pattern::glob_matches(g, &url.href));
        included
            && !self.exclude_matches.iter().any(|p| p.matches(&url))
            && !self.excludes.iter().any(|g| pattern::glob_matches(g, &url.href))
    }

    fn guard_value(&self) -> Value {
        let patterns = |list: &[MatchPattern]| Value::Array(list.iter().map(MatchPattern::guard_value).collect());
        json!({
            "matches": patterns(&self.matches),
            "excludeMatches": patterns(&self.exclude_matches),
            "includes": self.includes,
            "excludes": self.excludes,
        })
    }
}

/// A script's header, read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Metadata {
    pub name: String,
    pub namespace: String,
    pub version: String,
    pub description: String,
    pub rules: RunRules,
    pub run_at: RunAt,
    pub world: World,
    /// `@noframes`: the top document only.
    pub no_frames: bool,
    /// What was left out or read differently, worded for the person.
    pub warnings: Vec<String>,
}

const START: &str = "==UserScript==";
const END: &str = "==/UserScript==";

/// Keys that describe a script and change nothing about where or how it runs.
const DESCRIPTIVE_KEYS: &[&str] = &[
    "author",
    "antifeature",
    "compatible",
    "contributionURL",
    "copyright",
    "downloadURL",
    "homepage",
    "homepageURL",
    "icon",
    "iconURL",
    "icon64",
    "icon64URL",
    "incompatible",
    "license",
    "source",
    "supportURL",
    "updateURL",
    "website",
];

/// The header's byte range in `source`, from the start marker's line to the end marker's line.
pub fn header_range(source: &str) -> Option<(usize, usize)> {
    let mut offset = 0;
    let mut start = None;
    for line in source.split_inclusive('\n') {
        let text = line.trim();
        let comment = text.strip_prefix("//").map(str::trim);
        if start.is_none() && comment == Some(START) {
            start = Some(offset);
        } else if start.is_some() && comment == Some(END) {
            return start.map(|start| (start, offset + line.len()));
        } else if start.is_none() && !text.is_empty() && !text.starts_with("//") {
            return None;
        }
        offset += line.len();
    }
    None
}

/// Reads the header. `fallback_name` names a script whose header has no `@name`.
pub fn parse_metadata(source: &str, fallback_name: &str) -> Result<Metadata, String> {
    let (start, end) = header_range(source)
        .ok_or("The script has no ==UserScript== header at its top (// ==UserScript== … // ==/UserScript==).")?;
    let mut meta = Metadata {
        name: String::new(),
        namespace: String::new(),
        version: String::new(),
        description: String::new(),
        rules: RunRules::default(),
        run_at: RunAt::DocumentEnd,
        world: World::Page,
        no_frames: false,
        warnings: Vec::new(),
    };
    for line in source[start..end].lines() {
        let Some(body) = line.trim().strip_prefix("//").map(str::trim) else { continue };
        let Some(entry) = body.strip_prefix('@') else { continue };
        let (key, value) = match entry.split_once(char::is_whitespace) {
            Some((key, value)) => (key, value.trim()),
            None => (entry, ""),
        };
        // Localised names and descriptions (`@name:ru`) only change what a list shows.
        if key.contains(':') && ["name", "description"].contains(&key.split(':').next().unwrap_or("")) {
            continue;
        }
        let pattern = |list: &mut Vec<MatchPattern>, warnings: &mut Vec<String>| match MatchPattern::parse(value) {
            Ok(pattern) => list.push(pattern),
            Err(error) => warnings.push(format!("@{key} skipped: {error}")),
        };
        match key {
            "name" => meta.name = value.to_owned(),
            "namespace" => meta.namespace = value.to_owned(),
            "version" => meta.version = value.to_owned(),
            "description" => meta.description = value.to_owned(),
            "match" => pattern(&mut meta.rules.matches, &mut meta.warnings),
            "exclude-match" => pattern(&mut meta.rules.exclude_matches, &mut meta.warnings),
            "include" | "exclude" => {
                if value.len() > 1 && value.starts_with('/') && value.ends_with('/') {
                    meta.warnings.push(format!(
                        "@{key} {value} skipped: regular expressions aren't supported; use @match patterns or * globs"
                    ));
                } else if !value.is_empty() {
                    let list = if key == "include" { &mut meta.rules.includes } else { &mut meta.rules.excludes };
                    list.push(value.to_owned());
                }
            }
            "run-at" => {
                meta.run_at = match value {
                    "document-start" => RunAt::DocumentStart,
                    "document-end" => RunAt::DocumentEnd,
                    "document-idle" => RunAt::DocumentIdle,
                    "document-body" => {
                        meta.warnings.push("@run-at document-body runs at document-end".to_owned());
                        RunAt::DocumentEnd
                    }
                    other => {
                        meta.warnings.push(format!("@run-at {other} isn't known; it runs at document-end"));
                        RunAt::DocumentEnd
                    }
                }
            }
            "inject-into" => {
                meta.world = match value {
                    "page" | "auto" => World::Page,
                    "content" => World::Isolated,
                    other => {
                        meta.warnings.push(format!("@inject-into {other} isn't known; it runs in the page"));
                        World::Page
                    }
                }
            }
            "noframes" => meta.no_frames = true,
            "grant" => {
                if value != "none" {
                    meta.warnings
                        .push(format!("@grant {value} is ignored: OpenArc runs userscripts without GM_* APIs"));
                }
            }
            "require" | "resource" => meta.warnings.push(format!(
                "@{key} {value} is ignored: import the code instead, and `openarc scripts install` bundles it"
            )),
            key if DESCRIPTIVE_KEYS.contains(&key) => {}
            other => meta.warnings.push(format!("@{other} isn't supported and is ignored")),
        }
    }
    if meta.name.is_empty() {
        meta.name = fallback_name.to_owned();
    }
    if meta.rules.matches.is_empty() && meta.rules.includes.is_empty() {
        meta.warnings.push("No @match or @include: the script runs nowhere".to_owned());
    }
    Ok(meta)
}

/// A file name for a script: lowercase letters, digits and dashes from its name.
pub fn slug(name: &str) -> String {
    let mut slug = String::new();
    for character in name.chars() {
        if character.is_ascii_alphanumeric() {
            slug.push(character.to_ascii_lowercase());
        } else if !slug.ends_with('-') && !slug.is_empty() {
            slug.push('-');
        }
    }
    let slug = slug.trim_end_matches('-').chars().take(64).collect::<String>();
    if slug.is_empty() { "script".to_owned() } else { slug }
}

/// The file an installed script lives in, inside the scripts folder.
pub fn file_name(slug: &str) -> String {
    format!("{slug}.user.js")
}

/// The script's file name without `.user.js` or `.js`, or `None` for a file that isn't a script.
pub fn slug_of_file(file_name: &str) -> Option<&str> {
    let stem = file_name.strip_suffix(".user.js").or_else(|| file_name.strip_suffix(".js"))?;
    (!stem.is_empty() && !stem.starts_with('.') && slug(stem) == stem).then_some(stem)
}

/// Whether `openarc scripts install` must run the source through a bundler: TypeScript, or modules it imports.
pub fn needs_bundling(path: &str, source: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    if [".ts", ".tsx", ".mts", ".jsx"].iter().any(|extension| lower.ends_with(extension)) {
        return true;
    }
    source.lines().any(|line| {
        let line = line.trim_start();
        (line.starts_with("import ") || line.starts_with("import{") || line.starts_with("export "))
            && !line.starts_with("import(")
    })
}

/// The bundler's command line: one IIFE for browsers, its own scope, no comments kept.
pub fn bundler_arguments(entry: &str) -> Vec<String> {
    [
        entry,
        "--bundle",
        "--format=iife",
        "--platform=browser",
        "--target=chrome120,safari17",
        "--charset=utf8",
        "--legal-comments=none",
    ]
    .iter()
    .map(|argument| (*argument).to_owned())
    .collect()
}

/// The installed file: the header as written, then the code. Plain JavaScript is wrapped in a function of its own
/// so its top-level names stay out of the page and away from other scripts.
pub fn installed_source(source: &str, bundled: Option<&str>) -> Result<String, String> {
    let (start, end) = header_range(source).ok_or("The script has no ==UserScript== header at its top.")?;
    let header = source[start..end].trim_end();
    let body = match bundled {
        Some(code) => code.trim().to_owned(),
        None => format!("(() => {{\n{}\n}})();", source[end..].trim()),
    };
    Ok(format!("{header}\n\n{body}\n"))
}

/// A new script's text.
pub fn template(name: &str, matches: &[String]) -> String {
    let matches = if matches.is_empty() { vec!["https://example.com/*".to_owned()] } else { matches.to_vec() };
    let match_lines: String = matches.iter().map(|pattern| format!("// @match       {pattern}\n")).collect();
    format!(
        "// ==UserScript==\n// @name        {name}\n// @version     0.1.0\n// @description {name}\n{match_lines}// @run-at      document-end\n// @grant       none\n// ==/UserScript==\n\nconsole.log({}, \"ran on\", location.href);\n",
        Value::String(name.to_owned())
    )
}

/// An address to try a script on when none is given: its first `@match` with the wildcards filled in
/// (`*` scheme as https, `*.` hosts as the domain, `*` in the path dropped).
pub fn test_url(metadata: &Metadata) -> Option<String> {
    metadata.rules.matches.iter().find_map(|pattern| match pattern {
        MatchPattern::Url { scheme, host, port, path } => {
            let scheme = match scheme {
                pattern::Scheme::Web | pattern::Scheme::Https => "https",
                pattern::Scheme::Http => "http",
                pattern::Scheme::File => return None,
            };
            let host = match host {
                pattern::Host::Any => return None,
                pattern::Host::Domain(domain) | pattern::Host::Exact(domain) => domain.clone(),
            };
            let port = port.as_ref().map_or(String::new(), |port| format!(":{port}"));
            let path = path.replace(['*', '?'], "");
            let path = if path.is_empty() { "/".to_owned() } else { path };
            Some(format!("{scheme}://{host}{port}{path}"))
        }
        MatchPattern::AllUrls => None,
    })
}

/// A page script that runs `code` once, now, and answers `{logs, errors}`: what it printed to the console and
/// what it threw, its own errors and rejections within `settle_ms` after included. The code is part of the
/// script rather than evaluated, so a page's Content Security Policy doesn't stop it.
pub fn test_harness(code: &str, settle_ms: u32) -> String {
    format!(
        r#"(async () => {{
const logs = [], errors = [], kept = {{}};
const show = (value) => {{ if (typeof value === 'string') return value; try {{ return JSON.stringify(value); }} catch (e) {{ return String(value); }} }};
for (const level of ['log', 'info', 'warn', 'error', 'debug']) {{
  kept[level] = console[level];
  console[level] = (...values) => {{ logs.push((level === 'log' ? '' : level + ': ') + values.map(show).join(' ')); kept[level].apply(console, values); }};
}}
const describe = (error) => String((error && error.stack) || (error && error.message) || error);
const onError = (event) => errors.push(describe(event.error || event.message));
const onRejection = (event) => errors.push('unhandled rejection: ' + describe(event.reason));
addEventListener('error', onError);
addEventListener('unhandledrejection', onRejection);
try {{
{code}
}} catch (error) {{ errors.push(describe(error)); }}
await new Promise((resolve) => setTimeout(resolve, {settle_ms}));
removeEventListener('error', onError);
removeEventListener('unhandledrejection', onRejection);
Object.assign(console, kept);
return {{ logs, errors }};
}})()"#
    )
}

/// One installed script, read for the browser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Script {
    pub slug: String,
    pub metadata: Metadata,
    /// The code after the header, as installed.
    pub code: String,
}

impl Script {
    pub fn read(slug: &str, source: &str) -> Result<Script, String> {
        let metadata = parse_metadata(source, slug)?;
        let (_, end) = header_range(source).unwrap_or((0, 0));
        Ok(Script { slug: slug.to_owned(), metadata, code: source[end..].to_owned() })
    }

    /// The code wrapped so it runs only where its rules say, whatever the engine matched it for. Chromium
    /// runs it from the extension; `idle` adds the wait WebKit lacks.
    pub fn page_source(&self, wait_for_idle: bool) -> String {
        let wait = if wait_for_idle { Wait::Load } else { Wait::None };
        self.wrapped(wait, false)
    }

    /// The code for an engine that runs it as each document starts, with no timing of its own: it waits for the
    /// moment its `@run-at` names.
    pub fn document_start_source(&self) -> String {
        let wait = match self.metadata.run_at {
            RunAt::DocumentStart => Wait::None,
            RunAt::DocumentEnd => Wait::ContentLoaded,
            RunAt::DocumentIdle => Wait::Load,
        };
        self.wrapped(wait, false)
    }

    /// The code for an engine that can run it only once a document has loaded, maybe more than once per document:
    /// it runs at most once in each, whatever its `@run-at`.
    pub fn loaded_source(&self) -> String {
        self.wrapped(Wait::None, true)
    }

    fn wrapped(&self, wait: Wait, once: bool) -> String {
        let rules = self.metadata.rules.guard_value();
        let code = self.code.trim();
        let body = match wait {
            Wait::None => code.to_owned(),
            Wait::ContentLoaded => format!(
                "const run = () => {{\n{code}\n}};\nif (document.readyState === 'loading') addEventListener('DOMContentLoaded', run, {{ once: true }}); else run();"
            ),
            Wait::Load => format!(
                "const run = () => {{\n{code}\n}};\nif (document.readyState === 'complete') setTimeout(run, 0); else addEventListener('load', () => setTimeout(run, 0), {{ once: true }});"
            ),
        };
        let once = if once {
            let slug = serde_json::to_string(&self.slug).unwrap_or_else(|_| "\"\"".to_owned());
            format!(
                "const ran = (window.__openArcUserscripts = window.__openArcUserscripts || new Set());\nif (ran.has({slug})) return;\nran.add({slug});\n"
            )
        } else {
            String::new()
        };
        format!(
            "// {name}: an OpenArc userscript.\n(() => {{\nif (!({GUARD_FUNCTION})({rules})) return;\n{once}{body}\n}})();\n",
            name = self.metadata.name.replace('\n', " "),
        )
    }

    /// A broader set of addresses for the engine than the rules allow; the guard in `page_source` narrows it.
    fn manifest_matches(&self) -> Vec<String> {
        let rules = &self.metadata.rules;
        if !rules.includes.is_empty() {
            return vec!["<all_urls>".to_owned()];
        }
        rules.matches.iter().map(pattern_text).collect()
    }
}

fn pattern_text(pattern: &MatchPattern) -> String {
    match pattern {
        MatchPattern::AllUrls => "<all_urls>".to_owned(),
        MatchPattern::Url { scheme, host, port, path } => {
            let scheme = match scheme {
                pattern::Scheme::Web => "*",
                pattern::Scheme::Http => "http",
                pattern::Scheme::Https => "https",
                pattern::Scheme::File => return format!("file://{path}"),
            };
            let host = match host {
                pattern::Host::Any => "*".to_owned(),
                pattern::Host::Domain(domain) => format!("*.{domain}"),
                pattern::Host::Exact(exact) => exact.clone(),
            };
            let port = port.as_ref().map_or(String::new(), |port| format!(":{port}"));
            format!("{scheme}://{host}{port}{path}")
        }
    }
}

/// The extension's version for a generation of the scripts folder, so Chromium takes each change as new.
pub fn extension_version(generation: u64) -> String {
    format!("1.{}.{}", (generation / 65_536) % 65_536, generation % 65_536)
}

/// The extension's files: `manifest.json`, then `scripts/<slug>.js` for each script that runs anywhere.
pub fn extension_files(scripts: &[Script], generation: u64) -> Vec<(String, String)> {
    let mut entries = Vec::new();
    let mut files = Vec::new();
    for script in scripts {
        let matches = script.manifest_matches();
        if matches.is_empty() {
            continue;
        }
        let path = format!("scripts/{}.js", script.slug);
        let mut entry = Map::new();
        entry.insert("matches".into(), json!(matches));
        let excludes: Vec<String> = script.metadata.rules.exclude_matches.iter().map(pattern_text).collect();
        if !excludes.is_empty() {
            entry.insert("exclude_matches".into(), json!(excludes));
        }
        entry.insert("js".into(), json!([path]));
        entry.insert("run_at".into(), json!(script.metadata.run_at.manifest_name()));
        entry.insert("all_frames".into(), json!(!script.metadata.no_frames));
        entry.insert("world".into(), json!(if script.metadata.world == World::Page { "MAIN" } else { "ISOLATED" }));
        entries.push(Value::Object(entry));
        files.push((path, script.page_source(false)));
    }
    let manifest = json!({
        "manifest_version": 3,
        "name": "OpenArc Userscripts",
        "description": "Your userscripts. OpenArc makes this extension from the scripts folder; edit the scripts, not this.",
        "version": extension_version(generation),
        "content_scripts": entries,
    });
    let manifest = serde_json::to_string_pretty(&manifest).unwrap_or_default() + "\n";
    let mut all = vec![("manifest.json".to_owned(), manifest)];
    all.extend(files);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "// ==UserScript==\n// @name        Hide promos\n// @name:ru     Скрыть промо\n// @namespace   me\n// @version     1.0\n// @match       https://*.example.com/*\n// @exclude-match https://example.com/admin/*\n// @include     http://legacy.test/*\n// @include     /re/\n// @run-at      document-start\n// @inject-into content\n// @noframes\n// @grant       GM_setValue\n// @require     https://cdn/x.js\n// @author      me\n// @frobnicate  1\n// ==/UserScript==\n\nconst x = 1;\nconsole.log(x);\n";

    #[test]
    fn reads_the_header() {
        let meta = parse_metadata(SAMPLE, "file").unwrap();
        assert_eq!(meta.name, "Hide promos");
        assert_eq!(meta.version, "1.0");
        assert_eq!(meta.rules.matches.len(), 1);
        assert_eq!(meta.rules.exclude_matches.len(), 1);
        assert_eq!(meta.rules.includes, vec!["http://legacy.test/*"]);
        assert_eq!(meta.run_at, RunAt::DocumentStart);
        assert_eq!(meta.world, World::Isolated);
        assert!(meta.no_frames);
        let warnings = meta.warnings.join("\n");
        assert!(warnings.contains("regular expressions"));
        assert!(warnings.contains("GM_setValue"));
        assert!(warnings.contains("@require"));
        assert!(warnings.contains("@frobnicate"));
        assert!(!warnings.contains("author"));
        assert_eq!(meta.warnings.len(), 4);
    }

    #[test]
    fn rules_decide_where_it_runs() {
        let meta = parse_metadata(SAMPLE, "file").unwrap();
        assert!(meta.rules.runs_on("https://www.example.com/x"));
        assert!(meta.rules.runs_on("http://legacy.test/page"));
        assert!(!meta.rules.runs_on("https://example.com/admin/x"));
        assert!(!meta.rules.runs_on("https://other.test/"));
    }

    #[test]
    fn needs_a_header() {
        assert!(parse_metadata("console.log(1)", "x").is_err());
        assert!(parse_metadata("'use strict';\n// ==UserScript==\n// ==/UserScript==\n", "x").is_err());
        let meta =
            parse_metadata("\n// a comment\n// ==UserScript==\n// @match *://*/*\n// ==/UserScript==\n", "fallback")
                .unwrap();
        assert_eq!(meta.name, "fallback");
        assert!(meta.warnings.is_empty());
    }

    #[test]
    fn slugs_and_files() {
        assert_eq!(slug("Hide Promos!  v2"), "hide-promos-v2");
        assert_eq!(slug("Скрипт"), "script");
        assert_eq!(slug_of_file("hide-promos.user.js"), Some("hide-promos"));
        assert_eq!(slug_of_file("Hide.user.js"), None);
        assert_eq!(slug_of_file(".user.js"), None);
        assert_eq!(slug_of_file("notes.txt"), None);
    }

    #[test]
    fn bundling_is_for_typescript_and_modules() {
        assert!(needs_bundling("a.ts", ""));
        assert!(needs_bundling("a.user.js", "import { x } from './x.js';"));
        assert!(!needs_bundling("a.user.js", "const m = await import('./x.js');"));
        assert!(!needs_bundling("a.user.js", "console.log('import ')"));
    }

    #[test]
    fn installed_source_keeps_the_header_and_scopes_plain_code() {
        let installed = installed_source(SAMPLE, None).unwrap();
        assert!(installed.starts_with("// ==UserScript==\n// @name        Hide promos"));
        assert!(installed.contains("// ==/UserScript==\n\n(() => {\nconst x = 1;"));
        let bundled = installed_source(SAMPLE, Some("(() => { console.log(1); })();\n")).unwrap();
        assert!(bundled.ends_with("// ==/UserScript==\n\n(() => { console.log(1); })();\n"));
        assert!(parse_metadata(&template("Mine", &[]), "x").unwrap().warnings.is_empty());
    }

    #[test]
    fn test_addresses() {
        let meta = parse_metadata(SAMPLE, "x").unwrap();
        assert_eq!(test_url(&meta).as_deref(), Some("https://example.com/"));
        let meta =
            parse_metadata("// ==UserScript==\n// @match http://localhost:8080/app/*\n// ==/UserScript==\n", "x")
                .unwrap();
        assert_eq!(test_url(&meta).as_deref(), Some("http://localhost:8080/app/"));
        assert!(test_harness("x()", 10).contains("try {\nx()\n}"));
    }

    #[test]
    fn sources_wait_for_their_run_at() {
        let at = |run_at: &str| {
            Script::read(
                "s",
                &format!("// ==UserScript==\n// @match *://*/*\n// @run-at {run_at}\n// ==/UserScript==\nx()"),
            )
            .unwrap()
        };
        assert!(!at("document-start").document_start_source().contains("addEventListener"));
        assert!(at("document-end").document_start_source().contains("'DOMContentLoaded', run"));
        assert!(at("document-idle").document_start_source().contains("addEventListener('load'"));
        let loaded = at("document-idle").loaded_source();
        assert!(!loaded.contains("addEventListener"));
        assert!(loaded.contains("if (ran.has(\"s\")) return;"));
        assert!(!at("document-end").page_source(false).contains("ran.has"));
    }

    #[test]
    fn the_extension_lists_each_script() {
        let a = Script::read("hide-promos", SAMPLE).unwrap();
        let b = Script::read("nowhere", "// ==UserScript==\n// @name N\n// ==/UserScript==\nx()").unwrap();
        let c = Script::read(
            "plain",
            "// ==UserScript==\n// @match http://localhost:8080/a*\n// @run-at document-idle\n// ==/UserScript==\nx()",
        )
        .unwrap();
        let files = extension_files(&[a, b, c], 65_537);
        let manifest: Value = serde_json::from_str(&files[0].1).unwrap();
        assert_eq!(manifest["version"], "1.1.1");
        assert_eq!(manifest["manifest_version"], 3);
        let entries = manifest["content_scripts"].as_array().unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0]["matches"], json!(["<all_urls>"]));
        assert_eq!(entries[0]["exclude_matches"], json!(["https://example.com/admin/*"]));
        assert_eq!(entries[0]["world"], "ISOLATED");
        assert_eq!(entries[0]["run_at"], "document_start");
        assert_eq!(entries[0]["all_frames"], false);
        assert_eq!(entries[1]["matches"], json!(["http://localhost:8080/a*"]));
        assert_eq!(entries[1]["run_at"], "document_idle");
        assert_eq!(files.len(), 3);
        assert_eq!(files[1].0, "scripts/hide-promos.js");
        assert!(files[1].1.contains("if (!(function (rules)"));
        assert!(files[1].1.contains("\"includes\":[\"http://legacy.test/*\"]"));
    }
}
