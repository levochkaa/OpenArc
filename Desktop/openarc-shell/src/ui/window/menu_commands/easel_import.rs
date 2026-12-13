//! File ▸ Import Easel… and Settings' exported Easels row, as the Mac app's `BrowserEaselImportPanel`: a folder or
//! ZIP of Easels saved as web pages (`easel.json` with its pictures) becomes Easels pinned in the current Space. The
//! Rust core reads the export.

use gpui::{Context, Window};
use openarc_core::import::arc::easels::{CoreEaselImportError, CoreImportedEasel};

use super::super::BrowserWindow;
use crate::{easels, ui::settings::strings::t};

gpui::actions!(openarc, [ImportEasel]);

impl BrowserWindow {
    /// Import Easel…: an export chosen in a sheet; what came of it in an alert over the window.
    pub(crate) fn import_easel(&mut self, _: &ImportEasel, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_spaceless() {
            return;
        }
        #[cfg(target_os = "macos")]
        let choice = {
            let Some(view) = crate::platform::native_view(window) else { return };
            let (prompt, message) = (t("browser.settings.import"), t("browser.easel_import.choose"));
            let panel = openarc_native::commands::OpenPanel {
                files: Some(&["zip"]),
                multiple: false,
                prompt: &prompt,
                message: &message,
            };
            let (sender, receiver) = async_channel::bounded(1);
            // SAFETY: the window's own view, on the main thread.
            unsafe {
                openarc_native::commands::open_panel_sheet(view, &panel, move |paths| {
                    sender.try_send(paths.and_then(|paths| paths.into_iter().next())).ok();
                });
            }
            async move { receiver.recv().await.ok().flatten() }
        };
        #[cfg(not(target_os = "macos"))]
        let choice = {
            let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: None,
            });
            async move {
                let path = paths.await.ok()?.ok()??.into_iter().next()?;
                // System pickers that cannot mix files and folders take the export's manifest or its ZIP.
                let export = if path.file_name()? == "easel.json" { path.parent()? } else { path.as_path() };
                Some(export.to_string_lossy().into_owned())
            }
        };
        let background = cx.background_executor().clone();
        cx.spawn_in(window, async move |this, cx| {
            let Some(path) = choice.await else { return };
            let found = background
                .spawn(async move { openarc_core::import::arc::import_arc_easels(path, easels::now()) })
                .await;
            let message = match found {
                Ok(imported) => {
                    let Ok(message) =
                        this.update_in(cx, |this, window, cx| this.add_imported_easels(imported, window, cx))
                    else {
                        return;
                    };
                    message
                }
                Err(CoreEaselImportError::Missing) => t("browser.easel_import.missing"),
                Err(CoreEaselImportError::Unreadable) => t("browser.easel_import.unreadable"),
            };
            let title = t("browser.settings.import_easels");
            #[cfg(target_os = "macos")]
            this.update_in(cx, |_, window, _| {
                if let Some(view) = crate::platform::native_view(window) {
                    // SAFETY: this window still owns its view.
                    unsafe { openarc_native::commands::alert_sheet(view, &title, &message) };
                }
            })
            .ok();
            #[cfg(not(target_os = "macos"))]
            crate::ui::dialogs::alert(cx, &title, &message, &[]).await;
        })
        .detach();
    }

    /// Each Easel's pictures and document into the store, and a pinned tab for it at the end of the current Space's
    /// pinned rows, named for it; says how many came.
    pub(crate) fn add_imported_easels(
        &mut self,
        imported: Vec<CoreImportedEasel>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> String {
        let count = imported.len();
        for easel in imported {
            {
                let mut store = self.easels.borrow_mut();
                for file in easel.files {
                    store.write_image(file.data.0, &file.file_name, &easel.document.id);
                }
                store.save(&easel.document);
            }
            let tab = self.session.open_pinned_tab_last(&easels::url(&easel.document.id));
            self.session.set_user_title_now(&tab, &easel.title);
        }
        self.show_current_tab(window, cx);
        self.schedule_save(cx);
        cx.notify();
        if count == 1 {
            t("browser.easel_import.one")
        } else {
            t("browser.easel_import.result").replace("%d", &count.to_string())
        }
    }
}
