//! A control file for checks (`script/gpui_shell/parity.py` on Windows and Linux, where no accessibility API reaches
//! the shell from a script): with `OPENARC_SHELL_CONTROL=<file>`, the app reads one command a line as the file
//! grows and appends each answer, numbered as its line, to `<file>.out`. The first eight commands click their control
//! as `openarc ui click` does, with the window's own mouse events: one that something covers answers an error. Keys and
//! text come through the system as a person's do. Each command goes to the front window: the one that opened or came
//! forward last.
//!
//!   press-tab <title>          a tab row, split chip or Favorite whose title starts with this; without a click when
//!                              the sidebar does not show it (hidden, a closed folder, another Space), as the next two
//!   press-folder <title>       a folder row
//!   press-space-header         the selected Space's title row
//!   permission allow|block     that button of the shown page's permission prompt
//!   password save|not-now|never|fill [n]
//!                              that button of the password prompt (fill: its first sign-in, or the nth from 0)
//!   dialog-press <label>       the control so titled in the open menu, else in the shell's dialog or sheet shown last
//!                              (on the Mac, one that `openarc ui` opened)
//!   page-note-press            the button of the note at the page's corner
//!   whats-new-press            the "See what's new" card
//!   action <name>              an action by its name, such as `openarc::NewTab`
//!   open-in-split <title>      Open in Split View on the tab whose title starts with this, beside the shown one
//!   github-live-folder         Live Folders ▸ GitHub on the selected Space
//!   extensions                 the profile's extensions, `id name pinned` a line, read again
//!   profile-smoke-extension   debug parity fixture only: whether Profile 1 sees OpenArc Smoke Test
//!   open-extension <id>        the extension's action, as its pinned button runs it
//!   extension-action <id>      what the engine says the extension's action did, as its JSON
//!   space-profile <folder>     Set Profile on the selected Space, asking first as the menu does
//!   appearance <name>          Settings ▸ Appearance: system, light or dark, as its picker sets it
//!   app-icon <name>            Settings ▸ Appearance: the app's icon by its name (`standard`, `candy`, …), as its row sets it
//!   state                      what the window shows, as one line of JSON (the Space's theme as stored)
//!   windows                    the browser windows, `; ` between them: index, front or back, first or additional,
//!                              frame, title
//!   boosts                     the Boosts, `host on|off title css:<bytes> js:<bytes> zapped:<count> id:<id>` a line,
//!                              then the Boost whose editor shows, `editor: host id:<id>`
//!   edit-boost                 Edit Boost for the shown page (its first Boost or a new one), as the + menu's
//!   new-boost                  one more Boost for the shown page's site, as the site control center's New Boost…
//!   boost-css <css>            the open editor's Boost takes this CSS, as the code panel's
//!   type-boost-code <text>     types into the code panel's editor (`\n` for a new line), as its keys do
//!   easel-picture <path>       writes the shown Easel's picture to a PNG at the path, as Save as Image… does
//!   window-picture <path>      writes the window's last frame, rendered again off screen, to a PNG at the path
//!   pin-extension <id>         Pin on the extension's menu
//!   anchor <id>                where an element with a tooltip is: `x y width height scale`, in the window's
//!                              points from its top left, and its pixels per point; the chat panel's own
//!                              `browser.chat-panel.toggle`, its edge's `.resize` and the window's edge's `.reveal` too
//!   anchors                    the ids of the elements with a tooltip the window laid out last
//!   tab-anchor <title>         the same for a tab's row in the sidebar or its tab along the top, by the start of
//!                              its title
//!   tab-close-anchor <title>   the same for the row's close button, there while the pointer is on the row
//!   command-bar-row <index>    the same for a suggestion's row of the open command bar
//!   hover <id>|off             moves the pointer onto the middle of the element with a tooltip whose id is this
//!                              or starts with it, or off the window, through the window's input dispatch as a move
//!                              of the mouse comes in: its hover handlers run, without the system's pointer
//!   engine <key>               the engine setting as Settings' picker writes it (chrome, webkit, ladybird), then
//!                              its switch: `live` when the tabs move to it, `relaunch` when only a relaunch can
//!   engines                    the active engine, then each tab with a page and the engine drawing it
//!                              (`active=webkit; Title=webkit; …`)
//!   page-devtools <method> <params>
//!                              sends a DevTools method to the shown page's engine, as the agent socket does;
//!                              `page-devtools-answer` gives its answer when it came (`pending` before), cut short
//!   small-window-hot-key       whether the system holds New Small Window's shortcut for the app (`held`, `none`)
//!   zoom-level                 the shown page's zoom level as its engine reports it
//!   certificates               how many certificates the shown page's engine gives for its chain
//!   picture-in-picture         whether the shown tab's video plays in Picture in Picture (`yes`, `no`)
//!   pip-press <command> [value]
//!                              a key of the newest Picture in Picture window's controls (`playPause`, `seekBy 10`,
//!                              `backToTab`, `minimize`, `close`…), as its click sends it
//!   pip-frame                  the newest Picture in Picture window's frame, `x y width height`, or `none`
//!   pip-move <dx> <dy>         moves it by that much as a drag let go there does, kept inside its screen
//!   capture-outline <x> <y> <width> <height>
//!                              outlines that part of the page (fractions of it, y down) on Capture…'s overlay, as a
//!                              drag over it does
//!   capture-card <row>|write <path>
//!                              a row of the capture card's Send To menu (`library`, `copy`, `save`, `retake`,
//!                              `easel`), as its click runs it, or its picture written to a PNG at the path
//!   update-action              the update toast's button (Restart and Update, Download Update), as its click runs it
//!   idle on|off                the computer counts as idle for a downloaded update (Windows, Linux), as with the
//!                              screen saver running, without locking the machine; `media` answers whether a tab
//!                              plays, which keeps the update waiting
//!   download-click <name>      a click on the finished download of this name (the Library's, else the download
//!                              folder's file): `viewer` when the file viewer shows it, `system` when the app the
//!                              system has for it opens it (`OPENARC_SYSTEM_OPEN_LOG` takes the path instead)
//!   download-hover <name>      the pointer resting on that download's row: Space previews it in Quick Look on the
//!                              Mac; the file Space shows now, or `none`
//!   download-unhover           the pointer leaving that row
//!   space-preview              the file Space previews now, or `none`
//!   file-viewer                what the file viewer shows: `none`, or `shown <name> <n>/<count> <address>`
//!   file-viewer-step <offset>  its previous (-1) or next (1) file, as its arrows go
//!   file-viewer-close          closes it, as its Close button does
//!   passwords                  Settings ▸ Passwords' rows, `host username` each, `; ` between them (`none` for none)
//!   password-row copy|edit <n> Copy or Edit on Settings ▸ Passwords' nth row (from 0), as its button does
//!   clipboard                  the clipboard's text, or what a check's copy keeps instead (`OPENARC_PARITY_CLIPBOARD`)
//!   set-check-clipboard <text> seed the private clipboard for Paste URL as New Tab on Windows and Linux
//!   nav-click back|forward|reload   run a navigation button's modified click
//!   page-watches               Notify Me's watches, `address<TAB>condition<TAB>frequency<TAB>daily minute`, `; `
//!                              between them (the frequency's place in the sheet's menu: hourly, every 6 hours, daily)
//!   page-watch-check           checks every watch now as if its page had changed since its last check: what the model
//!                              says is told in the system's notification
//!   site-settings              the shown page's own settings as the site control center lists them, `kind value`
//!                              each, `; ` between them
//!   site-setting <kind> <allow|block|ask>
//!                              sets one of them, as its menu in the site control center does
//!   devtools-frame             the shown tab's docked Developer Tools as last laid out: `x y width height scale`, in
//!                              the window's points from its top left, or `none`
//!   over-pages                 what the window drew over its pages in its last frame (the floating sidebar, the
//!                              chat's preview, pills, palettes): the window's pixels per point, then
//!                              `x y width height radius` of each in the window's points, `; ` between them
//!   chat-preview [off]         the chat's preview from the window's edge, as the pointer resting there shows it; it
//!                              stays while the window is not the active one, until `off`
//!   gesture <x> <y> <step>…    plays a trackpad's scroll at that point of the window (its points), a step each 16 ms,
//!                              as the platform delivers one: `s<dx>,<dy>` its start, `m<dx>,<dy>` a move (the
//!                              fingers', or inertia after the end), `e` the end as the fingers lift, `c` a cancel,
//!                              `l<dx>,<dy>` a mouse wheel's lines, `w<ms>` a wait (`window/gesture_check.rs`);
//!                              `state` has `gesture_playing` while it plays, and what the gestures drive
//!   new-space <title>          a new Space, selected; `select-space <title>` selects one (`#<n>` the nth, from 0)
//!                              and `delete-space <title>` deletes one with its tabs, without their menus and questions
//!   library <section>|close    opens the Library on a section by its key (`downloads`, `spaces`), or closes it
//!   gesture-record start       keeps the scroll events that reach the window from now on, a real touchpad's too;
//!                              `gesture-record` gives them and stops: the first one's point, then each as a step
//!                              of `gesture`, so the answer after `gesture ` plays the same swipe again
//!   trace start                records each frame drawn from now on; `trace` gives them and stops: `; ` between
//!                              frames, each `ms shown moving library-edge page-left page-width placed-x
//!                              placed-width`, the last two where the page's own window stood after the frame

use super::area_capture::AreaCaptureHost as _;
use super::boosts::BoostsHost as _;
use std::{fmt::Write as _, path::PathBuf, time::Duration};

use gpui::{AsyncApp, Context, Window};
use openarc_core::agent::ui::UiControl;

use super::BrowserWindow;
use crate::{
    agent::{Known, press_known},
    session::SidebarRow,
    ui::{dialogs, popup_menu::MenuPanel},
};

thread_local! {
    /// The answer to the last `page-devtools` command, once it came.
    static DEVTOOLS_ANSWER: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

impl BrowserWindow {
    /// Starts reading the control file `OPENARC_SHELL_CONTROL` names, when it names one, for the life of the app: the
    /// window that starts it may close while others stay.
    pub(super) fn start_control(&mut self, cx: &mut Context<Self>) {
        let Some(path) = std::env::var_os("OPENARC_SHELL_CONTROL").map(PathBuf::from) else { return };
        let answers = path.with_extension("out");
        let _ = std::fs::write(&answers, "");
        log::info!("reading commands from {}", path.display());
        cx.spawn(async move |_, cx| {
            let mut done = 0usize;
            loop {
                // Short: a check sends hundreds of commands and waits for each answer.
                cx.background_executor().timer(Duration::from_millis(20)).await;
                let Ok(text) = std::fs::read_to_string(&path) else { continue };
                // Only whole lines: a command being written waits for its newline.
                let complete = text.rfind('\n').map_or("", |end| &text[..end]);
                let lines: Vec<String> = complete.lines().skip(done).map(str::to_owned).collect();
                for line in lines {
                    done += 1;
                    let answer = match Self::press_control(line.trim(), cx).await {
                        Some(answer) => answer,
                        None => cx.update(|cx| Self::dispatch_control(line.trim(), cx)),
                    };
                    let mut out = std::fs::read_to_string(&answers).unwrap_or_default();
                    let _ = writeln!(out, "{done} {answer}");
                    let _ = std::fs::write(&answers, out);
                }
            }
        })
        .detach();
    }

    /// Presses the control a `press-…` command and its like name, in place; `None` for every other command, and for a
    /// row the sidebar does not show now, which [`Self::control`] then acts on without a click.
    async fn press_control(line: &str, cx: &AsyncApp) -> Option<String> {
        let (command, argument) = line.split_once(' ').unwrap_or((line, ""));
        let known = match cx.update(|cx| Self::known_control(command, argument, cx))? {
            Ok(known) => known,
            Err(error) => return Some(format!("error: {error}")),
        };
        let is_early = |view: &Self, cx: &gpui::App| {
            view.permissions.open.as_ref().is_some_and(|open| !open.view.read(cx).takes_answer())
        };
        while command == "permission"
            && cx.update(|cx| Self::front_window(cx).is_some_and(|front| front.read(cx).is_ok_and(|v| is_early(v, cx))))
        {
            cx.background_executor().timer(Duration::from_millis(20)).await;
        }
        match press_known(cx, &known).await {
            Ok(true) => Some("ok".to_owned()),
            Ok(false) if ["press-tab", "press-folder", "press-space-header"].contains(&command) => {
                log::info!("{} is not in the sidebar: {command} acts without a click", known.name);
                None
            }
            Ok(false) => Some(format!("error: {} does not show", known.name)),
            Err(error) => Some(format!("error: {error}")),
        }
    }

    /// The control such a command names; `None` for a command that presses nothing.
    fn known_control(command: &str, argument: &str, cx: &mut gpui::App) -> Option<Result<Known, String>> {
        const PRESSES: [&str; 8] = [
            "press-tab",
            "press-folder",
            "press-space-header",
            "permission",
            "password",
            "page-note-press",
            "whats-new-press",
            "dialog-press",
        ];
        if !PRESSES.contains(&command) {
            return None;
        }
        if command == "dialog-press" {
            return Some(Self::dialog_control(argument, cx));
        }
        let front = Self::front_window(cx)?;
        let (ids, prompt) =
            front.update(cx, |view, _, _| (view.control_ids(command, argument), view.prompt_window(command))).ok()?;
        Some(ids.map(|ids| Known {
            handle: prompt.unwrap_or(front.into()),
            name: format!("{command} {argument}").trim_end().to_owned(),
            find: Box::new(move |controls| controls.iter().position(|control| ids.contains(&control.id))),
        }))
    }

    /// The window of the prompt a command answers, where a page covers the browser window and the prompt has its own.
    fn prompt_window(&self, command: &str) -> Option<gpui::AnyWindowHandle> {
        match command {
            "permission" => self.permissions.open.as_ref()?.popup.map(Into::into),
            "password" => self.password_prompt.as_ref()?.popup.map(Into::into),
            _ => None,
        }
    }

    /// The ids a command's control may have.
    fn control_ids(&self, command: &str, argument: &str) -> Result<Vec<String>, String> {
        let id = match command {
            "press-tab" => {
                let tabs = self.session.tabs();
                let tab = tabs.iter().find(|tab| tab.display_title().starts_with(argument));
                let id = tab.ok_or_else(|| format!("no tab {argument}"))?.id();
                // A pane of a Split View is a chip of the split's row.
                let mut ids = vec![format!("browser.sidebar.tab.{id}"), format!("browser.sidebar.split-member.{id}")];
                ids.push(self.top_tab_id(id));
                return Ok(ids);
            }
            "press-folder" => {
                let folder = self.folder_titled(argument).ok_or_else(|| format!("no folder {argument}"))?.0;
                return Ok(vec![
                    format!("browser.sidebar.folder.{folder}"),
                    format!("browser.top-tabs.folder.{folder}"),
                ]);
            }
            "press-space-header" => format!("browser.sidebar.space-header.{}", self.session.selected_space().id),
            "permission" if ["allow", "block"].contains(&argument) => format!("browser.site-permission.{argument}"),
            "permission" => return Err(format!("allow or block, not {argument}")),
            "password" => match argument.split_once(' ').unwrap_or((argument, "")) {
                ("save" | "not-now" | "never", "") => format!("browser.password.{argument}"),
                ("fill", "") => "browser.password.fill.0".to_owned(),
                ("fill", index) if index.parse::<usize>().is_ok() => format!("browser.password.fill.{index}"),
                _ => return Err(format!("save, not-now, never or fill, not {argument}")),
            },
            "page-note-press" => "browser.page-note.action".to_owned(),
            _ => "browser.sidebar.whats-new".to_owned(),
        };
        Ok(vec![id])
    }

    /// The control titled `label` of the open menu, else of the dialog or sheet shown last: one with just that
    /// title, else the only one whose title starts with it.
    fn dialog_control(label: &str, cx: &mut gpui::App) -> Result<Known, String> {
        let menu = cx.windows().into_iter().rev().find(|handle| handle.downcast::<MenuPanel>().is_some());
        let handle = menu.or_else(|| dialogs::shown_window(cx)).ok_or("no dialog shows")?;
        let wanted = label.to_owned();
        Ok(Known {
            handle,
            name: format!("{label:?}"),
            find: Box::new(move |controls| {
                let acts = |control: &UiControl| UiControl::is_interactive_role(&control.role);
                controls.iter().position(|control| acts(control) && control.name == wanted).or_else(|| {
                    let mut starts = (0..controls.len())
                        .filter(|index| acts(&controls[*index]) && controls[*index].name.starts_with(&wanted));
                    starts.next().filter(|_| starts.next().is_none())
                })
            }),
        })
    }

    /// The folder of the Space shown whose title starts so, and whether it is open.
    fn folder_titled(&self, title: &str) -> Option<(String, bool)> {
        self.session.selected_rows().pinned.into_iter().find_map(|row| match row {
            SidebarRow::Folder { id, title: folder, expanded, .. } if folder.starts_with(title) => Some((id, expanded)),
            _ => None,
        })
    }

    fn dispatch_control(line: &str, cx: &mut gpui::App) -> String {
        let (command, argument) = line.split_once(' ').unwrap_or((line, ""));
        match command {
            // Import resolves and reads its owner window. GPUI cannot read it inside its own update.
            // `import <browser> [home]`, then `import-result`: another browser's data, as the import brings it.
            "import" => {
                let (id, home) = argument.split_once(' ').map_or((argument, None), |(id, home)| (id, Some(home)));
                match crate::ui::settings::import::import_for_check(id, home, cx) {
                    Ok(()) => "ok".to_owned(),
                    Err(error) => format!("error: {error}"),
                }
            }
            "import-result" => crate::ui::settings::import::check_result().unwrap_or_else(|| "pending".to_owned()),
            // `import-sealed <home>`: a made-up Chrome profile with sealed passwords and cookies, then its import.
            #[cfg(not(target_os = "macos"))]
            "import-sealed" => match crate::ui::settings::import_fixture::import_sealed_for_check(argument, cx) {
                Ok(()) => "ok".to_owned(),
                Err(error) => format!("error: {error}"),
            },
            _ => Self::front_window(cx)
                .and_then(|front| front.update(cx, |view, window, cx| view.control(command, argument, window, cx)).ok())
                .unwrap_or_else(|| "error: the window is gone".to_owned()),
        }
    }

    fn control(&mut self, command: &str, argument: &str, window: &mut Window, cx: &mut Context<Self>) -> String {
        match command {
            "press-tab" => {
                let Some(tab) = self
                    .session
                    .tabs()
                    .iter()
                    .find(|tab| tab.display_title().starts_with(argument))
                    .map(|tab| tab.id().to_owned())
                else {
                    return format!("error: no tab {argument}");
                };
                // As a click on its row: the tab shown renames, any other shows.
                if self.session.shown_tab().is_some_and(|shown| shown.id() == tab) && !self.opens_new_tab() {
                    self.begin_rename(&tab, window, cx);
                } else {
                    self.select_tab(&tab, window, cx);
                }
                "ok".to_owned()
            }
            "press-folder" => {
                let Some((folder, expanded)) = self.folder_titled(argument) else {
                    return format!("error: no folder {argument}");
                };
                self.toggle_folder(&folder, expanded, cx);
                "ok".to_owned()
            }
            "press-space-header" => {
                let space = self.session.selected_space().id.clone();
                self.session.toggle_pinned_section(&space);
                self.schedule_save(cx);
                cx.notify();
                "ok".to_owned()
            }
            "extensions" => {
                self.refresh_extensions(cx);
                self.extensions
                    .iter()
                    .map(|extension| {
                        let pinned = self.pinned_extensions.iter().any(|pinned| pinned.id == extension.id);
                        format!("{} {} {}", extension.id, extension.name, pinned)
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            }
            #[cfg(all(debug_assertions, any(windows, target_os = "linux")))]
            "profile-smoke-extension" => {
                // `parity-check`, or a lane's `parity-check-2` (script/gpui_shell/checks.py).
                if !crate::session::runtime_suffix(crate::launch::args())
                    .is_some_and(|suffix| suffix.starts_with("parity-check"))
                    || self.is_incognito()
                    || !crate::profiles::registered("Profile 1")
                {
                    return "error: missing parity profile".to_owned();
                }
                let items = crate::profiles::directory("Profile 1")
                    .and_then(|path| self.engine.installed_extensions(&path))
                    .and_then(|list| serde_json::from_str::<Vec<serde_json::Value>>(&list).ok());
                match items {
                    None => "error: no registry",
                    Some(items) if items.iter().any(|item| item["name"] == "OpenArc Smoke Test") => "installed",
                    Some(_) => "absent",
                }
                .to_owned()
            }
            "extension-action" => (!self.is_incognito())
                .then(|| self.session.shown_page_profile())
                .and_then(|directory| crate::profiles::directory(&directory))
                .and_then(|profile| self.engine.run_extension_action(&profile, argument))
                .unwrap_or_else(|| "error: no answer".to_owned()),
            "open-extension" => {
                let handled = self.open_extension(argument, window, cx);
                if self.extension_popup.is_some() || self.side_panel_open() {
                    "ok".to_owned()
                } else if handled {
                    "handled".to_owned()
                } else {
                    "error: no popup or side panel".to_owned()
                }
            }
            "pin-extension" => {
                crate::extensions::set_pinned(argument, true);
                self.refresh_extensions(cx);
                "ok".to_owned()
            }
            // A tab's row in the sidebar, by the start of its title.
            "tab-anchor" => {
                let id = self
                    .session
                    .tabs()
                    .iter()
                    .find(|tab| tab.display_title().starts_with(argument))
                    .map(|tab| tab.id());
                let anchors = self.tooltips.anchors.borrow();
                match id.and_then(|id| {
                    let row = anchors.get(format!("browser.sidebar.tab.{id}").as_str());
                    row.or_else(|| anchors.get(self.top_tab_id(id).as_str())).copied()
                }) {
                    Some(bounds) => format!(
                        "{} {} {} {} {}",
                        f32::from(bounds.origin.x),
                        f32::from(bounds.origin.y),
                        f32::from(bounds.size.width),
                        f32::from(bounds.size.height),
                        window.scale_factor()
                    ),
                    None => format!("error: no row {argument}"),
                }
            }
            // The close button of a tab's row, by the start of its title: there while the pointer is on the row.
            "tab-close-anchor" => {
                let id = self
                    .session
                    .tabs()
                    .iter()
                    .find(|tab| tab.display_title().starts_with(argument))
                    .map(|tab| format!("browser.sidebar.close-tab.{}", tab.id()));
                match id.and_then(|id| self.tooltips.anchors.borrow().get(id.as_str()).copied()) {
                    Some(bounds) => format!(
                        "{} {} {} {} {}",
                        f32::from(bounds.origin.x),
                        f32::from(bounds.origin.y),
                        f32::from(bounds.size.width),
                        f32::from(bounds.size.height),
                        window.scale_factor()
                    ),
                    None => format!("error: no close button on {argument}"),
                }
            }
            // A suggestion's row of the open command bar by its index, in the browser window's own points: the bar's
            // pop-up window lies at its place over the page.
            "command-bar-row" => {
                let place = self.command_bar.as_ref().and_then(|open| {
                    let row = open.bar.read(cx).row_place(argument.parse().ok()?)?;
                    let offset = if open.popup.is_some() {
                        let (x, top, _) = self.command_bar_place(&open.bar, open.anchor, window, cx);
                        let margin = open.bar.read(cx).popup_margin();
                        gpui::point(x - margin.left, top - margin.top)
                    } else {
                        gpui::Point::default()
                    };
                    Some(gpui::Bounds::new(row.origin + offset, row.size))
                });
                match place {
                    Some(bounds) => format!(
                        "{} {} {} {} {}",
                        f32::from(bounds.origin.x),
                        f32::from(bounds.origin.y),
                        f32::from(bounds.size.width),
                        f32::from(bounds.size.height),
                        window.scale_factor()
                    ),
                    None => format!("error: no row {argument} in the command bar"),
                }
            }
            "anchors" => {
                let mut ids: Vec<String> = self.tooltips.anchors.borrow().keys().map(ToString::to_string).collect();
                ids.sort();
                ids.join(" ")
            }
            "anchor" => match self
                .tooltips
                .anchors
                .borrow()
                .get(argument)
                .copied()
                .or_else(|| self.chat_toggle_bounds(cx).filter(|_| argument == "browser.chat-panel.toggle"))
            {
                Some(bounds) => format!(
                    "{} {} {} {} {}",
                    f32::from(bounds.origin.x),
                    f32::from(bounds.origin.y),
                    f32::from(bounds.size.width),
                    f32::from(bounds.size.height),
                    window.scale_factor()
                ),
                None => format!("error: no {argument}"),
            },
            "hover" => {
                let position = if argument == "off" {
                    Some(gpui::point(gpui::px(-10.), gpui::px(-10.)))
                } else {
                    let anchors = self.tooltips.anchors.borrow();
                    anchors
                        .get(argument)
                        .or_else(|| anchors.iter().find(|(id, _)| id.starts_with(argument)).map(|(_, bounds)| bounds))
                        .map(|bounds| bounds.center())
                };
                let Some(position) = position else { return format!("error: no {argument}") };
                // The background test window never becomes key, so a mouse move alone cannot reveal its buttons.
                self.controlled_hover = (argument.starts_with("browser.sidebar.tab.")
                    && crate::ui::parity_display(cx).is_some())
                .then(|| argument.to_owned());
                cx.notify();
                // After this update of the window, as the system's event comes between updates.
                let handle = window.window_handle();
                cx.defer(move |cx| {
                    let event = gpui::MouseMoveEvent { position, pressed_button: None, modifiers: Default::default() };
                    handle
                        .update(cx, |_, window, cx| window.dispatch_event(gpui::PlatformInput::MouseMove(event), cx))
                        .ok();
                });
                "ok".to_owned()
            }
            "github-live-folder" => {
                let space = self.session.selected_space().id.clone();
                self.create_github_live_folder(&space, window, cx);
                "ok".to_owned()
            }
            "space-profile" => {
                let space = self.session.selected_space().id.clone();
                self.request_space_profile(&space, argument, window, cx);
                "ok".to_owned()
            }
            "open-in-split" => {
                let Some(tab) = self
                    .session
                    .tabs()
                    .iter()
                    .find(|tab| tab.display_title().starts_with(argument))
                    .map(|tab| tab.id().to_owned())
                else {
                    return format!("error: no tab {argument}");
                };
                let Some(shown) = self.session.shown_tab().map(|tab| tab.id().to_owned()) else {
                    return "error: no tab shown".to_owned();
                };
                if self.session.open_in_split(&tab, &shown).is_none() {
                    return "error: cannot split".to_owned();
                }
                self.show_current_tab(window, cx);
                self.schedule_save(cx);
                "ok".to_owned()
            }
            "action" => match cx.build_action(argument, None) {
                Ok(action) => {
                    log::debug!(
                        "control action {argument}: focused {:?}, available {}",
                        window.focused(cx),
                        window.is_action_available(action.as_ref(), cx)
                    );
                    window.dispatch_action(action, cx);
                    "ok".to_owned()
                }
                Err(error) => format!("error: {error}"),
            },
            // `app-icon <name>`: the app's icon (`standard`, `candy`, …), as a click on its row in Settings ▸ Appearance.
            "app-icon" => {
                if crate::ui::settings::choose_app_icon(argument, cx) {
                    "ok".to_owned()
                } else {
                    format!("error: no icon {argument:?}")
                }
            }
            "appearance" => {
                crate::platform::set_app_appearance(argument, cx);
                crate::ui::window::windows::redraw_all(cx);
                "ok".to_owned()
            }
            "passwords" => match crate::ui::settings::password_rows(cx) {
                Some(rows) if rows.is_empty() => "none".to_owned(),
                Some(rows) => rows.join("; "),
                None => "error: Settings ▸ Passwords is not open or has not listed its sign-ins yet".to_owned(),
            },
            "password-row" => {
                let (action, index) = argument.split_once(' ').unwrap_or((argument, ""));
                let rows = crate::ui::settings::password_rows(cx).unwrap_or_default();
                match index.trim().parse::<usize>() {
                    Ok(index) if index < rows.len() && matches!(action, "copy" | "edit") => {
                        let action = action.to_owned();
                        cx.defer(move |cx| {
                            crate::ui::settings::press_password_row(&action, index, cx);
                        });
                        "ok".to_owned()
                    }
                    _ => format!("error: no row {index:?} to {action} among {}", rows.len()),
                }
            }
            "clipboard" => crate::ui::settings::clipboard_text(cx).unwrap_or_default(),
            "set-check-clipboard" => {
                if crate::ui::settings::passwords::set_check_clipboard(argument) {
                    "ok".to_owned()
                } else {
                    "error: private clipboard disabled".to_owned()
                }
            }
            // `nav-click back|forward|reload`: a click with Command (Control off the Mac) on the header's button.
            "nav-click" => {
                match argument {
                    "back" => self.open_navigation_entry_in_new_tab(true, window, cx),
                    "forward" => self.open_navigation_entry_in_new_tab(false, window, cx),
                    "reload" => self.duplicate_shown_tab(&super::DuplicateTab, window, cx),
                    _ => return format!("error: no button {argument:?}"),
                }
                "ok".to_owned()
            }
            // `settings <pane>` opens Settings on a pane by its id (`max`); `settings-close` closes it.
            "settings" => {
                let title = argument.to_owned();
                cx.defer(move |cx| {
                    crate::ui::settings::open_named(&title, cx);
                });
                "ok".to_owned()
            }
            "settings-close" => {
                cx.defer(crate::ui::settings::close);
                "ok".to_owned()
            }
            // `max-features <name,…>`: the Max features Settings ▸ Max has on (`tidyTabs`, …; empty for none).
            "max-features" => {
                let names: Vec<&str> = argument.split(',').map(str::trim).filter(|name| !name.is_empty()).collect();
                crate::ui::settings::set_max_features(&names);
                cx.notify();
                "ok".to_owned()
            }
            // `pref-flag <key> <0|1>`: a switch as Settings would turn it (agent access, for one).
            "pref-flag" => match argument.rsplit_once(' ') {
                Some((key, value @ ("0" | "1"))) => {
                    crate::ui::settings::prefs::set_flag(key, value == "1");
                    // The window draws by it at once, as it does when Settings changes it.
                    cx.notify();
                    "ok".to_owned()
                }
                _ => "error: pref-flag <key> <0|1>".to_owned(),
            },
            // The installed sites' apps (Windows, Linux): `<identifier>\t<name>\t<launcher or ->` a line.
            #[cfg(not(target_os = "macos"))]
            "web-apps" => super::web_app_install::installed_apps()
                .iter()
                .map(|app| {
                    let launcher = openarc_native::web_app_launcher::path(&app.identifier, &app.name)
                        .filter(|path| path.exists())
                        .map_or_else(|| "-".to_owned(), |path| path.display().to_string());
                    format!("{}\t{}\t{launcher}", app.identifier, app.name)
                })
                .collect::<Vec<_>>()
                .join("\u{1f}"),
            #[cfg(not(target_os = "macos"))]
            "web-app-remove" => {
                if super::web_app_install::remove_installed(argument) {
                    "ok".to_owned()
                } else {
                    "error: no app".to_owned()
                }
            }
            "state" => self.control_state(window, cx),
            "gesture" => self.play_gesture(argument, window, cx),
            // `library <section>` opens the Library on a section by its key (`downloads`, `spaces`, …), as its button
            // in the Library does, and `library close` closes it, whichever window of the app has the keys.
            "library" => {
                if argument == "close" {
                    self.close_library(cx);
                    return "ok".to_owned();
                }
                let available = super::library::LibrarySection::available(self.is_spaceless());
                match available.iter().copied().find(|section| section.key() == argument) {
                    Some(section) => {
                        self.open_library(section, window, cx);
                        "ok".to_owned()
                    }
                    None => format!("error: no section {argument:?}"),
                }
            }
            // `new-space <title>` makes a Space and selects it, `select-space <title>` selects one (`#<n>` the nth,
            // from 0), and `delete-space <title>` deletes one with its tabs, without their menus and questions.
            "new-space" => match self.agent_new_space(argument, None, None, window, cx) {
                Some(_) => "ok".to_owned(),
                None => format!("error: no Space {argument:?}"),
            },
            "select-space" | "delete-space" => {
                let index = argument.strip_prefix('#').and_then(|index| index.parse::<usize>().ok());
                let space = match index {
                    Some(index) => self.session.spaces.get(index),
                    None => self.session.spaces.iter().find(|space| space.title == argument),
                };
                let Some(id) = space.map(|space| space.id.clone()) else {
                    return format!("error: no Space {argument:?}");
                };
                if command == "select-space" {
                    let previous = self.session.selected_space().id.clone();
                    self.session.select_space(&id);
                    self.space_selected(previous, window, cx);
                    cx.notify();
                    return "ok".to_owned();
                }
                let kind = openarc_core::sync::model::CoreTabArchiveGroupKind::Space;
                match self.delete_container_to_archive(kind, &id, false, window, cx) {
                    Some(_) => "ok".to_owned(),
                    None => format!("error: {argument:?} stays"),
                }
            }
            "trace" => self.trace_command(argument, cx),
            "gesture-record" => self.gesture_record_command(argument),
            // A click on the newest posted notification with this title, as the system reports one.
            "notification-click" => {
                if !crate::ui::site_notifications::titles().iter().any(|title| title == argument) {
                    return "none".to_owned();
                }
                // Once this window's update is over: an app's notification opens its page in the front window.
                let title = argument.to_owned();
                cx.defer(move |cx| {
                    crate::ui::site_notifications::click_titled(&title, cx);
                });
                "ok".to_owned()
            }
            // A launch after `argument`, the last version run, as an update to this build starts: the card's version.
            "whats-new-launch" => {
                crate::ui::whats_new::record_launch_after(argument);
                crate::ui::window::windows::redraw_all(cx);
                crate::ui::whats_new::hint().unwrap_or_else(|| "none".to_owned())
            }
            // The card's click: the release notes' address it opened.
            "update-action" => {
                crate::ui::updates::perform_toast_action(cx);
                "ok".to_owned()
            }
            "idle" => {
                crate::ui::updates::set_simulated_idle(argument == "on");
                "ok".to_owned()
            }
            // `save-failure <on|off>`: the session's saves fail, as on a full disk, until `off`; the window saves
            // at once either way, so `state` tells whether its session is stored.
            "save-failure" => {
                super::SAVES_REFUSED.store(argument == "on", std::sync::atomic::Ordering::Relaxed);
                self.save_now();
                cx.notify();
                if self.save_watch.failed() {
                    self.schedule_save_retry(cx);
                }
                "ok".to_owned()
            }
            "media" => if self.tab_media.active() { "playing" } else { "none" }.to_owned(),
            // The chat's Settings commands ("installAgent", "signIn", …), as its buttons run them.
            "chat" => {
                crate::ui::chat::command(argument, cx);
                "ok".to_owned()
            }
            // The task manager's names of this window's renderers: each renderer's process and its tabs' titles, as
            // `windows::renderer_tabs` gathers them for every window (which can't read this one while it updates). One
            // line, as the control file answers each command on one: renderers apart by "; ".
            "renderers" => {
                let mut tabs: std::collections::BTreeMap<u32, Vec<String>> = std::collections::BTreeMap::new();
                for (tab, live) in &self.pages {
                    if let Some(pid) = self.engine.renderer_process_id(live.page)
                        && let Some(title) = self.session.tab(tab).map(|tab| tab.display_title())
                    {
                        tabs.entry(pid).or_default().push(title);
                    }
                }
                tabs.into_iter()
                    .map(|(pid, mut titles)| {
                        titles.sort();
                        format!("{pid} {}", titles.join(", "))
                    })
                    .collect::<Vec<_>>()
                    .join("; ")
            }
            // A mini player's play or pause button, on the newest player.
            "mini-player-play-pause" => match self.mini_player_items().first().map(|item| item.tab_id.clone()) {
                Some(tab) => {
                    self.mini_player_action(&tab, super::mini_player::PlayerAction::PlayPause, window, cx);
                    "ok".to_owned()
                }
                None => "error: no mini player".to_owned(),
            },
            "page-watches" => crate::page_watches::load()
                .iter()
                .map(|watch| {
                    let frequency = crate::page_watches::Frequency::ALL
                        .iter()
                        .position(|frequency| *frequency == watch.frequency)
                        .unwrap_or_default();
                    format!("{}\t{}\t{frequency}\t{}", watch.url, watch.condition, watch.daily_minute)
                })
                .collect::<Vec<_>>()
                .join("; "),
            "page-watch-check" => {
                let watches = crate::page_watches::load();
                cx.spawn(async move |_, cx| {
                    for watch in watches {
                        let mut stale = watch.clone();
                        stale.last_text = Some("An earlier version of the page.".to_owned());
                        crate::page_watches::save(stale.clone());
                        let checked = stale.clone();
                        let message =
                            cx.background_executor().spawn(async move { crate::page_watches::check(&checked) }).await;
                        if let Some(message) = message {
                            cx.update(|cx| super::page_extras::notify_watch(&stale, &message, cx));
                        }
                    }
                })
                .detach();
                "ok".to_owned()
            }
            "devtools-frame" => self.docked_devtools_frame(window),
            "over-pages" => {
                let mut answer = window.scale_factor().to_string();
                for part in crate::platform::over_pages::parts(window) {
                    let bounds = part.bounds;
                    let _ = write!(
                        answer,
                        "; {} {} {} {} {}",
                        f32::from(bounds.origin.x),
                        f32::from(bounds.origin.y),
                        f32::from(bounds.size.width),
                        f32::from(bounds.size.height),
                        f32::from(part.radius)
                    );
                    if part.border > gpui::Pixels::ZERO {
                        let _ = write!(answer, " {}", f32::from(part.border));
                    }
                }
                answer
            }
            "chat-preview" => {
                if self.preview_chat_for_check(argument != "off", window, cx) {
                    "ok".to_owned()
                } else {
                    "error: no chat in this window".to_owned()
                }
            }
            "site-settings" => {
                let url = self.session.shown_tab().map(|tab| tab.url().to_owned()).unwrap_or_default();
                super::site_controls::site_setting_rows(self, &url)
                    .iter()
                    .map(|(kind, value)| format!("{} {value:?}", kind.name()).to_lowercase())
                    .collect::<Vec<_>>()
                    .join("; ")
            }
            "site-setting" => {
                use openarc_core::site_controls::{SiteSettingKind, SiteSettingValue};
                let (kind, value) = argument.split_once(' ').unwrap_or((argument, ""));
                let kind = SiteSettingKind::ALL.into_iter().find(|known| known.name().eq_ignore_ascii_case(kind));
                let value = match value {
                    "allow" => Some(SiteSettingValue::Allow),
                    "block" => Some(SiteSettingValue::Block),
                    "ask" => Some(SiteSettingValue::Ask),
                    _ => None,
                };
                match (kind, value) {
                    (Some(kind), Some(value)) => {
                        let url = self.session.shown_tab().map(|tab| tab.url().to_owned()).unwrap_or_default();
                        super::site_controls::set_site_setting(self, kind, value, &url);
                        "ok".to_owned()
                    }
                    _ => format!("error: no setting {argument:?}"),
                }
            }
            "windows" => self.describe_windows(window, cx),
            "boosts" => self.control_boosts(),
            "edit-boost" => {
                self.edit_current_site_boost(&super::EditBoost, window, cx);
                "ok".to_owned()
            }
            "new-boost" => {
                self.new_current_site_boost(window, cx);
                "ok".to_owned()
            }
            "type-boost-code" => {
                if self.type_boost_code(&argument.replace("\\n", "\n"), cx) {
                    "ok".to_owned()
                } else {
                    "error: no code panel".to_owned()
                }
            }
            // Shuffle in the open Boost editor's title menu.
            "boost-shuffle" => {
                if self.shuffle_open_boost(cx) {
                    "ok".to_owned()
                } else {
                    "error: no Boost editor".to_owned()
                }
            }
            "boost-css" => {
                let Some(target) = self.boost_editor_target() else { return "error: no Boost editor".to_owned() };
                let css = argument.to_owned();
                self.boost_code_from_control(&target, css, cx);
                "ok".to_owned()
            }
            // A press on the capture card's Send To row: `library`, `copy`, `save`, `retake` or `easel`; with
            // `write <path>` its picture goes to the file instead.
            "capture-card" => self.control_capture_card(argument, window, cx),
            "capture-outline" => {
                let parts: Vec<f64> = argument.split_whitespace().filter_map(|part| part.parse().ok()).collect();
                let [x, y, width, height] = parts[..] else { return "error: four fractions".to_owned() };
                if !self.area_capture.overlay_open() {
                    return "error: no capture overlay shows".to_owned();
                }
                self.capture_outlined_part([x, y, width, height], window, cx);
                "ok".to_owned()
            }
            "window-picture" => match window.render_to_image().map(crate::ui::rgba_picture) {
                Ok(Some(image)) => match image.save(argument) {
                    Ok(()) => "ok".to_owned(),
                    Err(error) => format!("error: {error}"),
                },
                Ok(None) => "error: the picture has no size".to_owned(),
                Err(error) => format!("error: {error:#}"),
            },
            "easel-picture" => {
                let editor =
                    self.session.shown_tab().map(|tab| tab.id().to_owned()).and_then(|tab| self.easel_editor(&tab));
                let Some(editor) = editor else { return "error: no Easel shows".to_owned() };
                let png = editor.update(cx, |editor, cx| editor.picture_png(window, cx));
                match png.map(|png| std::fs::write(argument, png)) {
                    Some(Ok(())) => "ok".to_owned(),
                    Some(Err(error)) => format!("error: {error}"),
                    None => "error: the Easel was not drawn".to_owned(),
                }
            }
            // Export as Web Page… of the shown Easel into the folder `argument`, and Export All Easels… into the ZIP
            // `argument`, without their save panels.
            "easel-export" | "easel-export-all" => {
                if self.is_spaceless() {
                    return "error: no Easels folder".to_owned();
                }
                let Some(directory) = crate::easels::directory() else { return "error: no Easels folder".to_owned() };
                let directory = directory.to_string_lossy().into_owned();
                let fonts = crate::ui::easel_export::font_paths();
                let result = if command == "easel-export" {
                    let tab = self.session.shown_tab().map(|tab| tab.url().to_owned());
                    let Some(id) = tab.as_deref().and_then(crate::easels::easel_id) else {
                        return "error: no Easel shows".to_owned();
                    };
                    openarc_core::easels::export::easel_export_page(
                        directory,
                        id,
                        argument.to_owned(),
                        fonts,
                        crate::ui::easel_export::strings(1),
                    )
                    .map(|()| 1)
                } else {
                    let ids: Vec<String> =
                        self.easels.borrow_mut().all_documents().into_iter().map(|document| document.id).collect();
                    let count = ids.len();
                    openarc_core::easels::export::easel_export_all(
                        directory,
                        ids,
                        argument.to_owned(),
                        fonts,
                        crate::ui::easel_export::strings(count),
                    )
                };
                match result {
                    Ok(count) => format!("ok {count}"),
                    Err(error) => format!("error: {error}"),
                }
            }
            // A picture's text description in the shown Easel: `<object id> <text>`, as Add Text Description… saves it.
            "easel-describe" => {
                let (id, text) = argument.split_once(' ').unwrap_or((argument, ""));
                let editor =
                    self.session.shown_tab().map(|tab| tab.id().to_owned()).and_then(|tab| self.easel_editor(&tab));
                let Some(editor) = editor else { return "error: no Easel shows".to_owned() };
                editor.update(cx, |editor, cx| editor.describe(id, text, cx))
            }
            "engine" => {
                use crate::engine::switching::{self, EngineKind};
                let Some(kind) = EngineKind::from_key(argument) else {
                    return format!("error: chrome, webkit or ladybird, not {argument}");
                };
                let Some(engines) = crate::engine::engines() else { return "error: no engines".to_owned() };
                if !crate::ui::window::windows::can_switch_engine(kind, cx) {
                    return "error: engine does not support the open profiles".to_owned();
                }
                switching::set_preferred_engine(kind);
                let target = switching::preferred_engine(&switching::EnginePrefs::read(), engines.available());
                let live = switching::runs_live(engines.launch_kind(), target, engines.available());
                // Every window moves its tabs, this one too: after this update.
                cx.defer(|cx| {
                    crate::engine::apply_preferred_engine(cx);
                });
                format!("{} {}", if live { "live" } else { "relaunch" }, target.key())
            }
            // The check needs stable identities across relaunch. Page titles may change or be duplicated.
            "engine-session" => {
                let Some(engines) = crate::engine::engines() else { return "error: no engines".to_owned() };
                let tabs: Vec<_> = self
                    .session
                    .tabs()
                    .iter()
                    .map(|tab| {
                        let page = self.pages.get(tab.id()).map(|live| engines.kind_of(live.page).key());
                        serde_json::json!({
                            "id": tab.id(), "space": tab.space_id(), "url": tab.url(),
                            "placement": format!("{:?}", tab.record.placement),
                            "folder": tab.record.pinned_folder_id, "rank": tab.record.pinned_sibling_rank,
                            "engine": page,
                        })
                    })
                    .collect();
                serde_json::json!({
                    "active": engines.active().key(),
                    "space": self.session.selected_space().id,
                    "selected": self.session.shown_tab().map(|tab| tab.id()),
                    "tabs": tabs,
                })
                .to_string()
            }
            "engines" => {
                let Some(engines) = crate::engine::engines() else { return "error: no engines".to_owned() };
                let mut parts = vec![format!("active={}", engines.active().key())];
                for tab in self.session.tabs() {
                    if let Some(live) = self.pages.get(tab.id()) {
                        parts.push(format!("{}={}", tab.display_title(), engines.kind_of(live.page).key()));
                    }
                }
                parts.join("; ")
            }
            "page-devtools" => {
                let Some(page) = self.shown_page_id() else { return "error: no page".to_owned() };
                let (method, params) = argument.split_once(' ').unwrap_or((argument, "{}"));
                DEVTOOLS_ANSWER.with(|answer| *answer.borrow_mut() = None);
                self.engine.devtools(
                    page,
                    method,
                    params,
                    Box::new(|value| {
                        let value = value.unwrap_or_else(|| "none".to_owned());
                        DEVTOOLS_ANSWER.with(|answer| *answer.borrow_mut() = Some(value));
                    }),
                );
                "ok".to_owned()
            }
            "page-devtools-answer" => DEVTOOLS_ANSWER
                .with(|answer| answer.borrow().clone())
                .map_or_else(|| "pending".to_owned(), |value| value.chars().take(400).collect()),
            "small-window-hot-key" => {
                if openarc_native::small_window_hot_key_registered() { "held" } else { "none" }.to_owned()
            }
            "zoom-level" => match self.shown_page_id() {
                Some(page) => format!("{:.3}", self.engine.zoom_level(page)),
                None => "error: no page".to_owned(),
            },
            "certificates" => match self.shown_page_id() {
                Some(page) => self.engine.certificate_chain(page).len().to_string(),
                None => "error: no page".to_owned(),
            },
            // A press on a key of the newest Picture in Picture window's controls: `<command> [value]`.
            "pip-press" => {
                let mut parts = argument.split_whitespace();
                let command = parts.next().unwrap_or_default().to_owned();
                let value = parts.next().and_then(|value| value.parse().ok());
                cx.defer(move |cx| {
                    crate::ui::pip::press(&command, value, cx);
                });
                "ok".to_owned()
            }
            "pip-frame" => crate::ui::pip::newest_frame(cx)
                .map_or_else(|| "none".to_owned(), |(x, y, w, h)| format!("{x:.0} {y:.0} {w:.0} {h:.0}")),
            "pip-move" => {
                let mut parts = argument.split_whitespace().map(|part| part.parse::<f64>().unwrap_or(0.));
                let (dx, dy) = (parts.next().unwrap_or(0.), parts.next().unwrap_or(0.));
                cx.defer(move |cx| {
                    crate::ui::pip::move_newest(dx, dy, cx);
                });
                "ok".to_owned()
            }
            "picture-in-picture" => match self.session.shown_tab() {
                Some(tab) if self.tab_media.in_picture_in_picture(tab.id()) => "yes".to_owned(),
                Some(_) => "no".to_owned(),
                None => "error: no tab".to_owned(),
            },
            "download-click" | "download-hover" => {
                let path = self
                    .downloads
                    .iter()
                    .find(|download| {
                        download.state == crate::engine::DownloadState::Complete
                            && download.file_name == argument
                            && !download.path.is_empty()
                    })
                    .map(|download| PathBuf::from(&download.path))
                    .unwrap_or_else(|| crate::ui::downloads::folder().0.join(argument));
                if !path.exists() {
                    return format!("error: no download {argument}");
                }
                let library = self.library_viewer_files();
                let files =
                    if library.iter().any(|file| file.path == path) { library } else { self.tray_viewer_files() };
                if command == "download-hover" {
                    self.hover_download(&path, &files, true);
                    return self.space_preview_state();
                }
                // As a click on its row.
                self.open_download(&path, &files, window, cx);
                if self.file_viewer_state(cx) == "none" { "system".to_owned() } else { "viewer".to_owned() }
            }
            "download-unhover" => {
                let shown = self.space_preview_state();
                if shown != "none" {
                    self.hover_download(&PathBuf::from(shown), &[], false);
                }
                self.space_preview_state()
            }
            "file-viewer" => self.file_viewer_state(cx),
            "file-viewer-step" => {
                let offset = argument.parse::<isize>().unwrap_or(1);
                self.step_file_viewer(offset, cx);
                self.file_viewer_state(cx)
            }
            "file-viewer-close" => {
                self.close_file_viewer(cx);
                "ok".to_owned()
            }
            "space-preview" => self.space_preview_state(),
            _ => format!("error: unknown command {command}"),
        }
    }

    /// What the window shows, as JSON.
    fn control_state(&self, window: &Window, cx: &Context<Self>) -> String {
        let text = |value: &str| {
            let mut quoted = String::from("\"");
            for character in value.chars() {
                match character {
                    '"' => quoted.push_str("\\\""),
                    '\\' => quoted.push_str("\\\\"),
                    character if character < ' ' => {
                        let _ = write!(quoted, "\\u{:04x}", character as u32);
                    }
                    character => quoted.push(character),
                }
            }
            quoted.push('"');
            quoted
        };
        let titles = |ids: &[String]| {
            let names: Vec<String> =
                ids.iter().filter_map(|id| self.session.tab(id)).map(|tab| text(&tab.display_title())).collect();
            format!("[{}]", names.join(","))
        };
        let rows = self.session.selected_rows();
        let pinned: Vec<String> = rows
            .pinned
            .iter()
            .map(|row| match row {
                crate::session::SidebarRow::Tab { id, .. } => {
                    text(&self.session.tab(id).map(|tab| tab.display_title()).unwrap_or_default())
                }
                crate::session::SidebarRow::Folder { title, expanded, .. } => {
                    text(&format!("{title} ({})", if *expanded { "open" } else { "closed" }))
                }
            })
            .collect();
        let shown = self.session.shown_tab();
        let space = self.session.selected_space();
        let optional = |value: Option<String>| value.as_deref().map_or("null".to_owned(), text);
        let downloads: Vec<String> = self
            .downloads
            .iter()
            .map(|download| text(&format!("{} {:?} {}", download.file_name, download.state, download.path)))
            .collect();
        let extras = format!(
            ",\"permission\":{},\"password\":{},\"find_matches\":{},\"download_items\":[{}],\"extension_popup\":{},\"extension_popup_escaped\":{},\
             \"mini_players\":[{}],\"page_fullscreen\":{},\"handed_over\":{}",
            optional(self.permissions.open.as_ref().map(|open| open.view.read(cx).describe())),
            optional(self.password_prompt.as_ref().map(|open| open.view.read(cx).describe())),
            self.find_bar
                .as_ref()
                .and_then(|(bar, ..)| bar.read(cx).match_count())
                .map_or("null".to_owned(), |count| count.to_string()),
            downloads.join(","),
            self.extension_popup.is_some(),
            self.extension_popup_escaped,
            self.mini_player_items()
                .iter()
                .map(|item| text(&format!("{} {}", item.title, if item.playing { "playing" } else { "paused" })))
                .collect::<Vec<_>>()
                .join(","),
            self.is_page_fullscreen(),
            optional(crate::app_links::last_handed_over()),
        );
        #[cfg(not(target_os = "macos"))]
        let menu = crate::ui::popup_menu::shown();
        #[cfg(target_os = "macos")]
        let menu: Option<Vec<String>> = None;
        let extras = format!(
            "{extras},\"menu\":{},\"dialog\":{},\"switcher\":{},\"side_panel\":{},\"link_status\":{},\
             \"capture_card\":{},\"capture_overlay\":{},\"pip_controls\":[{}]",
            menu.map_or("null".to_owned(), |titles| format!(
                "[{}]",
                titles.iter().map(|title| text(title)).collect::<Vec<_>>().join(",")
            )),
            optional(crate::ui::dialogs::shown_title()),
            self.tab_switcher.as_ref().is_some_and(|switcher| switcher.visible),
            self.side_panel_open(),
            optional(self.link_status_text()),
            self.area_capture.card_open(),
            self.area_capture.overlay_open(),
            crate::ui::pip::describe(cx).iter().map(|row| text(row)).collect::<Vec<_>>().join(","),
        );
        let extras = format!("{extras},\"page_note\":{}", optional(self.page_note_text()));
        let (chat_presentation, chat_width) = self.chat_presentation();
        let extras = format!("{extras},\"chat_presentation\":\"{chat_presentation}\",\"chat_width\":{chat_width}");
        let extras = format!("{extras},\"tooltips\":{}", crate::ui::tooltip::on_screen());
        let extras = format!("{extras},\"session_unsaved\":{}", self.save_watch.failed());
        let extras = format!(
            "{extras},\"chat_shown\":{},\"chat\":{},\"chat_field\":{},\"chat_pages\":{}",
            self.chat_shown(),
            crate::chat::describe(self.chat_panel_chat(), cx),
            optional(self.chat_field_text(cx)),
            self.chat_page_count(cx),
        );
        // Max: the model in use and whether it answers, the shown Space's Today headings, and the last summary.
        let space_id = &space.id;
        let groups: Vec<String> = self
            .session
            .today_groups()
            .iter()
            .filter(|group| group.space_id == *space_id && group.is_folder != Some(true))
            .map(|group| text(&group.title))
            .collect();
        let extras = format!(
            "{extras},\"max\":{{\"provider\":{},\"available\":{},\"model\":{},\"groups\":[{}],\"summary\":{}}}",
            text(if crate::intelligence::provider() == crate::intelligence::Provider::ChatGPT {
                "chatgpt"
            } else {
                "apple"
            }),
            crate::intelligence::is_available(),
            optional(crate::intelligence::chosen_model()),
            groups.join(","),
            optional(crate::intelligence::last_summary()),
        );
        // How many tabs of the window have their Developer Tools docked beside the page.
        let extras = format!("{extras},\"devtools_docked\":{}", self.docked_devtools_count());
        // The sites' notifications the app posted as the system's own and that are still up.
        let extras = format!(
            "{extras},\"notifications\":[{}]",
            crate::ui::site_notifications::titles().iter().map(|title| text(title)).collect::<Vec<_>>().join(",")
        );
        let extras = format!("{extras},\"web_app_installable\":{}", self.can_install_site());
        // An incognito window's state names it.
        let extras = format!("{extras},\"incognito\":{}", self.windows.incognito);
        // The version the "See what's new" card offers.
        let extras = format!("{extras},\"whats_new\":{}", optional(crate::ui::whats_new::hint()));
        // What a person's pointer changes: the bars shown, the site control center, and the element with a tooltip the
        // pointer rests on (none once it has left).
        let extras = format!(
            "{extras},\"toolbar\":{},\"bookmarks_bar\":{},\"site_controls\":{},\"hovered\":{}",
            self.shows_site_toolbar(),
            self.shows_bookmarks_bar(),
            self.site_controls.is_open(),
            optional(self.tooltips.hovered()),
        );
        // The agent's pill while an agent acts in the window: who it names.
        let extras = format!(
            "{extras},\"agent\":{}",
            optional(
                crate::agent::presence(cx.entity_id(), cx)
                    .filter(|presence| presence.opacity.target() > 0.)
                    .map(|presence| presence.label)
            )
        );
        let heading = format!("{}/heading:{}:0", self.session.selected_space().id, crate::session::AGENTS_HEADING);
        let extras = format!("{extras},\"agents_heading\":{}", self.row_places.contains_key(&heading));
        let extras = format!("{extras},\"renaming\":{}", optional(self.renaming_row()));
        let draft = self.space_draft.as_ref().map(|draft| draft.name.read(cx).text().to_owned());
        let extras = format!("{extras},\"space_draft\":{}", optional(draft));
        let extras = format!("{extras},\"top_tabs\":{}", self.tabs_look().map_or("null".into(), |l| text(l.value())));
        let extras = format!("{extras}{}", self.gesture_state(window));
        format!(
            "{{\"space\":{},\"shown\":{},\"url\":{},\"sidebar\":{},\"pinned_collapsed\":{},\"command_bar\":{},\"find_bar\":{},\"favorites\":{},\"pinned\":[{}],\"tabs\":{},\"downloads\":{},\"theme\":{},\"library\":{}{extras}}}",
            text(&space.title),
            text(&shown.map(|tab| tab.display_title()).unwrap_or_default()),
            text(shown.map_or("", |tab| tab.url())),
            self.sidebar_shows(),
            space.is_pinned_section_collapsed,
            self.command_bar.is_some(),
            self.find_bar.is_some(),
            titles(&self.session.favorites()),
            pinned.join(","),
            titles(&rows.temporary),
            self.downloads.len(),
            space.color_name.as_deref().map_or("null".to_owned(), text),
            self.library.section.map_or("null".to_owned(), |section| text(section.title())),
        )
    }
}
