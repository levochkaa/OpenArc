//! Userscripts (docs/plugins.md): the config folder's `scripts/*.user.js`, which the core reads into the code each
//! engine runs. The Chrome engine runs no extension of OpenArc's, so its pages take each script's
//! `document_start_source` as each document starts, with the Boosts, as the Mac app's Chrome engine tabs ask
//! `BrowserPageScripts.userScriptsProvider`: each script checks the address against its own rules and waits for its
//! `@run-at`. Ladybird's pages, which cannot run a script as a document starts, run each script's `loaded_source` once
//! the page has loaded. Private pages run none. The folder is read again when a file in it changes. No GPUI here.

use std::{cell::RefCell, collections::HashSet, path::PathBuf, time::SystemTime};

use openarc_core::userscripts::{CoreUserScript, CoreUserScriptFile, CoreUserScriptFolder, read_folder};

use crate::engine::PageId;

/// The config folder (`core_config_directory`): `OPENARC_CONFIG_DIR`, the XDG or Windows place (the Microsoft
/// Store's package has its own), and a copy's own with a runtime suffix, so checks never touch the person's files.
pub fn config_folder() -> PathBuf {
    use openarc_core::config_folder::{CoreConfigEnvironment, CoreConfigPlatform, config_directory};
    let variable = |name: &str| std::env::var(name).ok();
    PathBuf::from(config_directory(CoreConfigEnvironment {
        platform: if cfg!(windows) { CoreConfigPlatform::Windows } else { CoreConfigPlatform::Unix },
        home: variable("HOME").or_else(|| variable("USERPROFILE")).unwrap_or_default(),
        xdg_config_home: variable("XDG_CONFIG_HOME"),
        app_data: openarc_native::store_package::app_data()
            .map(|folder| folder.to_string_lossy().into_owned())
            .or_else(|| variable("APPDATA")),
        override_directory: variable("OPENARC_CONFIG_DIR"),
        runtime_suffix: crate::session::runtime_suffix(crate::launch::args()),
    }))
}

/// Each script file's name, size and change time: the folder is read again when this changes.
type Signature = Vec<(String, u64, Option<SystemTime>)>;

#[derive(Default)]
struct Scripts {
    signature: Option<Signature>,
    scripts: Vec<CoreUserScript>,
    generation: u64,
}

thread_local! {
    static SCRIPTS: RefCell<Scripts> = RefCell::new(Scripts::default());
    static PRIVATE_PAGES: RefCell<HashSet<PageId>> = RefCell::new(HashSet::new());
}

fn signature(folder: &std::path::Path) -> Signature {
    let mut files: Signature = std::fs::read_dir(folder)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .filter_map(|entry| {
                    let name = entry.file_name().to_str()?.to_owned();
                    let metadata = entry.metadata().ok().filter(|metadata| metadata.is_file())?;
                    name.ends_with(".js").then(|| (name, metadata.len(), metadata.modified().ok()))
                })
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    files
}

/// The config folder's `scripts`, where `openarc scripts install` puts a script.
pub fn folder() -> PathBuf {
    config_folder().join("scripts")
}

/// The scripts of a folder, read through the core.
pub fn read(folder: &std::path::Path, generation: u64) -> Vec<CoreUserScript> {
    let folder = read_with_problems(folder, generation);
    for problem in &folder.problems {
        log::warn!("userscript {}: {}", problem.file_name, problem.message);
    }
    folder.scripts
}

/// The scripts of a folder and the files that are not scripts, as `openarc scripts list` shows them.
pub fn read_with_problems(folder: &std::path::Path, generation: u64) -> CoreUserScriptFolder {
    let files = signature(folder)
        .into_iter()
        .filter_map(|(file_name, ..)| {
            let contents = std::fs::read_to_string(folder.join(&file_name)).ok()?;
            Some(CoreUserScriptFile { file_name, contents })
        })
        .collect();
    read_folder(files, generation)
}

/// The scripts a frame's new document runs as it starts: none in a private page, and those that leave frames alone
/// only in the main frame.
pub fn page_scripts(page: PageId, main_frame: bool) -> Vec<String> {
    current(page, |scripts| select(scripts, main_frame))
}

/// The scripts a page's main document runs once it has loaded, on an engine that cannot run them as it starts
/// (Ladybird): each script's `loaded_source`, which runs at most once per document. None in a private page.
pub fn loaded_page_scripts(page: PageId) -> Vec<String> {
    current(page, |scripts| scripts.iter().map(|script| script.loaded_source.clone()).collect())
}

fn current(page: PageId, pick: impl FnOnce(&[CoreUserScript]) -> Vec<String>) -> Vec<String> {
    if is_private_page(page) {
        return Vec::new();
    }
    let folder = folder();
    let current = signature(&folder);
    SCRIPTS.with(|scripts| {
        let mut scripts = scripts.borrow_mut();
        if scripts.signature.as_ref() != Some(&current) {
            scripts.generation += 1;
            scripts.scripts = read(&folder, scripts.generation);
            scripts.signature = Some(current);
        }
        pick(&scripts.scripts)
    })
}

fn select(scripts: &[CoreUserScript], main_frame: bool) -> Vec<String> {
    scripts
        .iter()
        .filter(|script| main_frame || !script.main_frame_only)
        .map(|script| script.document_start_source.clone())
        .collect()
}

/// A page of a private window: its documents run no userscripts.
pub fn note_private_page(page: PageId) {
    PRIVATE_PAGES.with(|pages| pages.borrow_mut().insert(page));
}

pub fn is_private_page(page: PageId) -> bool {
    PRIVATE_PAGES.with(|pages| pages.borrow().contains(&page))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_scripts_and_leaves_frames_to_those_that_allow_them() {
        let folder = std::env::temp_dir().join(format!("openarc-userscripts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(
            folder.join("everywhere.user.js"),
            "// ==UserScript==\n// @name Everywhere\n// @match https://*/*\n// ==/UserScript==\nwindow.a = 1;\n",
        )
        .unwrap();
        std::fs::write(
            folder.join("top.user.js"),
            "// ==UserScript==\n// @name Top\n// @match https://*/*\n// @noframes\n// ==/UserScript==\nwindow.b = 2;\n",
        )
        .unwrap();
        std::fs::write(folder.join("notes.txt"), "not a script").unwrap();
        let scripts = read(&folder, 1);
        assert_eq!(scripts.iter().map(|script| script.name.as_str()).collect::<Vec<_>>(), ["Everywhere", "Top"]);
        assert_eq!(select(&scripts, true).len(), 2);
        let in_frames = select(&scripts, false);
        assert_eq!(in_frames.len(), 1);
        assert!(in_frames[0].contains("window.a = 1"));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
