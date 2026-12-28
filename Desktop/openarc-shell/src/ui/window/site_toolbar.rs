//! The site toolbar over the page (View ▸ Show Toolbar, ⇧⌘D): the site controls in their toolbar mode, as the Mac
//! app's `BrowserSiteControlsNSView` lays them out there. Its items are the person's, in the order
//! `BrowserToolbarConfiguration` keeps under `browser.settings.toolbarConfiguration` (the core's `toolbar` rules), laid
//! along the bar by the core's spans: Back, Forward, Reload, the address, Copy Link, the pinned extensions, the site
//! control center, Split View with its menu, flexible spaces and any command. While it shows, the sidebar's header
//! leaves out the navigation buttons and the address row. Both bars appear and leave at once, the page making room,
//! and fade in or out on the sidebar's curve (0.08 s).

use gpui::{
    AnyElement, Context, InteractiveElement as _, Pixels, Role, Window, WindowControlArea, div, point, prelude::*, px,
    svg,
};
use openarc_core::toolbar::{toolbar_items, toolbar_mirror_pairs, toolbar_spans, toolbar_standard, toolbar_symbol};

use super::{
    BrowserWindow, CommandBarAnchor, GoBack, GoForward, Reload,
    site_controls::SiteControlsHost as _,
    top_tabs::TabsLook,
    window_drag::{self, BarPress},
};
use crate::ui::settings::ts;
use crate::ui::{
    chrome_button::{ButtonIcon, ButtonStyle, PressEffect, chrome_button_hovered, chrome_button_with_icon},
    motion::{Animated, Curve},
    page_link,
    settings::{
        prefs,
        strings::{t, tf},
    },
    symbols::{Weight, symbol},
    theme::{self, Theme},
    tooltip::{self, TooltipContent},
};

gpui::actions!(openarc, [ToggleSiteToolbar, CustomizeToolbar, ToggleBookmarksBar, ToggleBookmark]);

/// Whether the toolbar shows, and the items it holds, as the Mac app stores them.
pub(crate) const TOOLBAR_KEY: &str = "browser.settings.siteURLToolbarEnabled";
const CONFIGURATION_KEY: &str = "browser.settings.toolbarConfiguration";
pub(super) const FLEXIBLE_SPACE: &str = "flexibleSpace";
pub(super) const PINNED_EXTENSIONS: &str = "pinnedExtensions";

/// A bar's height, and the gap under it before the next bar or the page (`siteToolbarHeight`,
/// `bookmarksBarContentGap`).
pub(super) const BAR_HEIGHT: Pixels = theme::CHROME_BUTTON_SIZE;
pub(super) const PAGE_BAR_HEIGHT: Pixels = px(32.);
pub(super) const TITLE_SIZE: Pixels = px(13.);
pub(super) const TITLE_LINE_HEIGHT: Pixels = px(17.);
pub(super) const BAR_GAP: Pixels = px(6.);
/// The toolbar's padding at its ends and between its items (`bookmarksBarHorizontalPadding`, `chromeButtonSpacing`).
pub(super) fn padding(page_style: bool) -> f32 {
    if page_style { openarc_core::toolbar::PAGE_TOOLBAR_PADDING } else { 6. }
}

pub(super) fn spacing(page_style: bool) -> f32 {
    if page_style { openarc_core::toolbar::PAGE_BUTTON_SPACING } else { 6. }
}

/// The address stops at this width when a flexible space takes the rest (`siteToolbarURLButtonMaximumWidth`).
const ADDRESS_MAXIMUM: f32 = 420.;
/// The gap after the address's Not Secure lock.
const LOCK_GAP: Pixels = px(4.);
/// A flexible space keeps this much while the toolbar is customized, so it can be taken.
pub(super) const FLEXIBLE_MINIMUM: f32 = 28.;

/// A pinned extension and its panel use the same image and fallback glyph.
pub(super) fn extension_icon(icon: Option<std::sync::Arc<gpui::RenderImage>>, theme: &Theme) -> AnyElement {
    match icon {
        Some(image) => gpui::img(image).size(px(16.)).into_any_element(),
        None => {
            let glyph = symbol("puzzlepiece.extension", 14., Weight::Regular);
            gpui::svg()
                .path(glyph.path)
                .w(glyph.size.width)
                .h(glyph.size.height)
                .text_color(theme.secondary_text)
                .into_any_element()
        }
    }
}

/// The toolbar's and the bookmarks bar's state in a window.
pub(super) struct Bars {
    pub(super) developer: bool,
    sampled: Option<(crate::engine::PageId, Option<String>, bool)>,
    generation: u64,
    color: u32,
    /// How far each bar has faded in; `None` before the window's first frame, which shows them at once.
    toolbar: Option<Animated>,
    bookmarks: Option<Animated>,
    /// View ▸ Customize Toolbar… is under way: the palette shows under the toolbar and its items move.
    pub(super) customizing: bool,
    /// The toolbar's items with their places in the window, as last laid out, for drops along it.
    pub(super) laid_out: Vec<(String, gpui::Bounds<Pixels>)>,
    /// The gap a dragged item would go into, while one is over the toolbar.
    pub(super) drop_index: Option<usize>,
    /// The bookmarks bar's own state.
    pub(super) bookmarks_bar: super::bookmarks_bar::BookmarksBarState,
}

impl Default for Bars {
    fn default() -> Self {
        Self {
            developer: false,
            sampled: None,
            generation: 0,
            color: 0xffffff,
            toolbar: None,
            bookmarks: None,
            customizing: false,
            laid_out: Vec::new(),
            drop_index: None,
            bookmarks_bar: Default::default(),
        }
    }
}

/// The commands this version knows, by `BrowserCommandID`.
fn command_ids() -> Vec<String> {
    crate::ui::settings::shortcut_catalog::COMMANDS.iter().map(|command| command.0.to_owned()).collect()
}

/// The toolbar's items: the stored ones this version knows, or the standard toolbar when none were stored.
fn stored_items() -> Vec<String> {
    if !prefs::defaults_has(CONFIGURATION_KEY) {
        return toolbar_standard();
    }
    toolbar_items(openarc_native::defaults_strings(CONFIGURATION_KEY), command_ids())
}

pub(super) fn layout_items(mirrored: bool) -> Vec<String> {
    let items = stored_items();
    if mirrored { toolbar_mirror_pairs(items) } else { items }
}

pub(super) fn save_layout(items: Vec<String>, mirrored: bool) {
    let items = if mirrored { toolbar_mirror_pairs(items) } else { items };
    store_items(&items);
}

pub(super) fn store_items(items: &[String]) {
    openarc_native::set_defaults_strings(CONFIGURATION_KEY, items);
}

/// A palette item's name, as the palette and the toolbar's tooltips show it (`BrowserToolbarItem.title(in:)`).
pub(super) fn item_title(item: &str) -> String {
    match item {
        "back" => t("browser.navigation.back"),
        "forward" => t("browser.navigation.forward"),
        "reload" => t("browser.navigation.refresh"),
        "copyLink" => t("browser.tab.copy_url_action"),
        "address" => t("browser.toolbar.address_item"),
        FLEXIBLE_SPACE => t("browser.toolbar.flexible_space_item"),
        PINNED_EXTENSIONS => t("browser.toolbar.pinned_extensions_item"),
        "splitView" => t("browser.split.button"),
        "siteControls" => t("browser.site_control_center.action"),
        command => {
            let id = command.strip_prefix("command:").unwrap_or(command);
            crate::ui::settings::shortcut_catalog::COMMANDS
                .iter()
                .find(|entry| entry.0 == id)
                .map(|entry| if entry.2.is_empty() { t(entry.1) } else { tf(entry.1, &[entry.2]) })
                .unwrap_or_else(|| id.to_owned())
        }
    }
}

/// The action a command button runs; `None` for a command the shell does not do yet, whose button stays off.
pub(super) fn command_action(id: &str) -> Option<Box<dyn gpui::Action>> {
    use crate::ui::zoom::{ZoomIn, ZoomOut, ZoomToActualSize};
    Some(match id {
        "zoomIn" => Box::new(ZoomIn),
        "zoomOut" => Box::new(ZoomOut),
        "resetZoom" => Box::new(ZoomToActualSize),
        "toggleBookmark" => Box::new(ToggleBookmark),
        "toggleBookmarksBar" => Box::new(ToggleBookmarksBar),
        "toggleSiteToolbar" => Box::new(ToggleSiteToolbar),
        "customizeToolbar" => Box::new(CustomizeToolbar),
        _ => return crate::ui::shortcut_overrides::action(id),
    })
}

impl BrowserWindow {
    /// The menu and toggle track the preference even when the developer bar replaces the address.
    pub(super) fn site_toolbar_enabled(&self) -> bool {
        // Tabs along the top leave the address no other place, but for the look whose shown tab holds it.
        self.tabs_look().map_or_else(|| prefs::flag(TOOLBAR_KEY, false), |look| look != TabsLook::OneLine)
    }

    pub(super) fn shows_site_toolbar(&self) -> bool {
        !self.is_page_fullscreen() && self.site_toolbar_enabled() && !self.bars.developer
    }

    pub(super) fn page_toolbar(&self) -> bool {
        !self.bars.customizing
            && (self.tabs_look() == Some(TabsLook::Joined) || !prefs::flag(prefs::key::OPENARC_TOOLBAR, false))
    }

    /// The colors of what lies on the page's own color above it.
    pub(super) fn page_bar_theme(&self) -> Theme {
        let mut colors = if self.bars.color & 0x1000000 != 0 { Theme::dark() } else { Theme::light() };
        colors.current_url_row = gpui::transparent_black().into();
        colors.current_url_text = if colors.dark { gpui::rgba(0xffffffbf) } else { gpui::rgba(0x000000bf) };
        colors.secondary_text = gpui::Rgba { a: 0.54, ..colors.current_url_text };
        colors
    }

    pub(super) fn toolbar_color(&self) -> gpui::Rgba {
        gpui::rgb(self.bars.color & 0xffffff)
    }

    fn sample_toolbar(&mut self, shown: bool, cx: &mut Context<Self>) {
        let target = self.shown_page().zip(self.session.shown_tab()).filter(|_| shown);
        let Some((page, tab)) = target else {
            if self.bars.sampled.take().is_some() {
                self.bars.generation += 1;
            }
            self.bars.color = 0xffffff;
            return;
        };
        let dark = self.page_tools.dark.contains(tab.id());
        let url = (!tab.loading).then(|| tab.url());
        if let Some((previous, address, mode)) = &self.bars.sampled
            && *previous == page
            && address.as_deref() == url
            && *mode == dark
        {
            return;
        }
        // Keep the visible document's color until the next one has painted.
        if self.bars.sampled.as_ref().is_none_or(|(id, _, _)| *id != page) {
            self.bars.color = if dark { 0x1121212 } else { 0xffffff };
        }
        self.bars.sampled = Some((page, url.map(str::to_owned), dark));
        self.bars.generation += 1;
        if url.is_none() {
            return;
        }
        self.read_toolbar_color(page, dark, false, cx);
        // A page can apply its theme just after load. Sample once more without polling.
        let generation = self.bars.generation;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(400)).await;
            this.update(cx, |this, cx| {
                if this.bars.generation == generation && this.shown_page() == Some(page) {
                    this.bars.generation += 1;
                    this.read_toolbar_color(page, dark, true, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Packed RGB and a light-ink bit, shared by the toolbar and the extension panel header.
    pub(super) fn page_top_color(
        &self,
        page: crate::engine::PageId,
        composited: bool,
    ) -> async_channel::Receiver<Option<u32>> {
        let (sender, receiver) = async_channel::bounded(1);
        if composited {
            // Automatic darkening runs after CSS. Only sample the top center of the composited page.
            self.engine.capture_region(
                page,
                [0.49, 0., 0.02, 0.01],
                Box::new(move |png| {
                    sender.try_send(png.as_deref().and_then(toolbar_pixel)).ok();
                }),
            );
        } else {
            self.engine.evaluate(
                page,
                include_str!("../../../../../Sources/Browser/Resources/OpenArcToolbarColor.js"),
                Box::new(move |answer| {
                    let color = answer.and_then(|answer| answer.parse::<u32>().ok()).filter(|v| *v <= 0x1ffffff);
                    sender.try_send(color).ok();
                }),
            );
        }
        receiver
    }

    fn read_toolbar_color(&mut self, page: crate::engine::PageId, dark: bool, settled: bool, cx: &mut Context<Self>) {
        let generation = self.bars.generation;
        let receiver = self.page_top_color(page, dark);
        cx.spawn(async move |this, cx| {
            let Ok(sample) = receiver.recv().await else { return };
            this.update(cx, |this, cx| {
                if this.bars.generation != generation
                    || this.shown_page() != Some(page)
                    || this.session.shown_tab().is_none_or(|tab| {
                        tab.loading
                            || this.page_tools.dark.contains(tab.id()) != dark
                            || this.bars.sampled.as_ref().and_then(|(_, url, _)| url.as_deref()) != Some(tab.url())
                    })
                {
                    return;
                }
                let color = sample.unwrap_or(if dark { 0x1121212 } else { 0xffffff });
                // A white canvas right after load may still be waiting for the site's theme.
                if !settled && (sample.is_none() || (color == 0xffffff && this.bars.color & 0x1000000 != 0)) {
                    return;
                }
                if this.bars.color != color {
                    this.bars.color = color;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// View ▸ Show Bookmarks Bar is on (`bookmarksBarVisible`).
    pub(super) fn shows_bookmarks_bar(&self) -> bool {
        !self.is_page_fullscreen() && prefs::flag(prefs::key::BOOKMARKS_BAR, false)
    }

    /// The top of the first bar under the window's own strip, or of the first in the window: the window's inset, at
    /// least the sidebar's padding when a bar shows (`chromeTopInset`).
    pub(super) fn bars_top(&self) -> Pixels {
        if self.strip_height() > px(0.) {
            return self.strip_height();
        }
        let edge = self.content_edge();
        if (self.shows_site_toolbar() && !self.page_toolbar()) || self.shows_bookmarks_bar() {
            edge.max(theme::SIDEBAR_OUTER_PADDING)
        } else {
            edge
        }
    }

    /// The page's top edge in the window, below the bars that show (`contentMinY`).
    pub(super) fn page_top(&self) -> Pixels {
        let bar = BAR_HEIGHT + BAR_GAP;
        self.bars_top()
            + match (self.shows_site_toolbar(), self.page_toolbar()) {
                (true, true) => PAGE_BAR_HEIGHT,
                (true, false) if !self.toolbar_in_strip() => bar,
                _ => px(0.),
            }
            + if self.shows_bookmarks_bar() { bar } else { px(0.) }
            + if self.bars.developer { px(super::developer_toolbar::HEIGHT) } else { px(0.) }
    }

    /// The bookmarks bar's top, under the toolbar when it shows.
    pub(super) fn bookmarks_bar_top(&self) -> Pixels {
        // Under tabs along the top the toolbar comes first, and the bookmarks bar follows it on the page's color.
        if self.toolbar_leads() {
            return self.bars_top() + PAGE_BAR_HEIGHT + BAR_GAP / 2.;
        }
        let above = self.shows_site_toolbar() && !self.page_toolbar() && !self.toolbar_in_strip();
        self.bars_top() + if above { BAR_HEIGHT + BAR_GAP } else { px(0.) }
    }

    /// How far the toolbar has faded in.
    pub(super) fn toolbar_opacity(&self) -> f32 {
        self.bars.toolbar.as_ref().map_or(if self.shows_site_toolbar() { 1. } else { 0. }, Animated::value)
    }

    /// How far a bar has faded in, moving it toward `shown`; the first frame takes it at once.
    fn bar_opacity(slot: &mut Option<Animated>, shown: bool, window: &mut Window) -> f32 {
        let target = if shown { 1. } else { 0. };
        let animated = slot.get_or_insert_with(|| Animated::new(target));
        if animated.target() != target {
            animated.set(target, Curve::SIDEBAR);
        }
        if animated.is_running() {
            window.request_animation_frame();
        }
        animated.value()
    }

    /// How far the bookmarks bar has faded in, moving it toward `shown`.
    pub(super) fn bookmarks_bar_opacity(&mut self, shown: bool, window: &mut Window) -> f32 {
        Self::bar_opacity(&mut self.bars.bookmarks, shown, window)
    }

    /// View ▸ Show Toolbar / Hide Toolbar (⇧⌘D).
    pub(super) fn toggle_site_toolbar(&mut self, _: &ToggleSiteToolbar, _: &mut Window, cx: &mut Context<Self>) {
        let shown = self.site_toolbar_enabled();
        if self.tabs_look().is_some() {
            // Without a toolbar the shown tab holds the address.
            let look = if shown { TabsLook::OneLine } else { TabsLook::Floating };
            prefs::set_text(prefs::key::TOP_TABS_LOOK, Some(look.value()));
        } else {
            prefs::set_flag(TOOLBAR_KEY, !shown);
        }
        if shown {
            self.end_toolbar_customization(cx);
        }
        super::windows::redraw_all(cx);
    }

    /// View ▸ Customize Toolbar…: the toolbar shows while it is customized.
    pub(super) fn customize_toolbar(&mut self, _: &CustomizeToolbar, window: &mut Window, cx: &mut Context<Self>) {
        if !self.site_toolbar_enabled() {
            self.toggle_site_toolbar(&ToggleSiteToolbar, window, cx);
        }
        self.bars.customizing = true;
        super::windows::redraw_all(cx);
    }

    pub(super) fn end_toolbar_customization(&mut self, cx: &mut Context<Self>) {
        self.bars.customizing = false;
        self.bars.drop_index = None;
        cx.notify();
    }

    /// View ▸ Show Bookmarks Bar (⇧⌘B).
    pub(super) fn toggle_bookmarks_bar(&mut self, _: &ToggleBookmarksBar, _: &mut Window, cx: &mut Context<Self>) {
        prefs::set_flag(prefs::key::BOOKMARKS_BAR, !self.shows_bookmarks_bar());
        super::windows::redraw_all(cx);
    }

    /// The shown page's link, without its tracking parameters, on the clipboard; Copy Link shows its check 1.2 s.
    pub(super) fn copy_shown_link(&mut self, cx: &mut Context<Self>) {
        let Some(url) = self.session.shown_tab().map(|tab| tab.url().to_owned()).filter(|url| !url.is_empty()) else {
            return;
        };
        if !self.copy_tab_link(&url, None, cx) {
            return;
        }
        self.note_toolbar_copy(&url, cx);
        self.link_copied = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(1200)).await;
            this.update(cx, |this, cx| {
                this.link_copied = None;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// The toolbar's items as they show now: the pinned extensions' place only with something in it (or while
    /// customizing), and given at the end to the plugins' buttons when the toolbar has none.
    fn shown_toolbar_items(&self, plugins: usize) -> Vec<String> {
        let customizing = self.bars.customizing;
        let configured = layout_items(self.sidebar_on_right);
        let has_slot = configured.iter().any(|item| item == PINNED_EXTENSIONS);
        let extras = self.pinned_extensions.len() + plugins;
        let mut items: Vec<String> =
            configured.into_iter().filter(|item| customizing || item != PINNED_EXTENSIONS || extras > 0).collect();
        if !has_slot && plugins > 0 && !customizing {
            items.push(PINNED_EXTENSIONS.to_owned());
        }
        items
    }

    /// The toolbar along `left`..`left + width` at the bars' top, or nothing once it has faded out.
    pub(super) fn render_site_toolbar(
        &mut self,
        left: Pixels,
        width: Pixels,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let shown = self.shows_site_toolbar();
        let adaptive = self.page_toolbar();
        self.sample_toolbar(shown && adaptive, cx);
        if !shown && self.tabs_on_top() {
            // The tabs already stand where it would fade out.
            self.bars.toolbar = Some(Animated::new(0.));
        }
        let opacity = Self::bar_opacity(&mut self.bars.toolbar, shown, window);
        if !shown && opacity == 0. {
            self.bars.laid_out.clear();
            if self.bars.customizing {
                self.bars.customizing = false;
            }
            return None;
        }
        let in_strip = self.has_strip() && !self.tabs_on_top() && !adaptive;
        let top = if self.toolbar_leads() {
            self.bars_top()
        } else if adaptive {
            self.page_top() - PAGE_BAR_HEIGHT
        } else if in_strip {
            (self.strip_height() - BAR_HEIGHT) / 2.
        } else {
            self.bars_top()
        };
        // In the window's own strip the toolbar takes the title's place, up to the window's buttons.
        let (left, width) = if in_strip { self.strip_span(left, window) } else { (left, width) };
        let colors = self.page_bar_theme();
        let theme = if adaptive { &colors } else { theme };
        let customizing = self.bars.customizing;
        let plugin_buttons = crate::plugins::toolbar_buttons(cx);
        let mut items = self.shown_toolbar_items(plugin_buttons.len());
        let mut translation = if customizing { None } else { self.translate_button_element(false, theme, window, cx) };
        if translation.is_some() {
            let index = items.iter().position(|item| item == "siteControls").unwrap_or(items.len());
            items.insert(index, "translation".into());
        }
        let has_slot = stored_items().iter().any(|item| item == PINNED_EXTENSIONS);
        let shown_extensions = if has_slot { self.pinned_extensions.len() } else { 0 };
        let style = ButtonStyle::toolbar(theme, adaptive);
        let size = f32::from(style.width());
        let spacing = spacing(adaptive);
        let padding = padding(adaptive);
        let slots = shown_extensions + plugin_buttons.len();
        let extensions_width =
            (slots as f32 * size + slots.saturating_sub(1) as f32 * spacing).max(if customizing { size } else { 0. });
        let fixed: f32 = items
            .iter()
            .map(|item| match item.as_str() {
                "address" | FLEXIBLE_SPACE => 0.,
                PINNED_EXTENSIONS => extensions_width,
                _ => size,
            })
            .sum();
        let gaps = spacing * items.len().saturating_sub(1) as f32;
        // The Chat button stays at the far end, past every item, and is not one of them.
        let shows_chat = self.shows_chat_button(cx) && !customizing;
        let chat_width = if shows_chat { size + spacing } else { 0. };
        let length = f32::from(width) - chat_width;
        let free = (length - padding * 2. - fixed - gaps).max(0.);
        let has_flexible = items.iter().any(|item| item == FLEXIBLE_SPACE);
        let address_width = if has_flexible { free.min(ADDRESS_MAXIMUM) } else { free };
        let widths = items
            .iter()
            .map(|item| match item.as_str() {
                FLEXIBLE_SPACE => None,
                "address" => Some(address_width as f64),
                PINNED_EXTENSIONS => Some(extensions_width as f64),
                _ => Some(size as f64),
            })
            .collect();
        let mut spans = if adaptive {
            openarc_core::toolbar::page_toolbar_spans(
                items.clone(),
                length as f64,
                self.toolbar_title_width(window),
                extensions_width as f64,
            )
        } else {
            toolbar_spans(
                widths,
                spacing as f64,
                padding as f64,
                length as f64,
                if customizing { FLEXIBLE_MINIMUM as f64 } else { 0. },
            )
        };
        // Paired controls already have their internal order adjusted in layout_items.
        if self.sidebar_on_right {
            for span in &mut spans {
                span.start = f64::from(f32::from(width)) - span.start - span.width;
            }
        }
        let height = if adaptive { PAGE_BAR_HEIGHT } else { BAR_HEIGHT };
        let offset = (height - style.size) / 2.;
        self.bars.laid_out = items
            .iter()
            .zip(&spans)
            .map(|(item, span)| {
                (
                    item.clone(),
                    gpui::Bounds::new(
                        point(left + px(span.start as f32), top + offset),
                        gpui::size(px(span.width as f32), style.size),
                    ),
                )
            })
            .collect();
        let mut children: Vec<AnyElement> = Vec::new();
        for (item, span) in items.iter().zip(&spans) {
            let x = px(span.start as f32);
            let item_width = px(span.width as f32);
            match item.as_str() {
                FLEXIBLE_SPACE => {}
                PINNED_EXTENSIONS => {
                    let step = style.width() + px(spacing);
                    let pinned = if has_slot { self.pinned_extensions.clone() } else { Vec::new() };
                    for (index, extension) in pinned.into_iter().enumerate() {
                        children.push(
                            self.toolbar_extension_button(extension, theme, window, cx)
                                .absolute()
                                .left(x + step * index as f32)
                                .top(offset)
                                .into_any_element(),
                        );
                    }
                    for (index, button) in plugin_buttons.iter().cloned().enumerate() {
                        let id: gpui::SharedString =
                            format!("browser.plugin.toolbar.{}.{}", button.plugin, button.id).into();
                        let tip = self.button_tooltip(id.clone(), TooltipContent::new(button.title.clone()), cx);
                        children.push(
                            chrome_button_hovered(
                                id.clone(),
                                &button.symbol,
                                style,
                                PressEffect::Compress,
                                true,
                                theme,
                                window,
                                cx,
                                tip,
                            )
                            .child(tooltip::anchor(&self.tooltips.anchors, id.clone()))
                            .role(Role::Button)
                            .accessibility_id(id)
                            .aria_label(button.title.clone())
                            .absolute()
                            .left(x + step * (shown_extensions + index) as f32)
                            .top(offset)
                            .opacity(if customizing { 0. } else { 1. })
                            .on_click(move |_, _, cx| {
                                crate::plugins::run_from_window(&button.plugin, &button.command, None, cx);
                            })
                            .into_any_element(),
                        );
                    }
                }
                "address" => children.push(self.toolbar_address(x, offset, item_width, theme, window, cx)),
                "translation" => {
                    if let Some(button) = translation.take() {
                        children.push(button.absolute().left(x).top(offset).into_any_element());
                    }
                }
                _ => {
                    if let Some(button) = self.toolbar_button(item, theme, window, cx) {
                        children.push(button.absolute().left(x).top(offset).into_any_element());
                    }
                }
            }
        }
        if shows_chat {
            children.push(
                self.toolbar_chat_button(style, theme, window, cx)
                    .absolute()
                    .left(self.from_sidebar_edge(width - px(padding + size), px(size), width))
                    .top(offset)
                    .into_any_element(),
            );
        }
        let overlay = customizing.then(|| self.render_toolbar_overlay(left, top, theme, cx));
        Some(
            div()
                .id("browser.site-toolbar")
                .accessibility_id("browser.site-toolbar")
                .absolute()
                .left(left)
                .top(top)
                .w(width)
                .h(height)
                .when(adaptive, |bar| {
                    bar.when(!self.windows.fills_screen, |bar| bar.rounded_t(theme::CONTENT_RADIUS))
                        .bg(self.toolbar_color())
                        .child(
                            div().absolute().bottom_0().w_full().h(px(1. / window.scale_factor())).bg(if theme.dark {
                                gpui::rgba(0xffffff29)
                            } else {
                                gpui::rgba(0x00000029)
                            }),
                        )
                })
                .opacity(opacity)
                // The toolbar's empty places drag the window, as AppKit's toolbar view does.
                .window_control_area(WindowControlArea::Drag)
                .on_mouse_down(
                    gpui::MouseButton::Right,
                    cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.show_toolbar_menu(event.position, window, cx);
                    }),
                )
                // Windows would open its own menu for the window here.
                .on_mouse_up(gpui::MouseButton::Right, |_, _, cx| cx.stop_propagation())
                .child(window_drag::area(BarPress::Drag))
                .children(children)
                .children(overlay)
                .into_any_element(),
        )
    }

    pub(super) fn toolbar_chat_button(
        &self,
        style: ButtonStyle,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let id = "browser.site.chat";
        let tip = self.button_tooltip(id, TooltipContent::new(ts("browser.menu.show_chat")).keys(&["⌘", "B"]), cx);
        chrome_button_hovered(id, "text.bubble", style, PressEffect::Compress, true, theme, window, cx, tip)
            .child(tooltip::anchor(&self.tooltips.anchors, id.into()))
            .role(Role::Button)
            .accessibility_id(id)
            .aria_label(crate::ui::settings::strings::t("browser.menu.show_chat"))
            .on_click(cx.listener(|this, _, window, cx| this.toggle_chat(window, cx)))
    }

    pub(super) fn toolbar_title(&self) -> String {
        let full = prefs::flag(prefs::key::TOOLBAR_FULL_URL, false);
        let tab = self.session.shown_tab();
        match tab {
            Some(tab) if crate::easels::easel_id(tab.url()).is_some() || crate::notes::note_id(tab.url()).is_some() => {
                tab.display_title()
            }
            Some(tab) if full => openarc_core::web::display::url_full_display_string(tab.url().to_owned())
                .unwrap_or_else(|| tab.display_url()),
            Some(tab) => tab.display_url(),
            None => t("browser.tab.new"),
        }
    }

    /// The width of a line of the address's text.
    fn address_text_width(&self, text: &str, window: &Window) -> Pixels {
        let run = gpui::TextRun {
            len: text.len(),
            font: gpui::Font {
                family: theme::ui_font_family().into(),
                weight: gpui::FontWeight::MEDIUM,
                ..window.text_style().font()
            },
            color: gpui::black(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        window.text_system().shape_line(text.to_owned().into(), TITLE_SIZE, &[run], None).width
    }

    fn toolbar_title_width(&self, window: &Window) -> f64 {
        let width = self.address_text_width(&self.toolbar_title(), window);
        let danger = self
            .session
            .shown_tab()
            .is_some_and(|tab| self.tab_security(tab.id()) == openarc_core::web::security::CorePageSecurity::Dangerous);
        f32::from(width) as f64 + if danger { 44. } else { 2. }
    }

    /// The address button: the page's address centered, too long a one cut by `page_link::fit_address`. A press
    /// opens the command bar on the page, a drag hands out its link, and its menu is the toolbar's.
    fn toolbar_address(
        &mut self,
        x: Pixels,
        offset: Pixels,
        width: Pixels,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let adaptive = self.page_toolbar();
        let height = ButtonStyle::toolbar(theme, adaptive).size;
        let tab = self.session.shown_tab();
        let text = self.toolbar_title();
        let has_tab = tab.is_some();
        let dangerous = tab
            .is_some_and(|tab| self.tab_security(tab.id()) == openarc_core::web::security::CorePageSecurity::Dangerous);
        let leading = if adaptive { px(0.) } else { theme::CURRENT_URL_TEXT_LEADING };
        let lock = dangerous.then(|| symbol("lock.slash.fill", 11., Weight::Semibold));
        let lock_width = lock.as_ref().map_or(px(0.), |lock| lock.size.width + LOCK_GAP);
        let room = width - leading * 2. - lock_width;
        let url = tab.map(|tab| tab.url()).unwrap_or_default();
        let address = page_link::fit_address(url, text.clone(), |text| self.address_text_width(text, window) <= room);
        div()
            .id("browser.site-toolbar.url")
            .role(Role::Button)
            .accessibility_id("browser.site-toolbar.url")
            .aria_label(if dangerous {
                format!("{}, {text}", t("browser.site_control.not_secure"))
            } else {
                text.clone()
            })
            .absolute()
            .left(x)
            .top(offset)
            .w(width)
            .h(height)
            .when(!adaptive, |button| button.rounded(theme::row_radius()).bg(theme.current_url_row))
            .when(adaptive && has_tab && width > px(0.), |button| {
                // Paint past the title without moving it or taking clicks from Copy Link.
                let hover = gpui::Rgba { a: 0.11, ..theme.current_url_text };
                button.group("toolbar-address").child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(px(-6.))
                        .right(px(-6.))
                        .rounded(px(5.))
                        .group_hover("toolbar-address", move |style| style.bg(hover)),
                )
            })
            .child(tooltip::anchor(&self.tooltips.anchors, "browser.site-toolbar.url".into()))
            .when(has_tab, |button| {
                Self::page_link_drag(
                    button
                        .when(!adaptive, |button| button.hover(|style| style.bg(theme.current_url_row_hover)))
                        .on_click(cx.listener(|this, _, window, cx| {
                            if this.page_toolbar() {
                                this.open_location(&super::OpenLocation, window, cx)
                            } else {
                                this.open_location_from_address(CommandBarAnchor::Toolbar, window, cx)
                            }
                        })),
                    cx,
                )
            })
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.show_toolbar_menu(event.position, window, cx);
                }),
            )
            .child(
                div()
                    .absolute()
                    .left(leading)
                    .right(leading)
                    .top((height - TITLE_LINE_HEIGHT) / 2.)
                    .h(TITLE_LINE_HEIGHT)
                    .flex()
                    .justify_center()
                    .items_center()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .children(lock.map(|lock| {
                        svg()
                            .path(lock.path)
                            .flex_none()
                            .w(lock.size.width)
                            .h(lock.size.height)
                            .mr(LOCK_GAP)
                            .text_color(theme::system_red(theme.dark))
                    }))
                    .child(
                        address
                            .label()
                            .text_size(TITLE_SIZE)
                            .when(adaptive, |label| label.font_weight(gpui::FontWeight::MEDIUM))
                            .line_height(TITLE_LINE_HEIGHT)
                            .text_color(theme.current_url_text),
                    ),
            )
            .into_any_element()
    }

    /// One of the toolbar's buttons: Back, Forward, Reload or Stop, Copy Link, Split View, the site control center or
    /// a command.
    pub(super) fn toolbar_button(
        &mut self,
        item: &str,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Stateful<gpui::Div>> {
        let style = ButtonStyle::toolbar(theme, self.site_toolbar_enabled() && self.page_toolbar());
        let tab = self.session.shown_tab();
        let has_tab = tab.is_some();
        let customizing = self.bars.customizing;
        let (id, symbol_name, effect, enabled, label, tip): (
            gpui::SharedString,
            String,
            PressEffect,
            bool,
            String,
            TooltipContent,
        ) = match item {
            "back" => {
                let enabled = tab.is_some_and(|tab| tab.can_go_back);
                let tip = TooltipContent {
                    keys: vec!["⌘".into(), "[".into()],
                    ..TooltipContent::new(ts("browser.navigation.back"))
                };
                (
                    "browser.site.back".into(),
                    "arrow.backward".into(),
                    PressEffect::Left,
                    enabled,
                    crate::ui::settings::t("browser.context.back").into(),
                    tip,
                )
            }
            "forward" => {
                let enabled = tab.is_some_and(|tab| tab.can_go_forward);
                let tip = TooltipContent {
                    keys: vec!["⌘".into(), "]".into()],
                    ..TooltipContent::new(ts("browser.navigation.forward"))
                };
                let id = "browser.site.forward".into();
                (
                    id,
                    "arrow.forward".into(),
                    PressEffect::Right,
                    enabled,
                    crate::ui::settings::t("browser.context.forward").into(),
                    tip,
                )
            }
            "reload" => {
                let stop = self.shows_stop();
                let tip = if stop {
                    TooltipContent::new(ts("browser.navigation.stop_loading"))
                } else {
                    TooltipContent {
                        keys: vec!["⌘".into(), "R".into()],
                        ..TooltipContent::new(ts("browser.navigation.refresh"))
                    }
                };
                let (symbol_name, effect) = if stop {
                    ("xmark", PressEffect::Compress)
                } else {
                    ("arrow.clockwise", PressEffect::RotateClockwise)
                };
                let label = if stop { ts("browser.navigation.stop_loading") } else { ts("browser.context.reload") };
                ("browser.site.reload".into(), symbol_name.into(), effect, has_tab, label.into(), tip)
            }
            "copyLink" => {
                let symbol_name = if self.link_copied.is_some() { "checkmark" } else { "link" };
                let tip = TooltipContent::new(ts("browser.tab.copy_link_action")).keys(&["⇧", "⌘", "C"]);
                (
                    "browser.site.copy-url".into(),
                    symbol_name.into(),
                    PressEffect::Compress,
                    has_tab,
                    crate::ui::settings::t("browser.tab.copy_link_action").into(),
                    tip,
                )
            }
            "splitView" => {
                let enabled = self.shown_split().is_some() || self.menu_state_can_add_split();
                let title = t("browser.split.button");
                let tip = TooltipContent::new(title.clone());
                let id = "browser.site.split-view".into();
                (id, "rectangle.split.2x1".into(), PressEffect::Compress, enabled, title, tip)
            }
            "siteControls" => {
                let tip = TooltipContent::new(ts("browser.site_control_center.action"));
                let id = "browser.site.controls".into();
                (
                    id,
                    "drawn.site-controls".into(),
                    PressEffect::Compress,
                    has_tab,
                    crate::ui::settings::t("browser.site_control_center.action").into(),
                    tip,
                )
            }
            command => {
                let id = command.strip_prefix("command:")?;
                let symbol_name = toolbar_symbol(command.to_owned()).unwrap_or_else(|| "command".to_owned());
                let bookmarked = id == "toggleBookmark" && self.shown_page_bookmarked();
                let title = item_title(command);
                let tip = TooltipContent::new(title.clone());
                let enabled = command_action(id).is_some();
                let symbol_name = if bookmarked { "star.fill".to_owned() } else { symbol_name };
                (
                    format!("browser.toolbar.command.{id}").into(),
                    symbol_name,
                    PressEffect::Compress,
                    enabled,
                    title,
                    tip,
                )
            }
        };
        let selected = match item {
            "splitView" => self.shown_split().is_some(),
            "command:toggleBookmark" => self.shown_page_bookmarked(),
            "siteControls" => self.site_controls.is_open(),
            _ => false,
        };
        let style = if selected { ButtonStyle { foreground: theme.primary_text, ..style } } else { style };
        let tip_handler = self.button_tooltip(id.clone(), tip, cx);
        // While the toolbar is customized no item acts, and each keeps the look it had.
        let looks_enabled = enabled;
        let enabled = enabled && !customizing;
        let item = item.to_owned();
        Some(
            chrome_button_hovered(
                id.clone(),
                &symbol_name,
                style,
                effect,
                looks_enabled,
                theme,
                window,
                cx,
                tip_handler,
            )
            .child(tooltip::anchor(&self.tooltips.anchors, id.clone()))
            .role(Role::Button)
            .accessibility_id(id)
            .aria_label(label)
            .when(enabled, |button| {
                let aux_item = item.clone();
                button
                    .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                        cx.stop_propagation();
                        // Back, Forward and Reload take Command and the middle button as the sidebar's do.
                        match item.as_str() {
                            "back" | "forward" => this.navigation_button_clicked(item == "back", event, window, cx),
                            "reload" => this.reload_button_clicked(event, window, cx),
                            _ => this.press_toolbar_item(&item, window, cx),
                        }
                    }))
                    .when(matches!(aux_item.as_str(), "back" | "forward"), |button| {
                        button.on_aux_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                            this.navigation_button_clicked(aux_item == "back", event, window, cx)
                        }))
                    })
            }),
        )
    }

    fn press_toolbar_item(&mut self, item: &str, window: &mut Window, cx: &mut Context<Self>) {
        match item {
            "back" => self.go_back(&GoBack, window, cx),
            "forward" => self.go_forward(&GoForward, window, cx),
            "reload" => self.reload(&Reload, window, cx),
            "copyLink" => self.copy_shown_link(cx),
            "siteControls" => self.toggle_site_controls(window, cx),
            "splitView" => {
                if let Some((_, bounds)) = self.bars.laid_out.iter().find(|(item, _)| item == "splitView") {
                    let at = point(bounds.origin.x, bounds.bottom() + px(4.));
                    self.show_toolbar_split_menu(at, window, cx);
                }
            }
            command => {
                if let Some(action) = command.strip_prefix("command:").and_then(command_action) {
                    window.dispatch_action(action, cx);
                }
            }
        }
    }

    fn menu_state_can_add_split(&self) -> bool {
        self.session
            .shown_tab()
            .is_some_and(|tab| self.session.split_panes(tab.id()).len() < openarc_core::split_view::MAXIMUM_PANES)
    }

    /// A pinned extension's button in the toolbar: its icon, its popup on a press and its menu on a right click.
    pub(super) fn toolbar_extension_button(
        &self,
        extension: crate::extensions::Extension,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let id: gpui::SharedString = format!("browser.extensions.pinned.{}", extension.id).into();
        let tip = self.button_tooltip(id.clone(), TooltipContent::new(extension.name.clone()), cx);
        let icon = extension_icon(extension.icon.clone(), theme);
        let style = ButtonStyle::toolbar(theme, self.site_toolbar_enabled() && self.page_toolbar());
        let open = extension.id.clone();
        let menu = extension.id.clone();
        let customizing = self.bars.customizing;
        chrome_button_with_icon(
            id.clone(),
            ButtonIcon::Custom(icon),
            style,
            PressEffect::Compress,
            true,
            theme,
            window,
            cx,
            tip,
        )
        .role(Role::Button)
        .accessibility_id(id.clone())
        .aria_label(extension.name.clone())
        .opacity(if customizing { 0. } else { 1. })
        .child(tooltip::anchor(&self.tooltips.anchors, id))
        .on_mouse_down(gpui::MouseButton::Right, {
            cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                cx.stop_propagation();
                this.show_extension_menu(&menu, event.position, window, cx);
            })
        })
        .on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            this.extension_button_clicked(&open, window, cx);
        }))
    }

    /// The address's and the toolbar's menu, item for item as `BrowserSiteControlsNSView.urlMenu` in the toolbar.
    pub(super) fn show_toolbar_menu(
        &mut self,
        position: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use openarc_native::{MenuItem, modifiers};
        #[derive(Clone, Copy)]
        enum Choice {
            Copy,
            Capture,
            CaptureFullPage,
            CapturePortrait,
            ToggleToolbar,
            FullUrl,
            ToggleBookmarksBar,
            Customize,
            None,
        }
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        let this_can_capture = super::area_capture::AreaCaptureHost::can_capture_area(self);
        let tab = self.session.shown_tab();
        let has_tab = tab.is_some();
        let mut share = MenuItem::new(t("browser.tab.share_action"), has_tab);
        if let Some(tab) = tab {
            share.share = Some((tab.url().to_owned(), tab.display_title()));
        }
        let toolbar = self.shows_site_toolbar();
        let full = prefs::flag(prefs::key::TOOLBAR_FULL_URL, false);
        let mut items = vec![
            (
                MenuItem::new(t("browser.tab.copy_url_action"), has_tab)
                    .shortcut("c", modifiers::COMMAND | modifiers::SHIFT),
                Choice::Copy,
            ),
            (share, Choice::None),
            (MenuItem::new(item_title("command:captureArea"), has_tab), Choice::Capture),
            (MenuItem::new(t("browser.site.capture_full_page"), has_tab), Choice::CaptureFullPage),
            (MenuItem::new(item_title("command:capturePortrait"), this_can_capture), Choice::CapturePortrait),
            (MenuItem::separator(), Choice::None),
            (
                MenuItem::new(
                    t(if toolbar { "browser.site.show_in_sidebar" } else { "browser.site.show_as_toolbar" }),
                    true,
                ),
                Choice::ToggleToolbar,
            ),
        ];
        if toolbar {
            items.push((
                MenuItem::new(
                    t(if full { "browser.site.hide_full_url" } else { "browser.site.show_full_url" }),
                    has_tab,
                ),
                Choice::FullUrl,
            ));
        }
        items.push((MenuItem::separator(), Choice::None));
        let bar = self.shows_bookmarks_bar();
        items.push((
            MenuItem::new(
                t(if bar {
                    "browser.bookmarks.hide_bar_action"
                } else {
                    "browser.settings.content.show_bookmarks_bar"
                }),
                true,
            )
            .shortcut("b", modifiers::COMMAND | modifiers::SHIFT),
            Choice::ToggleBookmarksBar,
        ));
        if toolbar {
            items.push((MenuItem::new(t("browser.menu.customize_toolbar"), true), Choice::Customize));
        }
        cx.spawn_in(window, async move |this, cx| {
            let menu: Vec<MenuItem> = items.iter().map(|(item, _)| item.clone()).collect();
            let Some(chosen) = anchor.show(cx, position, &menu).await else { return };
            let choice = items[chosen].1;
            this.update_in(cx, |this, window, cx| match choice {
                Choice::Copy => this.copy_shown_link(cx),
                Choice::Capture => window.dispatch_action(Box::new(super::CaptureArea), cx),
                Choice::CaptureFullPage => this.capture_full_page(window, cx),
                Choice::CapturePortrait => {
                    this.capture_in_portrait_mode(&super::CaptureInPortraitMode, window, cx);
                }
                Choice::ToggleToolbar => this.toggle_site_toolbar(&ToggleSiteToolbar, window, cx),
                Choice::FullUrl => {
                    prefs::set_flag(prefs::key::TOOLBAR_FULL_URL, !full);
                    super::windows::redraw_all(cx);
                }
                Choice::ToggleBookmarksBar => this.toggle_bookmarks_bar(&ToggleBookmarksBar, window, cx),
                Choice::Customize => this.customize_toolbar(&CustomizeToolbar, window, cx),
                Choice::None => {}
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn show_toolbar_split_menu(
        &mut self,
        position: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::session::SplitInsertion::{After, Before};
        use openarc_core::sync::model::CoreTabSplitOrientation;
        use openarc_core::sync::model::CoreTabSplitOrientation::{Horizontal, Vertical};
        use openarc_native::{MenuItem, modifiers};
        #[derive(Clone, Copy)]
        enum Choice {
            Add,
            Place(crate::session::SplitInsertion, CoreTabSplitOrientation),
            Move(isize),
            Expand,
            SeparateTab,
            Orientation,
            SeparateAll,
            Close,
            None,
        }
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        let Some(shown) = self.session.shown_tab().map(|tab| tab.id().to_owned()) else { return };
        let direction = |key: &str, image: &str, insertion, orientation, enabled| {
            (MenuItem::new(t(key), enabled).symbol(image), Choice::Place(insertion, orientation))
        };
        let (items, index) = if let Some(group) = self.shown_split() {
            let vertical = group.orientation == Vertical;
            let index = group.tab_ids.iter().position(|id| *id == shown).unwrap_or(0);
            let can_add = group.tab_ids.len() < openarc_core::split_view::MAXIMUM_PANES;
            let expanded = self.expanded_split_pane.as_deref() == Some(shown.as_str());
            let items = vec![
                (
                    MenuItem::new(t("browser.menu.add_split_view"), can_add)
                        .shortcut("=", modifiers::COMMAND | modifiers::CONTROL),
                    Choice::Add,
                ),
                (
                    MenuItem::new(
                        t(if vertical { "browser.split.move_up" } else { "browser.split.move_left" }),
                        index > 0,
                    ),
                    Choice::Move(-1),
                ),
                (
                    MenuItem::new(
                        t(if vertical { "browser.split.move_down" } else { "browser.split.move_right" }),
                        index + 1 < group.tab_ids.len(),
                    ),
                    Choice::Move(1),
                ),
                if vertical {
                    direction("browser.split.add_bottom", "SplitBottom", After, Vertical, can_add)
                } else {
                    direction("browser.split.add_right", "SplitRight", After, Horizontal, can_add)
                },
                if vertical {
                    direction("browser.split.add_top", "SplitTop", Before, Vertical, can_add)
                } else {
                    direction("browser.split.add_left", "SplitLeft", Before, Horizontal, can_add)
                },
                (
                    MenuItem::new(
                        t(if expanded {
                            "browser.menu.show_all_split_panes"
                        } else {
                            "browser.menu.expand_current_split"
                        }),
                        true,
                    ),
                    Choice::Expand,
                ),
                (MenuItem::separator(), Choice::None),
                (MenuItem::new(t("browser.split.separate_tab"), true), Choice::SeparateTab),
                (
                    MenuItem::new(
                        t(if vertical {
                            "browser.split.convert_to_horizontal"
                        } else {
                            "browser.split.convert_to_vertical"
                        }),
                        true,
                    ),
                    Choice::Orientation,
                ),
                (MenuItem::new(t("browser.split.separate_all_tabs"), true), Choice::SeparateAll),
                (MenuItem::separator(), Choice::None),
                (MenuItem::new(t("browser.menu.close_split_pane"), true), Choice::Close),
            ];
            (items, index)
        } else {
            (
                vec![
                    direction("browser.split.add_right", "SplitRight", After, Horizontal, true),
                    direction("browser.split.add_left", "SplitLeft", Before, Horizontal, true),
                    (MenuItem::separator(), Choice::None),
                    direction("browser.split.add_top", "SplitTop", Before, Vertical, true),
                    direction("browser.split.add_bottom", "SplitBottom", After, Vertical, true),
                ],
                0,
            )
        };
        cx.spawn_in(window, async move |this, cx| {
            let menu: Vec<MenuItem> = items.iter().map(|(item, _)| item.clone()).collect();
            let Some(chosen) = anchor.show(cx, position, &menu).await else { return };
            let choice = items[chosen].1;
            this.update_in(cx, |this, window, cx| match choice {
                Choice::Add => window.dispatch_action(Box::new(super::AddSplitView), cx),
                Choice::Place(insertion, orientation) => this.add_split_at(insertion, orientation, window, cx),
                Choice::Move(by) => {
                    let to = index.saturating_add_signed(by);
                    if this.session.move_split_pane(&shown, to) {
                        this.schedule_save(cx);
                        cx.notify();
                    }
                }
                Choice::Expand => window.dispatch_action(Box::new(super::ExpandCurrentSplit), cx),
                Choice::SeparateTab => window.dispatch_action(Box::new(super::SeparateFromSplit), cx),
                Choice::Orientation => window.dispatch_action(Box::new(super::ToggleSplitOrientation), cx),
                Choice::SeparateAll => window.dispatch_action(Box::new(super::SeparateSplit), cx),
                Choice::Close => window.dispatch_action(Box::new(super::CloseSplitPane), cx),
                Choice::None => {}
            })
            .ok();
        })
        .detach();
    }

    /// Bookmarks ▸ the star: the shown page bookmarked, or no longer.
    pub(super) fn toggle_bookmark(&mut self, _: &ToggleBookmark, _: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.session.shown_tab() else { return };
        let (url, title) = (tab.url().to_owned(), tab.display_title());
        if url.is_empty() {
            return;
        }
        let Some(store) = crate::bookmarks::store(self.session.window_profile()) else { return };
        let (changed, key) = if store.contains_bookmark(url.clone()) {
            (store.remove_bookmark(url), "browser.toast.bookmark_removed")
        } else {
            (store.add_bookmark(title, url), "browser.toast.bookmark_added")
        };
        if changed {
            self.show_page_tool_note(crate::ui::settings::t(key), cx);
        }
        self.bars.bookmarks_bar.invalidate();
        super::windows::redraw_all(cx);
    }

    /// Whether the shown page is among the bookmarks.
    pub(super) fn shown_page_bookmarked(&mut self) -> bool {
        let Some(url) = self.session.shown_tab().map(|tab| tab.url().to_owned()).filter(|url| !url.is_empty()) else {
            return false;
        };
        self.bars.bookmarks_bar.bookmarked(self.session.window_profile(), &url)
    }

    /// Where a toolbar item shows in the window, while the toolbar shows it.
    pub(super) fn toolbar_item_bounds(&self, item: &str) -> Option<gpui::Bounds<Pixels>> {
        if !self.shows_site_toolbar() && self.tabs_look() != Some(TabsLook::OneLine) {
            return None;
        }
        self.bars.laid_out.iter().find(|(laid, _)| laid == item).map(|(_, bounds)| *bounds)
    }

    /// The actions of the bars, on the window's root.
    pub(super) fn bar_actions(root: gpui::Stateful<gpui::Div>, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        root.on_action(cx.listener(Self::toggle_site_toolbar))
            .on_action(cx.listener(Self::customize_toolbar))
            .on_action(cx.listener(Self::toggle_bookmarks_bar))
            .on_action(cx.listener(Self::toggle_bookmark))
    }
}

fn toolbar_pixel(png: &[u8]) -> Option<u32> {
    use image::GenericImageView as _;
    let bitmap = image::load_from_memory_with_format(png, image::ImageFormat::Png).ok()?;
    let [r, g, b, a] = bitmap.get_pixel(bitmap.width() / 2, bitmap.height() / 2).0.map(u32::from);
    let ink = u32::from(299 * r + 587 * g + 114 * b < 150_000);
    (a >= 253).then_some((ink << 24) | (r << 16) | (g << 8) | b)
}

#[cfg(test)]
mod tests {
    use super::toolbar_pixel;

    #[test]
    fn rendered_toolbar_sample_includes_contrasting_ink() {
        for (pixel, expected) in [
            ([18, 18, 18, 255], Some(0x1121212)),
            ([255, 255, 255, 255], Some(0xffffff)),
            ([13, 17, 32, 255], Some(0x10d1120)),
            ([0, 0, 0, 0], None),
        ] {
            let mut png = std::io::Cursor::new(Vec::new());
            let mut bitmap = image::RgbaImage::new(5, 3);
            bitmap.put_pixel(2, 1, image::Rgba(pixel));
            bitmap.write_to(&mut png, image::ImageFormat::Png).unwrap();
            assert_eq!(toolbar_pixel(png.get_ref()), expected);
        }
        assert_eq!(toolbar_pixel(b""), None);
    }
}
