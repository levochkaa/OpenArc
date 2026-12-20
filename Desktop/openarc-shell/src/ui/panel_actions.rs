//! Commands belong to the focused panel, including when its parent has no page.
use super::{
    app_menu,
    find_bar::FindBar,
    window::{
        GoBack, GoForward, Reload, StopLoading,
        menu_commands::{self, FindNext, FindPrevious, ForceReload, PrintPage, SavePageAs, ViewSource},
    },
};
use crate::engine::{PageCommand, PageEngine, PageId};
use gpui::{Context, Div, Entity, Stateful, Window, prelude::*};
use std::rc::Rc;

/// Navigation keys belong to the window, including in a regular tab.
pub(super) fn reserve_navigation(view: &gpui::NativeView) {
    view.reserve_action::<GoBack>();
    view.reserve_action::<GoForward>();
    view.reserve_action::<Reload>();
}

/// The Mac panels use native key equivalents. Windows must offer print, save and find-next to the
/// page first. The engine routes unhandled shortcuts back to the panel through PageShortcuts.
pub(super) fn reserve(view: &gpui::NativeView) {
    reserve_navigation(view);
    if !cfg!(target_os = "macos") {
        return;
    }
    view.reserve_action::<StopLoading>();
    view.reserve_action::<ForceReload>();
    view.reserve_action::<PrintPage>();
    view.reserve_action::<SavePageAs>();
    view.reserve_action::<ViewSource>();
    view.reserve_action::<FindNext>();
    view.reserve_action::<FindPrevious>();
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct Navigation {
    pub back: bool,
    pub forward: bool,
    pub loading: bool,
}

pub(super) struct Page<'a> {
    pub engine: &'a Rc<dyn PageEngine>,
    pub id: PageId,
    pub url: &'a str,
    pub title: &'a str,
    pub find: Option<&'a Entity<FindBar>>,
    pub navigation: Navigation,
}

impl Page<'_> {
    fn command(&self, command: PageCommand) {
        self.engine.command(self.id, command)
    }
    fn step(&self, forward: bool, cx: &mut gpui::App) {
        if let Some(bar) = self.find {
            bar.update(cx, |bar, cx| bar.step(forward, cx));
        }
    }
}

fn web(url: &str) -> bool {
    url.split_once("://")
        .is_some_and(|(scheme, _)| scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
}

pub(super) fn watch<T: 'static>(window: &mut Window, cx: &mut Context<T>) {
    let id = window.window_handle().window_id();
    cx.observe_window_activation(window, move |_, window, cx| {
        if window.is_window_active() {
            cx.notify();
        } else {
            app_menu::clear_panel(id, cx);
        }
    })
    .detach();
    cx.on_release(move |_, cx| app_menu::clear_panel(id, cx)).detach();
}

pub(super) trait Panel: Sized + 'static {
    fn panel_page(&self) -> Option<Page<'_>>;

    fn page_actions(&self, root: Stateful<Div>, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let page = self.panel_page();
        if window.is_window_active() {
            app_menu::panel(
                window.window_handle().window_id(),
                page.as_ref()
                    .map(|page| app_menu::PanelMenu {
                        available: true,
                        navigation: page.navigation,
                        web: web(page.url),
                        matches: page.find.is_some_and(|bar| bar.read(cx).has_matches()),
                    })
                    .unwrap_or_default(),
                cx,
            );
        }
        if page.is_none() {
            return root;
        }
        root.on_action(cx.listener(|this, _: &GoBack, _, _| {
            if let Some(p) = this.panel_page() {
                p.command(PageCommand::Back)
            }
        }))
        .on_action(cx.listener(|this, _: &GoForward, _, _| {
            if let Some(p) = this.panel_page() {
                p.command(PageCommand::Forward)
            }
        }))
        .on_action(cx.listener(|this, _: &Reload, _, _| {
            if let Some(p) = this.panel_page() {
                p.command(if p.navigation.loading { PageCommand::Stop } else { PageCommand::Reload })
            }
        }))
        .on_action(cx.listener(|this, _: &StopLoading, _, _| {
            if let Some(p) = this.panel_page() {
                p.command(PageCommand::Stop)
            }
        }))
        .on_action(cx.listener(|this, _: &ForceReload, _, _| {
            if let Some(p) = this.panel_page() {
                p.engine.reload_ignoring_cache(p.id)
            }
        }))
        .on_action(cx.listener(|this, _: &SavePageAs, window, cx| {
            if let Some(p) = this.panel_page() {
                menu_commands::save_page(p.engine.clone(), p.id, p.title, p.url, window, cx)
            }
        }))
        .on_action(cx.listener(|this, _: &PrintPage, _, _| {
            if let Some(p) = this.panel_page() {
                p.engine.print(p.id)
            }
        }))
        .on_action(cx.listener(|this, _: &ViewSource, _, _| {
            if let Some(p) = this.panel_page()
                && web(p.url)
            {
                p.engine.load(p.id, &format!("view-source:{}", p.url));
            }
        }))
        .on_action(cx.listener(|this, _: &FindNext, _, cx| {
            if let Some(p) = this.panel_page() {
                p.step(true, cx)
            }
        }))
        .on_action(cx.listener(|this, _: &FindPrevious, _, cx| {
            if let Some(p) = this.panel_page() {
                p.step(false, cx)
            }
        }))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn source_requires_a_web_page() {
        for address in ["http://example.org", "https://example.org/path"] {
            assert!(super::web(address))
        }
        for address in ["file:///a", "view-source:https://example.org", "about:blank"] {
            assert!(!super::web(address))
        }
    }
}
