//! The Mac app owns Cocoa Scripting and App Intents. A request targets the same window throughout, even if
//! the front window changes or two windows share a tab id.

use gpui::{App, Context, Window, WindowHandle};
use openarc_native::page_tools::automation::{self, Reply};
use serde_json::{Value, json};

use super::{BrowserWindow, PageCommand, menu_commands, page_extras, page_tools, windows};

pub(super) fn register(handle: WindowHandle<BrowserWindow>, cx: &mut App) {
    let app = cx.to_async();
    handle
        .update(cx, |this, window, cx| {
            if this.windows.blank {
                return;
            }
            let Some(view) = crate::platform::native_view(window) else { return };
            let key = cx.entity_id().as_u64();
            cx.on_release(move |_, _| automation::remove(key)).detach();
            // SAFETY: GPUI owns this NSView. The main-thread handler holds weak handles only. AsyncApp's
            // window update fails cleanly if a modal loop delivers an event inside another GPUI update.
            unsafe {
                automation::register(view, key, this.is_incognito(), move |op, id, value, reply| {
                    handle
                        .update(&mut app.clone(), |this, window, cx| {
                            this.automation_request(op, id, value, reply, window, cx);
                        })
                        .ok();
                });
            }
        })
        .ok();
}

impl BrowserWindow {
    fn script_tab(&self, tab: &crate::session::Tab) -> Value {
        let location = if tab.is_favorite() {
            "topApp"
        } else if tab.is_pinned() {
            "pinned"
        } else {
            "unpinned"
        };
        json!({
            "id": tab.id(), "spaceID": tab.space_id(), "displayTitle": tab.display_title(),
            "urlString": tab.url(), "location": location, "isLoading": tab.loading,
            "hasPage": self.pages.contains_key(tab.id()),
            "pageID": self.pages.get(tab.id()).map(|live| live.page)
        })
    }

    fn script_state(&self) -> String {
        let tabs: Vec<_> = self.session.tabs().iter().map(|tab| self.script_tab(tab)).collect();
        let spaces: Vec<_> =
            self.session.spaces().iter().map(|space| json!({"id": space.id, "title": space.title})).collect();
        json!({
            "tabs": tabs, "spaces": spaces,
            "selectedTabID": self.session.shown_tab().map(|tab| tab.id()),
            "selectedSpaceID": self.session.selected_space().id
        })
        .to_string()
    }

    fn automation_request(
        &mut self,
        op: &str,
        id: &str,
        value: &str,
        reply: Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match op {
            "state" => reply.send(&self.script_state()),
            "tab" => {
                if let Some(tab) = self.session.tab(id) {
                    reply.send(&self.script_tab(tab).to_string());
                }
            }
            "allowsJavaScript" => {
                if openarc_native::defaults_bool(menu_commands::JAVASCRIPT_FROM_APPLE_EVENTS, false) {
                    reply.send("true");
                }
            }
            // Creation and link routing need the source window back in the stack. GPUI drains these effects
            // before the outer update returns, so Cocoa can attach the new window's object specifier.
            "window" => {
                if value == "incognito" {
                    cx.defer(windows::new_incognito_window);
                } else {
                    cx.defer(windows::new_window);
                }
            }
            "small" => {
                let url = (!value.is_empty()).then(|| value.to_owned());
                cx.defer(move |cx| {
                    crate::ui::small_window::open(url, cx);
                });
            }
            "link" => {
                let url = value.to_owned();
                cx.defer(move |cx| {
                    // A Shortcut targets the front profile window even when an incognito window has the keys.
                    if windows::agent_windows(cx).is_empty() {
                        windows::new_window(cx);
                    }
                    page_extras::route_link(url, windows::agent_windows(cx).first().copied(), cx);
                });
            }
            "focus" | "open" => {
                if !id.is_empty() {
                    if !self.session.spaces().iter().any(|space| space.id == id) {
                        return;
                    }
                    self.select_space(id, window, cx);
                }
                if op == "open" {
                    self.dismiss_command_bar(window, cx);
                    let tab = self.agent_open(value, false, window, cx);
                    if self.session.tab(&tab).is_some() {
                        reply.send(&tab);
                    }
                }
            }
            _ if self.session.tab(id).is_none() => {}
            "navigate" => {
                let url = openarc_core::web::internal_urls::canonical_internal_url(value.to_owned());
                self.navigate_tab(id, url.as_deref().unwrap_or(value), window, cx);
                self.agent_load(id, window, cx);
                self.schedule_save(cx);
                cx.notify();
            }
            "togglePin" => {
                self.agent_toggle_pin(id, window, cx);
            }
            "close" => self.close_tab_id(id, window, cx),
            "select" | "back" | "forward" | "reload" | "stop" => {
                self.select_tab(id, window, cx);
                if self.session.shown_tab().is_none_or(|tab| tab.id() != id) {
                    return;
                }
                self.page_command(match op {
                    "back" => PageCommand::Back,
                    "forward" => PageCommand::Forward,
                    "reload" => PageCommand::Reload,
                    "stop" => PageCommand::Stop,
                    _ => return,
                });
            }
            "execute" | "reader" => {
                let Some(live) = self.pages.get(id) else { return };
                let reader = op == "reader";
                let script = if reader {
                    if self.is_spaceless()
                        || !page_tools::is_web(value)
                        || self.session.tab(id).is_none_or(|tab| tab.url() != value)
                    {
                        return;
                    }
                    // The renderer can already be on a new document while its navigation event is queued.
                    let expected = json!(value);
                    page_tools::call(
                        &format!("location.href === {expected} ? window.__openArcMacTools.readerText() : null"),
                        true,
                    )
                } else {
                    if !openarc_native::defaults_bool(menu_commands::JAVASCRIPT_FROM_APPLE_EVENTS, false) {
                        return;
                    }
                    value.to_owned()
                };
                self.engine.evaluate(
                    live.page,
                    &script,
                    Box::new(move |answer| {
                        let Some(answer) = answer else { return };
                        if !reader {
                            reply.send(&answer);
                        } else if let Ok(article) = serde_json::from_str::<Value>(&answer)
                            && let Some(text) = article.get("text").and_then(Value::as_str)
                        {
                            reply.send(text);
                        }
                    }),
                );
            }
            _ => {}
        }
    }
}
