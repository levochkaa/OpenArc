//! Linux: the default browser, as freedesktop.org's MIME applications spec keeps it: `mimeapps.list` files name the
//! desktop file that opens `x-scheme-handler/https`. The packages install `openarc.desktop` system-wide; an AppImage or
//! an unpacked build writes its own to `~/.local/share/applications` when it becomes the default.

use std::path::{Path, PathBuf};

/// The desktop file's name, which the packages install and `StartupWMClass` matches.
pub const DESKTOP_FILE: &str = "openarc.desktop";

const TYPES: &[&str] = &["x-scheme-handler/http", "x-scheme-handler/https", "text/html", "application/xhtml+xml"];

/// Types the desktop file opens without becoming their default: PDFs show up under Open With.
const OTHER_TYPES: &[&str] = &["application/pdf", "x-scheme-handler/openarc", MAILTO];

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

pub(crate) fn config_home() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| home().join(".config"))
}

pub(crate) fn data_home() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| home().join(".local/share"))
}

pub(crate) fn dirs(variable: &str, default: &str) -> Vec<PathBuf> {
    std::env::var(variable)
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| default.to_owned())
        .split(':')
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .collect()
}

/// The `mimeapps.list` files in the order the spec reads them, desktop-specific ones (`gnome-mimeapps.list`) first
/// in each folder.
fn mimeapps_files() -> Vec<PathBuf> {
    let desktops: Vec<String> = std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .split(':')
        .filter(|desktop| !desktop.is_empty())
        .map(str::to_lowercase)
        .collect();
    let mut folders = vec![config_home()];
    folders.extend(dirs("XDG_CONFIG_DIRS", "/etc/xdg"));
    folders.push(data_home().join("applications"));
    folders
        .extend(dirs("XDG_DATA_DIRS", "/usr/local/share:/usr/share").into_iter().map(|dir| dir.join("applications")));
    let mut files = Vec::new();
    for folder in folders {
        for desktop in &desktops {
            files.push(folder.join(format!("{desktop}-mimeapps.list")));
        }
        files.push(folder.join("mimeapps.list"));
    }
    files
}

/// The first desktop file a `mimeapps.list`'s `[Default Applications]` names for `mime`.
fn default_in(text: &str, mime: &str) -> Option<String> {
    let mut in_defaults = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_defaults = line == "[Default Applications]";
        } else if in_defaults
            && let Some((key, value)) = line.split_once('=')
            && key.trim() == mime
        {
            return value.split(';').map(str::trim).find(|entry| !entry.is_empty()).map(str::to_owned);
        }
    }
    None
}

/// The desktop file that opens `mime`, by the first `mimeapps.list` that names one.
pub fn default_application(mime: &str) -> Option<String> {
    mimeapps_files()
        .iter()
        .filter_map(|file| std::fs::read_to_string(file).ok())
        .find_map(|text| default_in(&text, mime))
}

/// Whether this copy can change the default browser. A Flatpak cannot: its sandbox shows neither the desktop's choice
/// nor a way to change it, so that stays in the desktop's own settings.
pub fn can_be_default() -> bool {
    !Path::new("/.flatpak-info").exists()
}

/// Whether web links open with OpenArc; true where the app cannot tell ([`can_be_default`]).
pub fn is_default() -> bool {
    if !can_be_default() {
        return true;
    }
    if default_application("x-scheme-handler/https").as_deref() != Some(DESKTOP_FILE) {
        return false;
    }
    let Some(program) = launcher() else { return false };
    // A user entry takes precedence even if the AppImage it points at has since gone away.
    std::iter::once(data_home())
        .chain(dirs("XDG_DATA_DIRS", "/usr/local/share:/usr/share"))
        .find_map(|dir| std::fs::read_to_string(dir.join("applications").join(DESKTOP_FILE)).ok())
        .is_some_and(|entry| starts_program(&entry, &program))
}

/// `text` with `[Default Applications]` naming `desktop_file` for the given web types, the rest kept.
fn with_defaults(text: &str, desktop_file: &str, types: &[&str]) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut section: Option<usize> = None;
    let mut in_defaults = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_defaults = trimmed == "[Default Applications]";
            if in_defaults {
                section = Some(lines.len());
            }
        } else if in_defaults && trimmed.split_once('=').is_some_and(|(key, _)| types.contains(&key.trim())) {
            continue;
        }
        lines.push(line.to_owned());
    }
    let entries = types.iter().map(|mime| format!("{mime}={desktop_file};"));
    match section {
        Some(index) => {
            lines.splice(index + 1..index + 1, entries);
        }
        None => {
            if lines.last().is_some_and(|line| !line.trim().is_empty()) {
                lines.push(String::new());
            }
            lines.push("[Default Applications]".to_owned());
            lines.extend(entries);
        }
    }
    lines.join("\n") + "\n"
}

/// The program a desktop file starts: the AppImage itself when running from one, else this executable.
pub(crate) fn launcher() -> Option<PathBuf> {
    if let Some(image) = std::env::var_os("APPIMAGE").map(PathBuf::from).filter(|path| path.is_file()) {
        return Some(image);
    }
    let exe = std::env::current_exe().ok()?;
    launcher_for(&exe).filter(|launcher| launcher.is_file())
}

/// Chrome hosts the shell in chrome-engine/chrome. Launching that file opens a stock browser.
fn launcher_for(exe: &Path) -> Option<PathBuf> {
    let folder = exe.parent()?;
    if folder.ends_with("chrome-engine") { Some(folder.parent()?.join("openarc")) } else { Some(exe.to_owned()) }
}

/// Only the main command handles incoming links. An action can still name a different binary.
pub(crate) fn starts_program(text: &str, program: &Path) -> bool {
    let mut main = false;
    let mut exec = None;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            main = line == "[Desktop Entry]";
        } else if main {
            if let Some(value) = line.strip_prefix("Exec=") {
                exec = Some(value);
            }
            if let Some(value) = line.strip_prefix("TryExec=")
                && value != "openarc"
                && value != crate::desktop_entry::value(&program.to_string_lossy())
            {
                return false;
            }
        }
    }
    let Some(exec) = exec else { return false };
    if let Some(rest) = exec.strip_prefix(&crate::desktop_entry::command(program)) {
        return rest.is_empty() || rest.starts_with(char::is_whitespace);
    }
    let Some(command) = exec.split_whitespace().next() else { return false };
    let executable = if command.contains('/') {
        PathBuf::from(command)
    } else {
        // Packages install Exec=openarc with a link on PATH.
        let Some(path) = std::env::var_os("PATH") else { return false };
        let Some(file) = std::env::split_paths(&path).map(|dir| dir.join(command)).find(|file| file.is_file()) else {
            return false;
        };
        file
    };
    executable.canonicalize().is_ok_and(|exe| program.canonicalize().is_ok_and(|current| current == exe))
}

fn installed_system_wide(program: &Path) -> bool {
    dirs("XDG_DATA_DIRS", "/usr/local/share:/usr/share").iter().any(|dir| {
        std::fs::read_to_string(dir.join("applications").join(DESKTOP_FILE))
            .is_ok_and(|text| starts_program(&text, program))
    })
}

/// A desktop file quoting `program` as the spec's `Exec` key needs.
fn desktop_entry(program: &Path) -> String {
    let quoted = crate::desktop_entry::command(program);
    format!(
        "[Desktop Entry]\nVersion=1.5\nType=Application\nName=OpenArc\nGenericName=Web Browser\nComment=Browse the web\n\
         Exec={quoted} %U\nIcon=openarc\nTerminal=false\nCategories=Network;WebBrowser;\n\
         MimeType={};{};\nStartupNotify=true\nStartupWMClass=openarc\n\
         Actions=new-tab;new-window;new-private-window;show-small-windows;close-small-windows;\n\n\
         [Desktop Action new-tab]\nName=New Tab\nExec={quoted} --new-tab\n\n\
         [Desktop Action new-window]\nName=New Window\nExec={quoted} --new-window\n\n\
         [Desktop Action new-private-window]\nName=New Incognito Window\nExec={quoted} --incognito\n\n\
         [Desktop Action show-small-windows]\nName=Show Small Windows\nExec={quoted} --show-small-windows\n\n\
         [Desktop Action close-small-windows]\nName=Close Small Windows\nExec={quoted} --close-small-windows\n",
        TYPES.join(";"),
        OTHER_TYPES.join(";")
    )
}

/// Copies the icons beside the program (`share/icons/hicolor`) into the person's icon theme folder, so the desktop
/// file's `Icon=openarc` finds them once the AppImage is unmounted.
fn install_icons(program_dir: &Path) {
    let source = program_dir.join("share/icons/hicolor");
    let Ok(sizes) = std::fs::read_dir(&source) else { return };
    for size in sizes.flatten() {
        let icon = size.path().join("apps/openarc.png");
        if icon.is_file() {
            let target = data_home().join("icons/hicolor").join(size.file_name()).join("apps");
            if std::fs::create_dir_all(&target).is_ok() {
                std::fs::copy(&icon, target.join("openarc.png")).ok();
            }
        }
    }
}

fn run(program: &str, args: &[&str]) -> bool {
    std::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// A previous AppImage's user entry shadows the package with the same desktop id.
/// Keep custom labels, icons and unrelated actions when redirecting it to this install.
fn redirect_entry(text: &str, program: &Path) -> String {
    let fresh = desktop_entry(program);
    let mut commands = std::collections::HashMap::new();
    let mut section = "";
    for line in fresh.lines() {
        if line.starts_with('[') {
            section = line;
        } else if line.starts_with("Exec=") {
            commands.insert(section, line);
        }
    }
    let mut entry = String::new();
    let mut main = false;
    section = "";
    for line in text.lines() {
        if line.starts_with('[') {
            section = line;
        }
        if line.starts_with("Exec=")
            && let Some(command) = commands.get(section)
        {
            main |= section == "[Desktop Entry]";
            entry.push_str(command);
        } else if section == "[Desktop Entry]" && line.starts_with("TryExec=") {
            entry.push_str("TryExec=");
            entry.push_str(&crate::desktop_entry::value(&program.to_string_lossy()));
        } else {
            entry.push_str(line);
        }
        entry.push('\n');
    }
    if main { entry } else { fresh }
}

fn register_launcher() -> std::io::Result<()> {
    let program = launcher().ok_or(std::io::ErrorKind::NotFound)?;
    let applications = data_home().join("applications");
    let path = applications.join(DESKTOP_FILE);
    let entry = match std::fs::read_to_string(&path) {
        Ok(existing) if installed_system_wide(&program) => redirect_entry(&existing, &program),
        Ok(_) => desktop_entry(&program),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            if installed_system_wide(&program) {
                return Ok(());
            }
            desktop_entry(&program)
        }
        Err(err) => return Err(err),
    };
    std::fs::create_dir_all(&applications)?;
    std::fs::write(path, entry)?;
    if let Some(dir) = program.parent() {
        install_icons(dir);
    }
    run("update-desktop-database", &[&applications.to_string_lossy()]);
    Ok(())
}

/// Register the launcher before handing any links to it.
pub fn make_default() {
    if register_launcher().is_ok() {
        set_handlers(DESKTOP_FILE);
    }
}

/// Do not collapse distinct associations into one browser when switching back.
fn common_handler(lookup: impl Fn(&str) -> Option<String>) -> Option<String> {
    let first = lookup(TYPES[0])?;
    TYPES[1..].iter().all(|mime| lookup(mime).as_ref() == Some(&first)).then_some(first)
}

pub fn current_browser() -> Option<String> {
    common_handler(default_application).filter(|name| valid_desktop_id(name))
}

fn valid_desktop_id(name: &str) -> bool {
    name.ends_with(".desktop")
        && !name.starts_with(['-', '.'])
        && !name.contains(['/', ';', '='])
        && !name.chars().any(char::is_control)
}

pub fn make_default_to(desktop_file: &str) {
    if valid_desktop_id(desktop_file) && current_browser().as_deref() == Some(DESKTOP_FILE) {
        set_handlers(desktop_file);
    }
}

fn set_handlers(desktop_file: &str) {
    run("xdg-settings", &["set", "default-web-browser", desktop_file]);
    if current_browser().as_deref() != Some(desktop_file) {
        set_user_handlers(&config_home(), mimeapps_files(), desktop_file);
    }
}

/// A desktop-specific default wins over the generic file. Change each association in
/// the first user file that controls it, leaving other desktops and system files alone.
fn set_user_handlers(config: &Path, files: Vec<PathBuf>, desktop_file: &str) {
    let generic = config.join("mimeapps.list");
    let mut remaining = TYPES.to_vec();
    for path in files {
        if path.parent() != Some(config) || remaining.is_empty() {
            break;
        }
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(_) => return,
        };
        let mut changes = Vec::new();
        remaining.retain(|&mime| {
            let current = default_in(&text, mime);
            if current.is_none() && path != generic {
                return true;
            }
            if current.as_deref() != Some(desktop_file) {
                changes.push(mime);
            }
            false
        });
        if !changes.is_empty() && std::fs::create_dir_all(config).is_ok() {
            std::fs::write(&path, with_defaults(&text, desktop_file, &changes)).ok();
        }
        if path == generic {
            break;
        }
    }
}

const MAILTO: &str = "x-scheme-handler/mailto";

/// Put OpenArc first for email links, keeping the previous apps in order for when the switch goes off.
fn with_email_default(text: &str, on: bool) -> String {
    let mut lines = Vec::new();
    let mut in_defaults = false;
    let mut section = None;
    let mut apps = Vec::new();
    if on {
        apps.push(DESKTOP_FILE);
    }
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_defaults = trimmed == "[Default Applications]";
            if in_defaults {
                section = Some(lines.len());
            }
        } else if in_defaults
            && let Some((key, value)) = trimmed.split_once('=')
            && key.trim() == MAILTO
        {
            apps.extend(value.split(';').map(str::trim).filter(|name| !name.is_empty() && *name != DESKTOP_FILE));
            continue;
        }
        lines.push(line.to_owned());
    }
    if !apps.is_empty() {
        let index = section.unwrap_or_else(|| {
            if lines.last().is_some_and(|line| !line.trim().is_empty()) {
                lines.push(String::new());
            }
            lines.push("[Default Applications]".to_owned());
            lines.len() - 1
        });
        lines.insert(index + 1, format!("{MAILTO}={};", apps.join(";")));
    }
    lines.join("\n") + "\n"
}

/// Use the desktop-specific user file when it already controls email. Never edit a system file.
pub fn set_email_app(on: bool) {
    let config = config_home();
    let file = mimeapps_files()
        .into_iter()
        .take_while(|path| path.parent() == Some(config.as_path()))
        .find(|path| std::fs::read_to_string(path).is_ok_and(|text| default_in(&text, MAILTO).is_some()))
        .unwrap_or_else(|| config.join("mimeapps.list"));
    let text = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(_) => return,
    };
    if on {
        if register_launcher().is_err() {
            return;
        }
    } else if default_in(&text, MAILTO).as_deref() != Some(DESKTOP_FILE) {
        return;
    }
    if std::fs::create_dir_all(config).is_ok() {
        std::fs::write(file, with_email_default(&text, on)).ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_start_the_shell_even_when_chrome_hosts_it() {
        let shell = Path::new("/opt/openarc/openarc");
        for executable in [shell, Path::new("/opt/openarc/chrome-engine/chrome")] {
            assert_eq!(launcher_for(executable).as_deref(), Some(shell));
        }
    }

    #[test]
    fn trial_never_assumes_mixed_or_missing_handlers_were_one_browser() {
        let browser = "example.browser.desktop";
        assert_eq!(common_handler(|_| Some(browser.into())).as_deref(), Some(browser));
        assert_eq!(common_handler(|mime| (mime != "text/html").then(|| browser.into())), None);
        assert_eq!(
            common_handler(|mime| Some(if mime == "text/html" { "editor.desktop" } else { browser }.into())),
            None
        );
        assert!(valid_desktop_id(browser));
        for bad in ["-x.desktop", "a;b.desktop", "../b.desktop", "a\nx=y.desktop", "bad"] {
            assert!(!valid_desktop_id(bad));
        }
    }

    #[test]
    fn the_first_default_counts() {
        let text = "[Added Associations]\nx-scheme-handler/https=other.desktop;\n\n[Default Applications]\n\
                    x-scheme-handler/https=openarc.desktop;firefox.desktop;\ntext/html=firefox.desktop\n";
        assert_eq!(default_in(text, "x-scheme-handler/https").as_deref(), Some("openarc.desktop"));
        assert_eq!(default_in(text, "text/html").as_deref(), Some("firefox.desktop"));
        assert_eq!(default_in(text, "x-scheme-handler/http"), None);
    }

    #[test]
    fn defaults_replace_the_types_and_keep_the_rest() {
        let text = "[Default Applications]\nx-scheme-handler/https=firefox.desktop;\nimage/png=eog.desktop;\n\n\
                    [Added Associations]\ntext/html=firefox.desktop;\n";
        let written = with_defaults(text, "openarc.desktop", TYPES);
        for mime in TYPES {
            assert_eq!(default_in(&written, mime).as_deref(), Some("openarc.desktop"), "{mime}");
        }
        assert_eq!(default_in(&written, "image/png").as_deref(), Some("eog.desktop"));
        assert!(written.contains("[Added Associations]\ntext/html=firefox.desktop;"));
        assert_eq!(written.matches("x-scheme-handler/https=").count(), 1, "{written}");
        let fresh = with_defaults("", "openarc.desktop", TYPES);
        assert!(fresh.starts_with("[Default Applications]\n"), "{fresh}");
    }

    #[test]
    fn a_desktop_override_wins_even_after_setting_the_generic_default() {
        let config = std::env::temp_dir().join(format!("openarc-mime-{}", std::process::id()));
        std::fs::create_dir(&config).unwrap();
        let gnome = config.join("gnome-mimeapps.list");
        let kde = config.join("kde-mimeapps.list");
        let generic = config.join("mimeapps.list");
        let old = "[Default Applications]\nx-scheme-handler/https=other.desktop;\nimage/png=viewer.desktop;\n";
        std::fs::write(&gnome, old).unwrap();
        std::fs::write(&kde, old).unwrap();
        let files = vec![gnome.clone(), kde.clone(), generic.clone()];
        for handler in [DESKTOP_FILE, "other.desktop"] {
            set_user_handlers(&config, files.clone(), handler);
            for mime in TYPES {
                let actual = files.iter().find_map(|file| default_in(&std::fs::read_to_string(file).unwrap(), mime));
                assert_eq!(actual.as_deref(), Some(handler));
            }
            let text = std::fs::read_to_string(&gnome).unwrap();
            assert_eq!(default_in(&text, "image/png").as_deref(), Some("viewer.desktop"));
            assert_eq!(default_in(&text, "text/html"), None);
            assert_eq!(std::fs::read_to_string(&kde).unwrap(), old);
        }
        std::fs::remove_dir_all(config).unwrap();
    }

    #[test]
    fn the_email_default_comes_and_goes_alone() {
        let text = "[Default Applications]\ntext/html=other.desktop;\nx-scheme-handler/mailto=mail.desktop;\n";
        let on = with_email_default(text, true);
        assert_eq!(default_in(&on, MAILTO).as_deref(), Some(DESKTOP_FILE));
        assert_eq!(default_in(&on, "text/html").as_deref(), Some("other.desktop"));
        assert_eq!(with_email_default(&on, true), on);
        let off = with_email_default(&on, false);
        let fresh = with_email_default("", true);
        assert_eq!(default_in(&fresh, MAILTO).as_deref(), Some(DESKTOP_FILE));
        assert_eq!(default_in(&with_email_default(&fresh, false), MAILTO), None);
        assert_eq!(default_in(&off, MAILTO).as_deref(), Some("mail.desktop"));
        assert_eq!(default_in(&off, "text/html").as_deref(), Some("other.desktop"));
    }

    #[test]
    fn the_desktop_id_alone_cannot_identify_the_default_installation() {
        let old = Path::new("/apps/old.AppImage");
        let current = Path::new("/apps/100% App/openarc");
        assert!(starts_program(&desktop_entry(current), current));
        let stale = desktop_entry(old)
            + &format!("[Desktop Action extra]\nExec={} --extra\n", crate::desktop_entry::command(current));
        assert!(!starts_program(&stale, current));
        assert!(starts_program(&redirect_entry(&stale, current), current));
        assert!(!starts_program(
            &desktop_entry(current).replace("Type=Application", "Type=Application\nTryExec=/apps/old.AppImage"),
            current
        ));
    }

    #[test]
    fn switching_from_an_appimage_redirects_the_user_entry_that_shadows_the_package() {
        let old = desktop_entry(Path::new("/opt/old.AppImage"))
            .replace("Name=OpenArc", "Name=My Browser\nTryExec=/opt/old.AppImage")
            + "[Desktop Action custom]\nExec=custom --flag\n";
        let program = Path::new("/opt/App 2/openarc");
        let entry = redirect_entry(&old, program);
        assert_eq!(entry.matches("Exec=\"/opt/App 2/openarc\" ").count(), 6);
        assert!(entry.contains("Name=My Browser\nTryExec=/opt/App 2/openarc\n"));
        assert!(entry.ends_with("Exec=custom --flag\n"));
        assert!(!entry.contains("old.AppImage"));
        assert_eq!(redirect_entry(&entry, program), entry);
    }

    #[test]
    fn the_desktop_entry_quotes_its_program() {
        let entry = desktop_entry(Path::new("/home/a b/Web \"Browser\"$.AppImage"));
        assert!(entry.contains(r#"Exec="/home/a b/Web \\"Browser\\"\\$.AppImage" %U"#), "{entry}");
        assert!(entry.contains("StartupWMClass=openarc"));
        assert!(entry.contains(
            "MimeType=x-scheme-handler/http;x-scheme-handler/https;text/html;application/xhtml+xml;application/pdf;\
             x-scheme-handler/openarc;x-scheme-handler/mailto;\n"
        ));
    }

    #[test]
    fn the_main_launcher_and_all_actions_accept_percent_in_the_path() {
        let entry = desktop_entry(Path::new("/home/100%/Browser.AppImage"));
        let exec = format!("Exec={} ", crate::desktop_entry::command(Path::new("/home/100%/Browser.AppImage")));
        assert_eq!(entry.matches(&exec).count(), 6);
        assert!(entry.contains(&format!("{exec}%U\n")));
    }

    /// Run inside a Flatpak too, it checks the other answer.
    #[test]
    fn a_flatpak_leaves_the_default_browser_to_the_desktop() {
        let sandboxed = std::env::var_os("FLATPAK_ID").is_some();
        assert_eq!(can_be_default(), !sandboxed);
        assert!(is_default() || !sandboxed);
    }

    #[test]
    fn becoming_the_default_browser_keeps_the_pdf_viewer() {
        let old = "[Default Applications]\napplication/pdf=viewer.desktop;\n";
        let written = with_defaults(old, DESKTOP_FILE, TYPES);
        assert_eq!(default_in(&written, "application/pdf").as_deref(), Some("viewer.desktop"));
        assert!(!with_defaults("", DESKTOP_FILE, TYPES).contains("application/pdf"));
        assert!(!TYPES.contains(&MAILTO));
    }
}
