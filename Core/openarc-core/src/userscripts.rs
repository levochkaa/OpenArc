//! Userscripts for the apps: the scripts folder (`<config>/scripts/*.user.js`) read into what each page engine
//! runs. Chromium pages run one generated extension with content scripts only; WebKit pages run the same code as
//! page scripts. The rules live in `openarc-userscripts`, which the `openarc` tool shares.

use openarc_userscripts::{self as userscripts, RunAt, Script, World};

/// A file of the scripts folder.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreUserScriptFile {
    pub file_name: String,
    pub contents: String,
}

/// An installed script, read.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreUserScript {
    /// The file's name without `.user.js`: the script's identity.
    pub slug: String,
    pub file_name: String,
    pub name: String,
    pub version: String,
    pub description: String,
    /// `document_start`, `document_end` or `document_idle`.
    pub run_at: String,
    /// Runs in an isolated world rather than the page's own.
    pub isolated_world: bool,
    pub main_frame_only: bool,
    /// What the header asks for: `@match` and `@include` patterns as written.
    pub patterns: Vec<String>,
    /// The code for a WebKit page, guarded by the script's rules; `webkit_at_document_start` says when to add it.
    pub webkit_source: String,
    pub webkit_at_document_start: bool,
    /// The code for an engine that runs it as each document starts (the Chrome engine): it waits for its
    /// `@run-at` itself.
    pub document_start_source: String,
    /// The code for an engine that runs it once a document has loaded (Ladybird): at most once per document.
    pub loaded_source: String,
    pub warnings: Vec<String>,
}

/// A file that couldn't be read as a script.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreUserScriptProblem {
    pub file_name: String,
    pub message: String,
}

/// A file of the generated extension, by its path inside the extension's folder.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreGeneratedFile {
    pub path: String,
    pub contents: String,
}

/// The scripts folder, read.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreUserScriptFolder {
    pub scripts: Vec<CoreUserScript>,
    pub problems: Vec<CoreUserScriptProblem>,
    /// The extension for Chromium pages; empty when no script runs anywhere.
    pub extension_files: Vec<CoreGeneratedFile>,
}

fn record(file_name: &str, script: &Script, patterns: Vec<String>) -> CoreUserScript {
    let meta = &script.metadata;
    CoreUserScript {
        slug: script.slug.clone(),
        file_name: file_name.to_owned(),
        name: meta.name.clone(),
        version: meta.version.clone(),
        description: meta.description.clone(),
        run_at: meta.run_at.manifest_name().to_owned(),
        isolated_world: meta.world == World::Isolated,
        main_frame_only: meta.no_frames,
        patterns,
        webkit_source: script.page_source(meta.run_at == RunAt::DocumentIdle),
        webkit_at_document_start: meta.run_at == RunAt::DocumentStart,
        document_start_source: script.document_start_source(),
        loaded_source: script.loaded_source(),
        warnings: meta.warnings.clone(),
    }
}

/// Reads the scripts folder. `generation` counts the folder's changes and becomes the extension's version.
#[uniffi::export(name = "core_userscripts_read_folder")]
pub fn read_folder(files: Vec<CoreUserScriptFile>, generation: u64) -> CoreUserScriptFolder {
    let mut files = files;
    files.sort_by(|a, b| a.file_name.cmp(&b.file_name));
    let mut scripts = Vec::new();
    let mut records = Vec::new();
    let mut problems = Vec::new();
    for file in &files {
        let Some(slug) = userscripts::slug_of_file(&file.file_name) else {
            if file.file_name.ends_with(".js") {
                problems.push(CoreUserScriptProblem {
                    file_name: file.file_name.clone(),
                    message: "Name script files with lowercase letters, digits and dashes, ending in .user.js."
                        .to_owned(),
                });
            }
            continue;
        };
        if scripts.iter().any(|script: &Script| script.slug == slug) {
            problems.push(CoreUserScriptProblem {
                file_name: file.file_name.clone(),
                message: format!("Another file already holds the script {slug}."),
            });
            continue;
        }
        match Script::read(slug, &file.contents) {
            Ok(script) => {
                records.push(record(&file.file_name, &script, header_patterns(&file.contents)));
                scripts.push(script);
            }
            Err(message) => problems.push(CoreUserScriptProblem { file_name: file.file_name.clone(), message }),
        }
    }
    let runs_anywhere = scripts
        .iter()
        .any(|script| !script.metadata.rules.matches.is_empty() || !script.metadata.rules.includes.is_empty());
    let extension_files = if runs_anywhere {
        userscripts::extension_files(&scripts, generation)
            .into_iter()
            .map(|(path, contents)| CoreGeneratedFile { path, contents })
            .collect()
    } else {
        Vec::new()
    };
    CoreUserScriptFolder { scripts: records, problems, extension_files }
}

/// `@match` and `@include` values as the header writes them.
fn header_patterns(source: &str) -> Vec<String> {
    let Some((start, end)) = userscripts::header_range(source) else { return Vec::new() };
    source[start..end]
        .lines()
        .filter_map(|line| {
            let entry = line.trim().strip_prefix("//")?.trim().strip_prefix('@')?;
            let (key, value) = entry.split_once(char::is_whitespace)?;
            matches!(key, "match" | "include").then(|| value.trim().to_owned())
        })
        .collect()
}

/// Whether a script runs on an address, as the pages decide it.
#[uniffi::export(name = "core_userscript_runs_on")]
pub fn runs_on(source: String, url: String) -> bool {
    userscripts::parse_metadata(&source, "script").is_ok_and(|meta| meta.rules.runs_on(&url))
}

/// Where `openarc scripts test` tries a script without `--url`, from its first `@match`.
#[uniffi::export(name = "core_userscript_test_url")]
pub fn test_url(source: String) -> Option<String> {
    userscripts::parse_metadata(&source, "script").ok().and_then(|meta| userscripts::test_url(&meta))
}

/// The page script that runs a script's code once and answers `{logs, errors}`.
#[uniffi::export(name = "core_userscript_test_harness")]
pub fn test_harness(source: String) -> String {
    let code = userscripts::header_range(&source).map_or(source.as_str(), |(_, end)| &source[end..]);
    userscripts::test_harness(code, 1500)
}

/// A script ready to install: its file in the scripts folder and what its header left out.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreUserScriptInstall {
    pub slug: String,
    pub file_name: String,
    pub name: String,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum CoreUserScriptError {
    #[error("{message}")]
    Invalid { message: String },
}

/// Checks a script the `openarc` tool sends and names its file: `name` when given, else the header's `@name`.
#[uniffi::export(name = "core_userscript_prepare_install")]
pub fn prepare_install(source: String, name: Option<String>) -> Result<CoreUserScriptInstall, CoreUserScriptError> {
    let meta = userscripts::parse_metadata(&source, name.as_deref().unwrap_or("script"))
        .map_err(|message| CoreUserScriptError::Invalid { message })?;
    let slug = userscripts::slug(name.as_deref().filter(|name| !name.trim().is_empty()).unwrap_or(&meta.name));
    Ok(CoreUserScriptInstall {
        file_name: userscripts::file_name(&slug),
        slug,
        name: meta.name,
        warnings: meta.warnings,
    })
}

/// The file of an installed script by its slug or its name, or `None`.
#[uniffi::export(name = "core_userscript_file_for")]
pub fn file_for(scripts: Vec<CoreUserScript>, name: String) -> Option<String> {
    let wanted = name.trim();
    scripts
        .iter()
        .find(|script| script.slug == wanted)
        .or_else(|| scripts.iter().find(|script| script.name == wanted))
        .or_else(|| scripts.iter().find(|script| script.slug == userscripts::slug(wanted)))
        .map(|script| script.file_name.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, contents: &str) -> CoreUserScriptFile {
        CoreUserScriptFile { file_name: name.into(), contents: contents.into() }
    }

    const PROMOS: &str = "// ==UserScript==\n// @name Hide promos\n// @match https://*.example.com/*\n// @run-at document-idle\n// ==/UserScript==\n(() => { document.body.dataset.x = 1; })();\n";

    #[test]
    fn reads_the_folder() {
        let folder = read_folder(
            vec![
                file("hide-promos.user.js", PROMOS),
                file("Bad Name.user.js", PROMOS),
                file("broken.user.js", "x()"),
                file("readme.md", "hi"),
            ],
            3,
        );
        assert_eq!(folder.scripts.len(), 1);
        let script = &folder.scripts[0];
        assert_eq!(script.slug, "hide-promos");
        assert_eq!(script.name, "Hide promos");
        assert_eq!(script.patterns, vec!["https://*.example.com/*"]);
        assert_eq!(script.run_at, "document_idle");
        assert!(!script.webkit_at_document_start);
        assert!(script.webkit_source.contains("addEventListener('load'"));
        assert!(script.document_start_source.contains("addEventListener('load'"));
        assert!(!script.loaded_source.contains("addEventListener"));
        assert!(script.loaded_source.contains("ran.has(\"hide-promos\")"));
        assert_eq!(folder.problems.len(), 2);
        assert_eq!(folder.extension_files.len(), 2);
        assert_eq!(folder.extension_files[1].path, "scripts/hide-promos.js");
        assert!(
            read_folder(vec![file("a.user.js", "// ==UserScript==\n// ==/UserScript==\n")], 1)
                .extension_files
                .is_empty()
        );
    }

    #[test]
    fn prepares_an_install() {
        let install = prepare_install(PROMOS.into(), None).unwrap();
        assert_eq!(install.file_name, "hide-promos.user.js");
        assert_eq!(prepare_install(PROMOS.into(), Some("Mine".into())).unwrap().slug, "mine");
        assert!(prepare_install("x".into(), None).is_err());
        assert!(runs_on(PROMOS.into(), "https://www.example.com/".into()));
        assert!(!runs_on(PROMOS.into(), "https://example.org/".into()));
        let folder = read_folder(vec![file("hide-promos.user.js", PROMOS)], 1);
        assert_eq!(file_for(folder.scripts.clone(), "Hide promos".into()).as_deref(), Some("hide-promos.user.js"));
        assert_eq!(file_for(folder.scripts, "nope".into()), None);
    }
}
