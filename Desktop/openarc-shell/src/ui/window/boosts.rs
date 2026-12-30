//! Boosts in the window, as the Mac app's `BrowserChromeModel+Boosts` and `BrowserBoostEditorPanelController`: pages
//! run their site's Boosts as each document starts (the engine's document scripts), an edit restyles the site's open
//! pages in place and a change of its JavaScript reloads them; Edit Boost opens the editor on the window's trailing
//! edge on the shown page's first Boost, or a new one, and New Boost on one more, with the code panel beside it; Zap
//! lets the person click elements of the page to hide them; and the Library lists every Boost with its switch. A
//! site may keep several Boosts: each is known by its identity (`BoostTarget`), not its site.

use std::{cell::RefCell, rc::Rc};

use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, MouseButton, Pixels, Role, SharedString, Subscription, Window,
    WindowHandle, div, prelude::*, px,
};
use openarc_core::boosts::{CoreBoost, CoreBoostRefresh};

use super::BrowserWindow;
use crate::ui::settings::ts;
use crate::{
    boosts::{self, BoostStore, BoostTarget, ZapSession},
    engine::{PageEngine, PageId},
    ui::{
        boost_editor::{self, BoostCode, BoostCodeEvent, BoostEditor, BoostEditorEvent},
        theme::Theme,
    },
};

/// The Boost editor while it shows, with its code panel.
struct OpenEditor {
    target: BoostTarget,
    view: Entity<BoostEditor>,
    handle: WindowHandle<BoostEditor>,
    code: Option<(WindowHandle<BoostCode>, Entity<BoostCode>)>,
    /// Where the editor's panel is, in global points: its windows move after the update that places them.
    bounds: gpui::Bounds<Pixels>,
    _subscriptions: Vec<Subscription>,
}

/// The keys pressed in one of the editor's windows that it does not take itself go on to the window it floats
/// beside, as a panel's key equivalents go on to the main window: the code keeps its copy, undo and tabs, and ⌘L, ⌘T
/// or a Space's keys work on the browser window.
fn forward_keys(from: gpui::AnyWindowHandle, to: gpui::AnyWindowHandle, cx: &mut App) -> Subscription {
    cx.intercept_keystrokes(move |event, window, cx| {
        if window.window_handle() != from {
            return;
        }
        let (bindings, _) =
            cx.key_bindings().borrow().bindings_for_input(std::slice::from_ref(&event.keystroke), &event.context_stack);
        if bindings.is_empty() || bindings.iter().any(|binding| window.is_action_available(binding.action(), cx)) {
            return;
        }
        let Some(action) = bindings.iter().find_map(|binding| {
            let action = binding.action();
            to.update(cx, |_, browser, cx| browser.is_action_available(action, cx))
                .unwrap_or(false)
                .then(|| action.boxed_clone())
        }) else {
            return;
        };
        cx.stop_propagation();
        cx.defer(move |cx| {
            let Ok(focused) = to.update(cx, |_, browser, cx| {
                let focused = browser.focused(cx);
                browser.dispatch_action(action, cx);
                focused
            }) else {
                return;
            };
            // What the command moved the keyboard to in the window (the command bar ⌘L opens there) takes the keys,
            // as the command bar's own window does in the Mac app. The action runs deferred, so this looks after it.
            cx.defer(move |cx| {
                to.update(cx, |_, browser, cx| {
                    if browser.focused(cx) != focused {
                        browser.activate_window();
                    }
                })
                .ok();
            });
        });
    })
}

/// The window's Boost editor and zapping.
#[derive(Default)]
pub(crate) struct BoostsState {
    /// The window the editor floats beside, which takes the keys back as it goes.
    parent: Option<gpui::AnyWindowHandle>,
    editor: Option<OpenEditor>,
    zap: Option<ZapSession>,
    next_zap: u64,
}

/// A window Boosts are edited from: the browser window's tabs, an installed site's pages (as the Mac app's web-app
/// windows open the same editor). The editor floats on the window's trailing edge with its code panel beside it.
pub(crate) trait BoostsHost: Sized + 'static {
    fn boosts_state(&mut self) -> &mut BoostsState;
    fn boosts_state_ref(&self) -> &BoostsState;
    fn boosts_store(&self) -> Rc<RefCell<BoostStore>>;
    fn boosts_engine(&self) -> Rc<dyn PageEngine>;
    /// The shown page: what tells it apart in the window, its engine page and its address.
    fn boost_shown(&self) -> Option<(String, PageId, String)>;
    /// The engine page of `tab`, while the window has it.
    fn boost_page(&self, tab: &str) -> Option<PageId>;
    /// The window's live pages and their addresses.
    fn boost_pages(&self) -> (Vec<PageId>, Vec<String>);
    /// Says something at the window's corner, as how zapping works when it starts; a window without that note says
    /// nothing.
    fn boost_note(&mut self, text: String, cx: &mut Context<Self>) {
        let _ = (text, cx);
    }

    /// Whether the window publishes Boost links: the browser window does, an installed site's does not.
    fn boost_can_share(&self) -> bool {
        false
    }

    /// Share Boost…: publishes the Boost's link; nothing in a window that cannot.
    fn share_boost(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let _ = (id, window, cx);
    }

    fn apply_boost_refreshes(&self, pages: &[crate::engine::PageId], refreshes: Vec<CoreBoostRefresh>) {
        for (page, refresh) in pages.iter().zip(refreshes) {
            match refresh {
                CoreBoostRefresh::None => {}
                CoreBoostRefresh::Restyle { script } => self.boosts_engine().evaluate(*page, &script, Box::new(|_| {})),
                CoreBoostRefresh::Reload => {
                    self.boosts_engine().evaluate(*page, "location.reload(); undefined", Box::new(|_| {}));
                }
            }
        }
    }

    fn boost_store_changed(&mut self, cx: &mut Context<Self>) {
        if let Some(editor) = &self.boosts_state_ref().editor {
            editor.view.update(cx, |_, cx| cx.notify());
        }
        cx.notify();
    }

    /// The host whose Boost the shown page edits; none for pages that are not websites.
    fn current_boost_host(&self) -> Option<String> {
        let (_, _, url) = self.boost_shown()?;
        self.boosts_store().borrow().editable_host(&url)
    }

    /// The shown page's site, or a domain above it, has a Boost: the menu offers Edit Boost.
    fn current_site_has_boost(&self) -> bool {
        self.boost_shown().is_some_and(|(_, _, url)| !self.boosts_store().borrow().matching(&url).is_empty())
    }

    /// The Boost Edit Boost and the page tools work on: the shown page's first, or a new one for its site.
    fn current_site_boost_target(&self) -> Option<BoostTarget> {
        let (_, _, url) = self.boost_shown()?;
        self.boosts_store().borrow().page_target(&url)
    }

    /// Changes a Boost and brings the open pages along: a changed stylesheet is replaced in place, changed
    /// JavaScript reloads the page.
    fn set_boost(&mut self, target: &BoostTarget, boost: Option<CoreBoost>, cx: &mut Context<Self>) {
        let (pages, urls) = self.boost_pages();
        let refreshes = self.boosts_store().borrow_mut().restore(target, boost, &urls);
        self.apply_boost_refreshes(&pages, refreshes);
        self.boost_store_changed(cx);
    }

    fn update_boost(&mut self, target: &BoostTarget, cx: &mut Context<Self>, change: impl FnOnce(&mut CoreBoost)) {
        let (pages, urls) = self.boost_pages();
        let refreshes = self.boosts_store().borrow_mut().update(target, &urls, change);
        self.apply_boost_refreshes(&pages, refreshes);
        self.boost_store_changed(cx);
    }

    fn remove_boost(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.boosts_state().zap.as_ref().is_some_and(|zap| zap.target.id == id) {
            self.stop_zapping(cx);
        }
        let (pages, urls) = self.boost_pages();
        let refreshes = self.boosts_store().borrow_mut().remove(id, &urls);
        self.apply_boost_refreshes(&pages, refreshes);
        self.boost_store_changed(cx);
    }

    /// New Boost: one more Boost for the shown page's site, beside those it has.
    fn new_current_site_boost(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(host) = self.current_boost_host() else { return };
        self.open_boost_editor(BoostTarget::new(&host), window, cx);
    }

    /// New Boost from Description wrote a Boost: its code goes into the shown page's Boost under its name, which the
    /// Boost takes when it has none, the Boost turns on (new JavaScript reloads the site's pages, as any edit of it
    /// does) and its editor opens (`BrowserChromeModel.writeBoost`).
    fn add_written_boost(
        &mut self,
        written: &crate::intelligence::WrittenBoost,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(target) = self.current_site_boost_target() else { return };
        self.update_boost(&target, cx, |boost| {
            if !written.css.is_empty() {
                let gap = if boost.css.is_empty() { "" } else { "\n\n" };
                boost.css += &format!("{gap}/* {} */\n{}", written.name, written.css);
            }
            if !written.java_script.is_empty() {
                let gap = if boost.java_script.is_empty() { "" } else { "\n\n" };
                boost.java_script += &format!("{gap}// {}\n{}", written.name, written.java_script);
            }
            if boost.title.is_none() && !written.name.is_empty() {
                boost.title = Some(written.name.clone());
            }
            boost.is_enabled = !boost.holds_script();
        });
        self.open_boost_editor(target, window, cx);
    }

    /// Rename asks for the name; a blank one goes back to the default name.
    fn rename_boost(&mut self, target: &BoostTarget, window: &mut Window, cx: &mut Context<Self>) {
        let target = target.clone();
        let current =
            self.boosts_store().borrow().boost(&target.id).and_then(|boost| boost.title.clone()).unwrap_or_default();
        cx.spawn_in(window, async move |this, cx| {
            let Some(typed) = crate::ui::dialogs::name_prompt(
                cx,
                ts("browser.boost.rename_title"),
                &current,
                boosts::default_title(),
                ts("browser.boost.rename_done"),
            )
            .await
            else {
                return;
            };
            this.update(cx, |this, cx| {
                if let Some(editor) = this.boosts_state().editor.as_ref().filter(|editor| editor.target.id == target.id)
                {
                    editor.view.update(cx, |editor, _| editor.will_rename());
                }
                let title = typed.trim().to_owned();
                this.update_boost(&target, cx, |boost| boost.title = (!title.is_empty()).then_some(title));
                if let Some(editor) = this.boosts_state().editor.as_ref().filter(|editor| editor.target.id == target.id)
                {
                    editor.view.update(cx, |editor, _| editor.did_rename());
                }
            })
            .ok();
        })
        .detach();
    }

    /// Delete asks first: the Boost cannot come back.
    fn confirm_delete_boost(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let id = id.to_owned();
        cx.spawn_in(window, async move |this, cx| {
            let question = openarc_native::Confirmation {
                title: ts("browser.boost.delete_title"),
                message: ts("browser.boost.delete_detail"),
                confirm: ts("browser.boost.delete_confirm"),
                cancel: ts("browser.boost.cancel"),
                suppression: None,
            };
            if crate::ui::dialogs::confirm_removal(cx, &question, "trash").await.0 {
                this.update(cx, |this, cx| {
                    this.remove_boost(&id, cx);
                    if this.boosts_state().editor.as_ref().is_some_and(|editor| editor.target.id == id) {
                        this.close_boost_editor(cx);
                    }
                })
                .ok();
            }
        })
        .detach();
    }

    // MARK: The editor

    /// The editor of `target`, its middle on the window's trailing edge halfway down; the same Boost's editor stays.
    fn open_boost_editor(&mut self, target: BoostTarget, window: &mut Window, cx: &mut Context<Self>) {
        if self.boosts_state().editor.as_ref().is_some_and(|editor| editor.target == target) {
            return;
        }
        self.close_boost_editor(cx);
        self.boosts_state().parent = Some(window.window_handle());
        let zapped = self.boosts_store().borrow().boost(&target.id).map_or(0, |boost| boost.zapped_selectors.len());
        let height = boost_editor::height(false, None, zapped);
        let placed = centered_boost_editor(height, window, cx);
        let options = gpui::WindowOptions {
            // On the browser window's display: GPUI places a window on the main one otherwise.
            display_id: window.display(cx).map(|display| display.id()),
            window_bounds: Some(gpui::WindowBounds::Windowed(placed)),
            titlebar: None,
            kind: crate::ui::floating_kind(),
            focus: false,
            show: true,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: gpui::WindowBackgroundAppearance::Transparent,
            ..gpui::WindowOptions::default()
        };
        let parent = crate::platform::native_view(window).unwrap_or(std::ptr::null_mut());
        let store = self.boosts_store();
        let can_share = self.boost_can_share();
        let editor_target = target.clone();
        let opened = cx.open_window_sync(options, move |popup, cx| {
            crate::platform::make_popover_window(popup);
            crate::platform::attach_child_window(parent, popup);
            cx.new(|cx| {
                let mut editor = BoostEditor::new(editor_target, store, height, cx);
                editor.can_share = can_share;
                editor
            })
        });
        let handle = match opened {
            Ok(handle) => handle,
            Err(error) => {
                log::error!("cannot open the Boost editor: {error:#}");
                return;
            }
        };
        let Ok(view) = handle.update(cx, |_, _, cx| cx.entity()) else { return };
        let subscriptions = vec![
            cx.subscribe_in(&view, window, |this, _, event: &BoostEditorEvent, window, cx| {
                this.boost_editor_event(event.clone(), window, cx)
            }),
            forward_keys(handle.into(), window.window_handle(), cx),
        ];
        self.boosts_state().editor =
            Some(OpenEditor { target, view, handle, code: None, bounds: placed, _subscriptions: subscriptions });
        self.sync_boost_editor(window, cx);
    }

    fn boost_editor_event(&mut self, event: BoostEditorEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.boosts_state().editor.as_ref().map(|editor| editor.target.clone()) else { return };
        let zapping = self.boosts_state().zap.as_ref().is_some_and(|zap| zap.target.id == target.id);
        match event {
            BoostEditorEvent::Set(boost) => self.set_boost(&target, Some(boost), cx),
            BoostEditorEvent::Undo(previous, edited) => {
                let (pages, urls) = self.boost_pages();
                let refreshes = self.boosts_store().borrow_mut().undo(&target, previous, edited, &urls);
                self.apply_boost_refreshes(&pages, refreshes);
                self.boost_store_changed(cx);
            }
            BoostEditorEvent::Close => self.close_boost_editor(cx),
            BoostEditorEvent::Escape => {
                if zapping {
                    self.stop_zapping(cx);
                } else {
                    self.close_boost_editor(cx);
                }
            }
            BoostEditorEvent::ToggleCode => self.toggle_boost_code(window, cx),
            BoostEditorEvent::ToggleZap => {
                if zapping {
                    self.stop_zapping(cx);
                } else {
                    self.start_zapping(target, window, cx);
                }
            }
            BoostEditorEvent::StopZap => self.stop_zapping(cx),
            BoostEditorEvent::Rename => self.rename_boost(&target, window, cx),
            BoostEditorEvent::Delete => self.confirm_delete_boost(&target.id, window, cx),
            BoostEditorEvent::Share => self.share_boost(&target.id, window, cx),
            BoostEditorEvent::Layout => {}
        }
        self.sync_boost_editor(window, cx);
    }

    /// Whether the editor of `host` still belongs to the shown page: a page of another site closes it, a page that is
    /// not a website yet keeps it.
    fn page_keeps_boost_editor(&self, host: &str) -> bool {
        let Some((_, _, url)) = self.boost_shown() else { return true };
        let Some(page_host) = boosts::host_of_url(&url) else { return true };
        boosts::candidate_hosts(&page_host).iter().any(|candidate| candidate == host)
            || self.boosts_store().borrow().editable_host(&url).as_deref() == Some(host)
    }

    /// Brings the editor in line with the window: closed once its page is gone, Zap's state, its height.
    fn sync_boost_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.boosts_state().editor.as_ref().map(|editor| editor.target.clone()) else { return };
        // A Boost keeps its site once saved; one not saved yet is for the site it was opened on.
        let host =
            self.boosts_store().borrow().boost(&target.id).map_or(target.host.clone(), |boost| boost.host.clone());
        if !self.page_keeps_boost_editor(&host) {
            self.close_boost_editor(cx);
            return;
        }
        let zapping = self.boosts_state().zap.as_ref().is_some_and(|zap| zap.target.id == target.id);
        let can_zap = self.current_boost_host().as_deref() == Some(host.as_str());
        let Some(editor) = &self.boosts_state().editor else { return };
        let code_open = editor.code.is_some();
        let handle = editor.handle;
        let top = editor.bounds.origin;
        let visible = window.display(cx).map(|display| display.visible_bounds());
        let resized = handle
            .update(cx, |editor, popup, cx| {
                if editor.zapping != zapping || editor.can_zap != can_zap || editor.code_open != code_open {
                    editor.zapping = zapping;
                    editor.can_zap = can_zap;
                    editor.code_open = code_open;
                    cx.notify();
                }
                let wanted = editor.wanted_height(popup);
                if (wanted - editor.shown_height).abs() < 0.5 {
                    return None;
                }
                editor.shown_height = wanted;
                // The top stays put while the editor grows or shrinks.
                let placed = boost_editor::placed(top, (boost_editor::WIDTH, wanted), visible);
                crate::platform::place_window(popup, placed);
                Some(placed)
            })
            .ok()
            .flatten();
        if let Some(placed) = resized {
            if let Some(editor) = self.boosts_state().editor.as_mut() {
                editor.bounds = placed;
            }
            self.place_boost_code(cx);
        }
        cx.notify();
    }

    /// The editor and the code panel go, saving the code typed.
    fn close_boost_editor(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.boosts_state().editor.take() else { return };
        if self.boosts_state().zap.as_ref().is_some_and(|zap| zap.target.id == editor.target.id) {
            self.stop_zapping(cx);
        }
        if let Some((handle, code)) = editor.code {
            self.commit_boost_code(&editor.target, &code, cx);
            handle.update(cx, |_, popup, _| popup.remove_window()).ok();
        }
        if let Some(browser) = self.boosts_state().parent {
            super::activate_after_update(browser, cx);
        }
        let handle = editor.handle;
        cx.spawn(async move |_, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(50)).await;
            handle.update(cx, |_, popup, _| popup.remove_window()).ok();
        })
        .detach();
        cx.notify();
    }

    /// The window it floats beside is closing: the editor and its code panel go with it at once, the code typed
    /// saved, so they never outlive it.
    fn close_boost_editor_with_window(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.boosts_state().editor.take() else { return };
        self.boosts_state().zap = None;
        let mut windows = vec![gpui::AnyWindowHandle::from(editor.handle)];
        if let Some((handle, code)) = editor.code {
            self.commit_boost_code(&editor.target, &code, cx);
            windows.push(handle.into());
        }
        cx.defer(move |cx| {
            for handle in windows {
                handle.update(cx, |_, popup, _| popup.remove_window()).ok();
            }
        });
    }

    fn commit_boost_code(&mut self, target: &BoostTarget, code: &Entity<BoostCode>, cx: &mut Context<Self>) {
        let edits = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let collected = edits.clone();
        let subscription =
            cx.subscribe(code, move |_, _, event: &BoostCodeEvent, _| collected.borrow_mut().push(event.clone()));
        code.update(cx, |code, cx| code.commit_pending(cx));
        drop(subscription);
        for event in edits.take() {
            self.boost_code_event(target, event, cx);
        }
    }

    fn boost_code_event(&mut self, target: &BoostTarget, event: BoostCodeEvent, cx: &mut Context<Self>) {
        match event {
            BoostCodeEvent::Css(css) => self.update_boost(target, cx, |boost| {
                boost.css = css;
                boost.is_enabled = !boost.holds_script();
            }),
            BoostCodeEvent::JavaScript(java_script) => self.update_boost(target, cx, |boost| {
                boost.java_script = java_script;
                boost.is_enabled = !boost.holds_script();
            }),
            BoostCodeEvent::Close => {}
        }
    }

    /// Code opens the CSS and JavaScript beside the editor, or closes them.
    fn toggle_boost_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.boosts_state().editor.as_mut() else { return };
        let target = editor.target.clone();
        if let Some((handle, code)) = editor.code.take() {
            self.commit_boost_code(&target, &code, cx);
            handle.update(cx, |_, popup, _| popup.remove_window()).ok();
            self.sync_boost_editor(window, cx);
            return;
        }
        // The editor takes its place on the window's edge again, and the code its place beside it.
        self.place_boost_editor(window, cx);
        let Some(editor_bounds) = self.boosts_state().editor.as_ref().map(|editor| editor.bounds) else { return };
        let (width, height) = boost_editor::CODE_SIZE;
        let origin = gpui::point(editor_bounds.left() - px(boost_editor::CODE_GAP + width), editor_bounds.top());
        let visible = window.display(cx).map(|display| display.visible_bounds());
        let placed = boost_editor::placed(origin, (width, height), visible);
        let options = gpui::WindowOptions {
            // On the browser window's display: GPUI places a window on the main one otherwise.
            display_id: window.display(cx).map(|display| display.id()),
            window_bounds: Some(gpui::WindowBounds::Windowed(placed)),
            titlebar: None,
            kind: crate::ui::floating_kind(),
            focus: true,
            show: true,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: gpui::WindowBackgroundAppearance::Transparent,
            ..gpui::WindowOptions::default()
        };
        let parent = crate::platform::native_view(window).unwrap_or(std::ptr::null_mut());
        let boost = self.boosts_store().borrow().boost_or_new(&target);
        let opened = cx.open_window_sync(options, move |popup, cx| {
            crate::platform::make_popover_window(popup);
            crate::platform::attach_child_window(parent, popup);
            let code = cx.new(|cx| BoostCode::new(&boost, popup, cx));
            code.update(cx, |code, cx| code.focus_editor(popup, cx));
            code
        });
        let handle = match opened {
            Ok(handle) => handle,
            Err(error) => {
                log::error!("cannot open the Boost's code: {error:#}");
                return;
            }
        };
        let Ok(code) = handle.update(cx, |_, _, cx| cx.entity()) else { return };
        let subscription = cx.subscribe_in(&code, window, move |this, _, event: &BoostCodeEvent, window, cx| {
            let Some(target) = this.boosts_state().editor.as_ref().map(|editor| editor.target.clone()) else { return };
            if *event == BoostCodeEvent::Close {
                this.toggle_boost_code(window, cx);
            } else {
                this.boost_code_event(&target, event.clone(), cx);
            }
        });
        let keys = forward_keys(handle.into(), window.window_handle(), cx);
        if let Some(editor) = self.boosts_state().editor.as_mut() {
            editor.code = Some((handle, code));
            editor._subscriptions.extend([subscription, keys]);
        }
        self.sync_boost_editor(window, cx);
    }

    /// The code panel beside the editor, their tops level.
    fn place_boost_code(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = &self.boosts_state().editor else { return };
        let Some((code, _)) = &editor.code else { return };
        let code = *code;
        let editor_bounds = editor.bounds;
        let (width, height) = boost_editor::CODE_SIZE;
        code.update(cx, |_, popup, cx| {
            let origin = gpui::point(editor_bounds.left() - px(boost_editor::CODE_GAP + width), editor_bounds.top());
            let visible = popup.display(cx).map(|display| display.visible_bounds());
            let placed = boost_editor::placed(origin, (width, height), visible);
            if placed != popup.bounds() {
                crate::platform::place_window(popup, placed);
            }
        })
        .ok();
    }

    /// The window moved or resized: the editor keeps its place on the trailing edge.
    fn place_boost_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &self.boosts_state().editor else { return };
        let handle = editor.handle;
        let height = editor.view.read(cx).shown_height;
        let placed = centered_boost_editor(height, window, cx);
        if placed != editor.bounds {
            handle.update(cx, |_, popup, _| crate::platform::place_window(popup, placed)).ok();
            if let Some(editor) = self.boosts_state().editor.as_mut() {
                editor.bounds = placed;
            }
        }
        self.place_boost_code(cx);
    }

    // MARK: Zapping

    /// Hide Distracting Items: zapping for the shown site's Boost starts, or stops when it runs.
    fn hide_distracting_items(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.boosts_state().zap.is_some() {
            self.stop_zapping(cx);
            self.sync_boost_editor(window, cx);
        } else if let Some(target) = self.current_site_boost_target() {
            self.start_zapping(target, window, cx);
            self.boost_note(crate::ui::settings::strings::t("browser.hide_items.hint"), cx);
        }
    }

    /// Lets the person click elements of the shown page to hide them with one of its site's Boosts.
    fn start_zapping(&mut self, target: BoostTarget, window: &mut Window, cx: &mut Context<Self>) {
        let Some((tab, page, _)) = self.boost_shown() else { return };
        self.stop_zapping(cx);
        self.boosts_state().next_zap += 1;
        let session = ZapSession { id: self.boosts_state().next_zap, tab, target, missed_polls: 0 };
        let id = session.id;
        self.boosts_state().zap = Some(session);
        // The page takes the keyboard and the pointer.
        self.boosts_engine().set_focus(page, true);
        let browser = cx.entity().downgrade();
        let async_cx = window.to_async(cx);
        self.boosts_engine().evaluate(
            page,
            &boosts::zap_scripts().start,
            Box::new(move |answer| {
                let started = matches!(answer.as_deref(), Some("started" | "active"));
                // An engine without the page answers at once, in the middle of this update.
                async_cx
                    .spawn(async move |cx| {
                        cx.update(|window, cx| {
                            browser
                                .update(cx, |this, cx| {
                                    if this.boosts_state().zap.as_ref().is_none_or(|zap| zap.id != id) {
                                        return;
                                    }
                                    if started {
                                        this.schedule_zap_poll(id, window, cx);
                                    } else {
                                        this.boosts_state().zap = None;
                                        this.sync_boost_editor(window, cx);
                                    }
                                })
                                .ok();
                        })
                        .ok();
                    })
                    .detach();
            }),
        );
        self.sync_boost_editor(window, cx);
    }

    /// Ends zapping, keeping what was clicked so far.
    fn stop_zapping(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.boosts_state().zap.take() else { return };
        if let Some(page) = self.boost_page(&session.tab) {
            let browser = cx.entity().downgrade();
            let async_cx = cx.to_async();
            let target = session.target.clone();
            self.boosts_engine().evaluate(
                page,
                &boosts::zap_scripts().stop,
                Box::new(move |answer| {
                    let picked = boosts::zap_poll(answer).map(|poll| poll.picked).unwrap_or_default();
                    async_cx
                        .spawn(async move |cx| {
                            browser.update(cx, |this, cx| this.record_zapped(picked, &target, cx)).ok();
                        })
                        .detach();
                }),
            );
        }
        self.boost_store_changed(cx);
        self.refresh_boost_editor_soon(cx);
    }

    fn refresh_boost_editor_soon(&mut self, cx: &mut Context<Self>) {
        let Some(browser) = self.boosts_state().parent else { return };
        let this = cx.entity().downgrade();
        cx.defer(move |cx| {
            browser
                .update(cx, |_, window, cx| this.update(cx, |this, cx| this.sync_boost_editor(window, cx)).ok())
                .ok();
        });
    }

    fn schedule_zap_poll(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(ZapSession::POLL_INTERVAL).await;
            this.update_in(cx, |this, window, cx| this.poll_zap(id, window, cx)).ok();
        })
        .detach();
    }

    fn poll_zap(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.boosts_state().zap.clone().filter(|zap| zap.id == id) else { return };
        // Zapping belongs to the page it started in.
        if self.boost_shown().map(|(tab, _, _)| tab).as_deref() != Some(session.tab.as_str()) {
            self.stop_zapping(cx);
            return;
        }
        let Some(page) = self.boost_page(&session.tab) else {
            self.stop_zapping(cx);
            return;
        };
        let browser = cx.entity().downgrade();
        let async_cx = window.to_async(cx);
        self.boosts_engine().evaluate(
            page,
            &boosts::zap_scripts().poll,
            Box::new(move |answer| {
                async_cx
                    .spawn(async move |cx| {
                        cx.update(|window, cx| {
                            browser.update(cx, |this, cx| this.handle_zap_poll(answer, id, window, cx)).ok();
                        })
                        .ok();
                    })
                    .detach();
            }),
        );
    }

    /// A poll's answer: the elements clicked since the last one, and whether zapping ended in the page, by Escape or
    /// by leaving it.
    fn handle_zap_poll(&mut self, answer: Option<String>, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut session) = self.boosts_state().zap.clone().filter(|zap| zap.id == id) else { return };
        let Some(poll) = boosts::zap_poll(answer) else {
            session.missed_polls += 1;
            if session.missed_polls >= ZapSession::MISSED_POLL_LIMIT {
                self.boosts_state().zap = None;
                self.sync_boost_editor(window, cx);
            } else {
                self.boosts_state().zap = Some(session);
                self.schedule_zap_poll(id, window, cx);
            }
            return;
        };
        self.record_zapped(poll.picked, &session.target, cx);
        if self.boosts_state().zap.as_ref().is_none_or(|zap| zap.id != id) {
            return;
        }
        if poll.done {
            self.boosts_state().zap = None;
            self.sync_boost_editor(window, cx);
            return;
        }
        session.missed_polls = 0;
        self.boosts_state().zap = Some(session);
        self.schedule_zap_poll(id, window, cx);
    }

    /// Zapped elements stay hidden, so their Boost turns on.
    fn record_zapped(&mut self, selectors: Vec<String>, target: &BoostTarget, cx: &mut Context<Self>) {
        if selectors.is_empty() {
            return;
        }
        self.update_boost(target, cx, |boost| {
            boost.zapped_selectors.extend(selectors);
            boost.is_enabled = !boost.holds_script();
        });
        self.refresh_boost_editor_soon(cx);
    }

    fn boost_editor_target(&self) -> Option<BoostTarget> {
        self.boosts_state_ref().editor.as_ref().map(|editor| editor.target.clone())
    }

    /// Types into the code panel's shown editor, as keys typed there do: `false` without a code panel.
    fn type_boost_code(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        let Some((handle, _)) = self.boosts_state().editor.as_ref().and_then(|editor| editor.code.clone()) else {
            return false;
        };
        let text = text.to_owned();
        handle
            .update(cx, |code, popup, cx| {
                let editor = code.shown_editor();
                editor.update(cx, |editor, cx| editor.type_text(&text, popup, cx));
            })
            .is_ok()
    }

    fn boost_code_from_control(&mut self, target: &BoostTarget, css: String, cx: &mut Context<Self>) {
        self.boost_code_event(target, BoostCodeEvent::Css(css), cx);
    }
}

impl BoostsHost for BrowserWindow {
    fn boost_note(&mut self, text: String, cx: &mut Context<Self>) {
        self.show_page_tool_note(text, cx);
    }

    fn boost_can_share(&self) -> bool {
        !self.is_spaceless()
    }

    fn share_boost(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.share(crate::share::ShareKind::Boost, id, window, cx);
    }

    fn boosts_state(&mut self) -> &mut BoostsState {
        &mut self.boosts_state
    }

    fn boosts_state_ref(&self) -> &BoostsState {
        &self.boosts_state
    }

    fn boosts_store(&self) -> Rc<RefCell<BoostStore>> {
        self.boosts.clone()
    }

    fn boosts_engine(&self) -> Rc<dyn PageEngine> {
        self.engine.clone()
    }

    fn boost_shown(&self) -> Option<(String, PageId, String)> {
        if self.is_incognito() {
            return None;
        }
        let tab = self.session.shown_tab()?;
        Some((tab.id().to_owned(), self.pages.get(tab.id())?.page, tab.url().to_owned()))
    }

    fn boost_page(&self, tab: &str) -> Option<PageId> {
        self.pages.get(tab).map(|live| live.page)
    }

    fn boost_pages(&self) -> (Vec<PageId>, Vec<String>) {
        if self.is_incognito() {
            return Default::default();
        }
        self.pages.iter().filter_map(|(tab, live)| Some((live.page, self.session.tab(tab)?.url().to_owned()))).unzip()
    }
}

impl BrowserWindow {
    /// The control file's `boost-shuffle`: Shuffle in the open editor's title menu.
    pub(super) fn shuffle_open_boost(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(view) = self.boosts_state.editor.as_ref().map(|editor| editor.view.clone()) else { return false };
        view.update(cx, |editor, cx| editor.shuffle(cx));
        true
    }

    /// Pages run their site's Boost as each document starts, from the app's Boosts.
    pub(super) fn install_boost_scripts(&self) {
        // The engine callback serves all windows and excludes private pages before consulting this store.
        let store = boosts::shared();
        self.engine.set_document_scripts(Box::new(move |url| {
            store.try_borrow().map(|store| store.document_scripts(url)).unwrap_or_default()
        }));
    }

    /// Settings ▸ Plugins ▸ Boosts: every Boost on or off in every window's open pages at once, as the Mac app's
    /// switch applies it, a stylesheet restyled in place and JavaScript reloading its page.
    pub(crate) fn set_boosts_enabled(enabled: bool, cx: &mut App) {
        let windows: Vec<_> = super::windows::handles(cx)
            .into_iter()
            .filter_map(|handle| handle.update(cx, |view, _, _| (handle, view.boost_pages())).ok())
            .collect();
        let urls: Vec<String> = windows.iter().flat_map(|(_, (_, urls))| urls.iter().cloned()).collect();
        let mut refreshes = boosts::shared().borrow_mut().set_enabled(enabled, &urls).into_iter();
        for (handle, (pages, _)) in windows {
            let theirs: Vec<CoreBoostRefresh> = refreshes.by_ref().take(pages.len()).collect();
            handle
                .update(cx, |view, _, cx| {
                    view.apply_boost_refreshes(&pages, theirs);
                    view.boost_store_changed(cx);
                })
                .ok();
        }
    }

    /// Sync brought the account's Boosts: every window's open pages follow them, as after an edit here.
    pub(crate) fn set_synced_boosts(merged: Vec<CoreBoost>, cx: &mut App) {
        let windows: Vec<_> = super::windows::handles(cx)
            .into_iter()
            .filter_map(|handle| handle.update(cx, |view, _, _| (handle, view.boost_pages())).ok())
            .collect();
        let urls: Vec<String> = windows.iter().flat_map(|(_, (_, urls))| urls.iter().cloned()).collect();
        let mut refreshes = boosts::shared().borrow_mut().replace_synced(merged, &urls).into_iter();
        for (handle, (pages, _)) in windows {
            let theirs: Vec<CoreBoostRefresh> = refreshes.by_ref().take(pages.len()).collect();
            handle
                .update(cx, |view, _, cx| {
                    view.apply_boost_refreshes(&pages, theirs);
                    view.boost_store_changed(cx);
                })
                .ok();
        }
    }

    /// Edit Boost (New Boost while the site has none): the editor on the shown page's first Boost, or a new one.
    pub(super) fn edit_current_site_boost(
        &mut self,
        _: &super::EditBoost,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(target) = self.current_site_boost_target() else { return };
        self.open_boost_editor(target, window, cx);
    }

    /// Window ▸ View Boosts…: the Library's Boosts.
    pub(super) fn view_boosts(&mut self, _: &super::ViewBoosts, window: &mut Window, cx: &mut Context<Self>) {
        self.open_library(super::library::LibrarySection::Boosts, window, cx);
        cx.notify();
    }

    /// Opens the site of a Boost in a new tab with its editor.
    pub(super) fn open_boosted_site(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.boosts.borrow().boost(id).map(BoostTarget::of) else { return };
        self.close_library(cx);
        self.session.open_tab(&format!("https://{}/", target.host));
        self.show_current_tab(window, cx);
        self.schedule_save(cx);
        self.open_boost_editor(target, window, cx);
    }

    pub(super) fn set_boost_enabled(&mut self, id: &str, enabled: bool, cx: &mut Context<Self>) {
        let Some(target) = self.boosts.borrow().boost(id).map(BoostTarget::of) else { return };
        self.update_boost(&target, cx, |boost| boost.is_enabled = enabled);
    }

    /// The Boosts as the control file lists them: `host on|off title … id:<id>`, a line each, then the open editor's
    /// Boost.
    pub(super) fn control_boosts(&self) -> String {
        let mut lines: Vec<String> = self
            .boosts
            .borrow()
            .boosts()
            .iter()
            .map(|boost| {
                format!(
                    "{} {} {} css:{} js:{} zapped:{} id:{}",
                    boost.host,
                    if boost.is_enabled { "on" } else { "off" },
                    boosts::display_title(boost),
                    boost.css.len(),
                    boost.java_script.len(),
                    boost.zapped_selectors.len(),
                    boost.sync_id
                )
            })
            .collect();
        lines.push(match &self.boosts_state.editor {
            Some(editor) => format!("editor: {} id:{}", editor.target.host, editor.target.id),
            None => "editor: none".to_owned(),
        });
        lines.join("\n")
    }

    // MARK: The Library

    /// Each Boost with its site and a switch; a click opens the site with its editor.
    pub(super) fn library_boosts(&self, query: &str) -> Vec<CoreBoost> {
        self.boosts
            .borrow()
            .boosts()
            .iter()
            .filter(|boost| {
                query.is_empty()
                    || boosts::display_title(boost).to_lowercase().contains(query)
                    || boost.host.contains(query)
            })
            .cloned()
            .collect()
    }

    pub(super) fn render_boost_row(
        &mut self,
        boost: &CoreBoost,
        width: f32,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let host = boost.host.clone();
        let boost_id = boost.sync_id.clone();
        let id: SharedString = format!("browser.library.boost.{boost_id}").into();
        let hovered = self.hovered_row.as_deref() == Some(id.as_ref()) && crate::agent::shows_hover(window);
        let enabled = boost.is_enabled;
        let title = boosts::display_title(boost);
        let detail = if enabled {
            host.clone()
        } else {
            format!("{host} · {}", crate::ui::settings::t("browser.boost.state_off"))
        };
        let row_width = width - 17.;
        let url = format!("https://{host}/");
        // A Boost's site sits on a white-framed tile, its icon at 22 pt.
        let icon = div()
            .absolute()
            .left(px(6.))
            .top(px(6.))
            .size(px(44.))
            .rounded(px(9.))
            .bg(gpui::Rgba { r: 0.9, g: 0.9, b: 0.9, a: 1. })
            .border(px(2.5))
            .border_color(gpui::white())
            .child(
                div()
                    .absolute()
                    .left(px(17. - 6. - 2.5))
                    .top(px(17. - 6. - 2.5))
                    .size(px(22.))
                    .child(super::library::recorded_icon(&url, theme)),
            )
            .into_any_element();
        let hover_id = id.clone();
        let (menu_id, open_id, switch_boost) = (boost_id.clone(), boost_id.clone(), boost_id.clone());
        let switch_id: SharedString = format!("browser.library.row-switch.boost.{boost_id}").into();
        let row = super::library::library_row(id, title.clone(), detail, icon, row_width, 42., 56., hovered, theme)
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| this.set_hovered_row(&hover_id, *hovered, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.show_boost_menu(&menu_id, event.position, window, cx);
                }),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.open_boosted_site(&open_id, window, cx)))
            .child(
                switch(switch_id, title, enabled, window.is_window_active(), theme.dark)
                    .absolute()
                    .left(px(row_width - 8. - 26.))
                    .top(px((56. - 16.) / 2.))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.set_boost_enabled(&switch_boost, !enabled, cx);
                    })),
            );
        div().flex_none().relative().w(px(width)).h(px(56.)).child(row).into_any_element()
    }

    /// A Boost's menu in the Library: Rename…, Turn Off or On, Share Boost…, Delete….
    fn show_boost_menu(
        &mut self,
        id: &str,
        position: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use openarc_native::MenuItem;
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        let Some(target) = self.boosts.borrow().boost(id).map(BoostTarget::of) else { return };
        let enabled = self.boosts.borrow().boost(id).is_some_and(|boost| boost.is_enabled);
        cx.spawn_in(window, async move |this, cx| {
            let menu = vec![
                MenuItem::new(ts("browser.boost.rename_menu"), true),
                MenuItem::new(if enabled { ts("browser.boost.turn_off") } else { ts("browser.boost.turn_on") }, true),
                MenuItem::new(crate::ui::settings::strings::t("browser.share.boost"), true),
                MenuItem::separator(),
                MenuItem::new(ts("browser.boost.delete_menu"), true),
            ];
            let Some(chosen) = anchor.show(cx, position, &menu).await else { return };
            this.update_in(cx, |this, window, cx| match chosen {
                0 => this.rename_boost(&target, window, cx),
                1 => this.set_boost_enabled(&target.id, !enabled, cx),
                2 => this.share_boost(&target.id, window, cx),
                4 => this.confirm_delete_boost(&target.id, window, cx),
                _ => {}
            })
            .ok();
        })
        .detach();
    }
}

/// The small on/off switch of a Library row in its 26 by 16 pt frame, as AppKit's mini `NSSwitch` draws it: a 36 by
/// 16 pt track centered on the frame with a 21 by 13 pt knob, the accent's while its window is active, gray else.
fn switch(id: SharedString, label: String, on: bool, active: bool, dark: bool) -> gpui::Stateful<gpui::Div> {
    let rgba = |r: f32, g: f32, b: f32, a: f32| gpui::Rgba { r, g, b, a };
    let track = match (on && active, dark) {
        (true, true) => rgba(0.039, 0.518, 1., 1.),
        (true, false) => rgba(0., 0.478, 1., 1.),
        (false, true) => rgba(1., 1., 1., 0.14),
        (false, false) => rgba(0., 0., 0., 0.09),
    };
    let knob = if dark && !(on && active) { rgba(0.871, 0.871, 0.871, 1.) } else { rgba(1., 1., 1., 1.) };
    let (width, knob_width, inset) = (36., 21., 1.5);
    // The same inset on every side, so the knob stays centered whatever the scale snaps the lengths to.
    let knob_slot = div().absolute().top(px(inset)).bottom(px(inset)).w(px(knob_width));
    let knob_slot = if on { knob_slot.right(px(inset)) } else { knob_slot.left(px(inset)) };
    div()
        .id(id.clone())
        .role(Role::Switch)
        .accessibility_id(id)
        .aria_label(label)
        .aria_toggled(if on { gpui::Toggled::True } else { gpui::Toggled::False })
        .w(px(26.))
        .h(px(16.))
        .child(
            div()
                .absolute()
                .left(px((26. - width) / 2.))
                .top(px(0.))
                .w(px(width))
                .h(px(16.))
                .rounded_full()
                .bg(track)
                .child(knob_slot.rounded_full().bg(knob).shadow(vec![gpui::BoxShadow {
                    color: gpui::hsla(0., 0., 0., 0.2),
                    offset: gpui::point(px(0.), px(0.5)),
                    blur_radius: px(1.),
                    spread_radius: px(0.),
                    inset: false,
                }])),
        )
}

/// The editor's place for `height`: its middle on the window's trailing edge, halfway down, kept on screen.
fn centered_boost_editor(height: f32, window: &Window, cx: &App) -> gpui::Bounds<Pixels> {
    let bounds = window.bounds();
    let origin = gpui::point(bounds.right() - px(boost_editor::WIDTH / 2.), bounds.center().y - px(height / 2.));
    let visible = window.display(cx).map(|display| display.visible_bounds());
    boost_editor::placed(origin, (boost_editor::WIDTH, height), visible)
}
