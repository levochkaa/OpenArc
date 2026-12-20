//! Share Space…, Share Folder… and adding a shared Space or folder from its link, as the Mac app's
//! `BrowserShareFlowController` asks in the window: the questions, the server calls and the link copied.

mod split;

use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{App, Context, Window};
use openarc_core::{
    import::sidebar::CoreImportedSidebar,
    share::{CoreShareNode, imported_folder, imported_space},
};

use super::BrowserWindow;
use crate::{
    account,
    session::{ProfileChoice, ShareNode},
    share::{ShareCollection, ShareError, ShareItem, ShareKind, ShareServer, SharedContent},
    ui::settings::strings::{t, tf},
};

/// Keep the destination of the share until the person clicks Open Link.
pub(super) struct PublishedLink {
    destination: split::Destination,
    url: String,
}

fn copied_link_key(kind: Option<ShareKind>) -> &'static str {
    match kind {
        Some(ShareKind::Easel) => "browser.toast.copied_easel_url",
        Some(ShareKind::Boost) => "browser.toast.copied_boost_url",
        Some(ShareKind::Folder) => "browser.toast.copied_folder_url",
        _ => "browser.toast.copied_shared_url",
    }
}

/// One share at a time across the app, as the Mac app's single flow controller allows.
static BUSY: AtomicBool = AtomicBool::new(false);

/// A tab's favicon in a shared link, and a symbol icon's picture, in pixels a side (`faviconSide`, `iconSide`).
const FAVICON_SIDE: u32 = 32;
const ICON_SIDE: u32 = 64;

/// The address a page the engine opened starts its tab with. A shared Space's link (`openarc://share/<id>`) and a
/// web sign-in's callback go to the app and never load, so their page stays blank, and so does its tab, as the Mac
/// app's tab follows the page there.
pub(crate) fn opened_page_address(url: &str) -> &str {
    let handed_over =
        openarc_core::share::link_id(url).is_some() || url.to_ascii_lowercase().starts_with("openarc-auth:");
    if handed_over { "about:blank" } else { url }
}

impl BrowserWindow {
    /// The engine took `url` from `page` instead of loading it: a tab that was opened at it shows a blank page, as
    /// its page never left one, where the Mac app's tab follows the page.
    pub(crate) fn page_handed_over(&mut self, page: crate::engine::PageId, url: &str, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs_by_page.get(&page).cloned() else { return };
        if self.session.tab(&tab).is_some_and(|known| known.url() == url) {
            self.session.reset_url_to_blank(&tab);
            self.schedule_save(cx);
            cx.notify();
        }
    }
}

/// The text of a share call's failure (`BrowserShareStore.message(for:)`).
fn message(error: &ShareError) -> String {
    match error {
        ShareError::SignedOut => t("browser.share.signed_out"),
        ShareError::NotFound => t("browser.share.not_found"),
        ShareError::SplitUnavailable => t("browser.share.split.unavailable"),
        ShareError::InvalidSplit => t("browser.share.split.invalid"),
        ShareError::TooManyRequests(message) | ShareError::Rejected(message) | ShareError::Server(message) => {
            message.clone().unwrap_or_else(|| t("browser.share.failed.detail"))
        }
        ShareError::Unreachable => t("browser.share.failed.detail"),
    }
}

/// A server from before Easel and Boost links refuses their kind: the title that says sharing them is not there
/// yet (`isUnsupportedKind`).
fn unsupported_kind(kind: Option<ShareKind>, error: &ShareError) -> Option<String> {
    if kind == Some(ShareKind::Split) && matches!(error, ShareError::SplitUnavailable) {
        return Some(t("browser.share.split.unavailable"));
    }
    let ShareError::Rejected(Some(message)) = error else { return None };
    if !message.starts_with("kind") {
        return None;
    }
    match kind? {
        ShareKind::Easel => Some(t("browser.share.unavailable.easel")),
        ShareKind::Boost => Some(t("browser.share.unavailable.boost")),
        ShareKind::Split => Some(t("browser.share.split.unavailable")),
        _ => None,
    }
}

/// "1 tab", "7 tabs" (`shareTabCount`).
fn tab_count(count: usize) -> String {
    if count == 1 { t("browser.share.count.tab") } else { tf("browser.share.count.tabs", &[&count.to_string()]) }
}

/// "7 tabs", or "7 tabs in 2 folders" (`shareContents`).
fn contents(tabs: usize, folders: usize) -> String {
    if folders == 0 {
        return tab_count(tabs);
    }
    let folders = if folders == 1 {
        t("browser.share.count.folder")
    } else {
        tf("browser.share.count.folders", &[&folders.to_string()])
    };
    tf("browser.share.count.tabs_in_folders", &[&tab_count(tabs), &folders])
}

/// The question before publishing (`shareConfirmDetail`): what the link shows, when it was shared before, and where
/// sharing stops.
fn confirm_detail(kind: ShareKind, tabs: usize, shared_on: Option<f64>) -> String {
    let format = if kind == ShareKind::Folder { "browser.share.confirm.folder" } else { "browser.share.confirm.space" };
    let mut lines = vec![tf(format, &[&tab_count(tabs)])];
    if let Some(shared_on) = shared_on {
        lines.push(tf("browser.share.confirm.update", &[&crate::ui::settings::short_date(shared_on)]));
    }
    lines.push(t("browser.share.confirm.stop"));
    lines.join(" ")
}

/// The question before an Easel or a Boost is published (`shareConfirmDocumentDetail`).
fn confirm_document_detail(kind: ShareKind, host: &str, has_script: bool, shared_on: Option<f64>) -> String {
    let mut lines = vec![if kind == ShareKind::Easel {
        t("browser.share.confirm.easel")
    } else {
        tf("browser.share.confirm.boost", &[host])
    }];
    if has_script {
        lines.push(t("browser.share.confirm.boost_script"));
    }
    if let Some(shared_on) = shared_on {
        lines.push(tf("browser.share.confirm.update", &[&crate::ui::settings::short_date(shared_on)]));
    }
    lines.push(t("browser.share.confirm.stop"));
    lines.join(" ")
}

/// A picture as an Easel's link can carry it: as it is when it fits, else a smaller JPEG
/// (`BrowserChromeModel.easelShareImage`).
fn easel_share_image(data: &[u8]) -> Option<Vec<u8>> {
    use openarc_core::{bytes::Bytes, easels::share};
    if share::easel_share_image_fits(Bytes(data.to_vec())) {
        return Some(data.to_vec());
    }
    let image = image::load_from_memory(data).ok()?;
    let limit = share::easel_share_image_limit() as usize;
    for side in [1600, 1000, 600] {
        let small = if image.width().max(image.height()) > side { image.thumbnail(side, side) } else { image.clone() };
        let mut jpeg = Vec::new();
        let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 82);
        small.to_rgb8().write_with_encoder(encoder).ok()?;
        if jpeg.len() <= limit {
            return Some(jpeg);
        }
    }
    None
}

/// An Easel or a Boost about to be shared: its title, the request the core wrote, and what the question says.
struct ShareDocument {
    source_id: String,
    title: String,
    body: serde_json::Value,
    host: String,
    has_script: bool,
}

/// The first choice drops the script. Escape and dialog errors choose Cancel, always last.
fn boost_script_choice(button: usize) -> Option<bool> {
    match button {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// The question before adding (`shareAddDetail`).
fn add_detail(content: &SharedContent, into: Option<&str>) -> String {
    let contents = contents(content.tab_count(), content.folder_count());
    if content.kind == ShareKind::Folder {
        let space = into.map_or_else(|| t("browser.share.kind.space"), str::to_owned);
        tf("browser.share.add.folder", &[&contents, &space])
    } else {
        tf("browser.share.add.space", &[&contents])
    }
}

/// `#RRGGBB` of a Space's theme colors, the leading one first, at most eight.
fn theme_colors(space: &openarc_core::sync::model::CoreSpaceSnapshot) -> Vec<String> {
    crate::ui::space_theme::theme(space)
        .map(|theme| {
            theme
                .colors
                .iter()
                .take(8)
                .map(|color| openarc_core::share::hex(color.red, color.green, color.blue))
                .collect()
        })
        .unwrap_or_default()
}

/// The color a symbol icon is drawn in on the shared page (`iconInk(onColors:)`): blue on the plain tile, cream on a
/// dark color, ink on a light one.
fn icon_ink(colors: &[String]) -> [u8; 3] {
    match colors.first().and_then(|first| openarc_core::share::luminance(first)) {
        None => [0x31, 0x39, 0xFB],
        Some(luminance) if luminance < 0.4 => [0xFF, 0xFA, 0xDD],
        Some(_) => [0x1B, 0x1D, 0x3A],
    }
}

/// A symbol icon drawn as a PNG in the color that reads on the Space's color (`symbolPNG`); nothing for an emoji.
/// Windows and Linux draw the symbol's stand-in (`symbols::stand_in_svg`).
fn symbol_png(name: &str, colors: &[String]) -> Option<Vec<u8>> {
    if name.starts_with("emoji:") {
        return None;
    }
    #[cfg(target_os = "macos")]
    {
        // 40 pt, semibold (`NSFontWeight` 0.3), at twice the points for the 64-pixel picture.
        let symbol = openarc_native::symbol_image(name, 40., 0.3, 2.)?;
        let mut image = image::load_from_memory(&symbol.png).ok()?.into_rgba8();
        let ink = icon_ink(colors);
        for pixel in image.pixels_mut() {
            pixel.0[..3].copy_from_slice(&ink);
        }
        crate::ui::favicons::encode_png(image::DynamicImage::ImageRgba8(image), ICON_SIDE)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let [red, green, blue] = icon_ink(colors);
        let ink = format!("#{red:02x}{green:02x}{blue:02x}");
        let (svg, side) = crate::ui::symbols::stand_in_svg(name, 40., crate::ui::symbols::Weight::Semibold, &ink)?;
        let tree = resvg::usvg::Tree::from_data(svg.as_bytes(), &resvg::usvg::Options::default()).ok()?;
        let pixels = (side * 2.).ceil() as u32;
        let mut pixmap = resvg::tiny_skia::Pixmap::new(pixels, pixels)?;
        let scale = pixels as f32 / tree.size().width();
        resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
        let image = image::load_from_memory(&pixmap.encode_png().ok()?).ok()?;
        crate::ui::favicons::encode_png(image, ICON_SIDE)
    }
}

/// The sidebar's tree as the core shares it, with each tab's icon kept here.
fn core_nodes(nodes: &[ShareNode], favicons: &mut Vec<Option<Vec<u8>>>) -> Vec<CoreShareNode> {
    nodes
        .iter()
        .map(|node| match node {
            ShareNode::Tab { title, url, .. } => {
                let favicon = crate::ui::favicons::png(url, FAVICON_SIDE);
                let bytes = favicon.as_ref().map(|png| u32::try_from(png.len()).unwrap_or(u32::MAX));
                favicons.push(favicon);
                CoreShareNode::Tab { title: Some(title.clone()), url_string: url.clone(), favicon_bytes: bytes }
            }
            ShareNode::Folder { title, icon, children } => CoreShareNode::Folder {
                title: Some(title.clone()),
                icon: icon.clone(),
                children: core_nodes(children, favicons),
            },
        })
        .collect()
}

/// A dialog's answer: whether its first button was chosen.
type Answer = async_channel::Receiver<bool>;

/// Asks in a sheet on the window, as an `NSAlert` with these buttons; `cancel` `None` shows only `confirm`. Elsewhere
/// than macOS, GPUI's own prompt.
fn ask(title: &str, detail: &str, confirm: &str, cancel: Option<&str>, window: &mut Window, cx: &mut App) -> Answer {
    let (sender, receiver) = async_channel::bounded(1);
    if let Some(view) = crate::platform::native_view(window) {
        let question = openarc_native::Confirmation {
            title,
            message: detail,
            confirm,
            cancel: cancel.unwrap_or(""),
            suppression: None,
        };
        // SAFETY: the window's view is live while the window is.
        unsafe {
            // The window becomes the key one first, as the Mac app's flow presents its alerts.
            #[cfg(target_os = "macos")]
            openarc_native::pip::make_key_window(view);
            openarc_native::confirm_sheet(view, &question, move |confirmed, _| {
                sender.try_send(confirmed).ok();
            });
        }
    } else {
        let mut buttons = vec![gpui::PromptButton::ok(confirm.to_owned())];
        if let Some(cancel) = cancel {
            buttons.push(gpui::PromptButton::cancel(cancel.to_owned()));
        }
        let answer = window.prompt(gpui::PromptLevel::Info, title, Some(detail), &buttons, cx);
        cx.spawn(async move |_| {
            sender.try_send(answer.await == Ok(0)).ok();
        })
        .detach();
    }
    receiver
}

/// Tells something with only OK to press.
fn tell(title: &str, detail: &str, window: &mut Window, cx: &mut App) {
    ask(title, detail, crate::ui::settings::ts("browser.js_dialog.ok"), None, window, cx);
}

impl BrowserWindow {
    /// What Share Space… or Share Folder… publishes (`shareCollection(forSpaceID:)`, `forFolderID:`); `None` without a
    /// web page to share.
    fn share_collection(&self, kind: ShareKind, source_id: &str) -> Option<ShareCollection> {
        let _icons = crate::ui::favicons::private_scope(self.is_incognito());
        let (space_id, folder, title, symbol) = if kind == ShareKind::Folder {
            let folder = self.session.folders.iter().find(|folder| folder.id == source_id)?;
            (folder.space_id.clone(), Some(source_id), folder.title.clone(), folder.system_image_name.clone())
        } else {
            let space = self.session.spaces.iter().find(|space| space.id == source_id)?;
            (space.id.clone(), None, space.title.clone(), Some(space.system_image_name.clone()))
        };
        let space = self.session.spaces.iter().find(|space| space.id == space_id)?;
        let mut favicons = Vec::new();
        let nodes = core_nodes(&self.session.share_nodes(&space_id, folder), &mut favicons);
        let items: Vec<ShareItem> = openarc_core::share::items(&nodes)
            .into_iter()
            .map(|item| {
                let favicon = item.favicon_tab.and_then(|tab| favicons.get(tab as usize).cloned().flatten());
                ShareItem { item, favicon }
            })
            .collect();
        let colors = theme_colors(space);
        let icon = symbol.as_deref().and_then(openarc_core::share::shared_icon);
        // A Space's emoji shares as itself and draws no picture; a symbol draws one.
        let icon_png = match (&icon, &symbol) {
            (Some(icon), Some(symbol)) if icon == symbol => symbol_png(symbol, &colors),
            (_, Some(symbol)) if kind == ShareKind::Folder => symbol_png(symbol, &colors),
            _ => None,
        };
        let collection = ShareCollection { source_id: source_id.to_owned(), title, icon, icon_png, colors, items };
        (collection.tab_count() > 0).then_some(collection)
    }

    /// Share Space… or Share Folder…: asks, publishes, copies the link and offers to open it (`share(_:sourceID:…)`).
    pub(super) fn share(&mut self, kind: ShareKind, source_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_spaceless() || BUSY.load(Ordering::Relaxed) {
            return;
        }
        if self.session.window_profile() != crate::profiles::WINDOW_PROFILE {
            tell(&t("browser.share.profile.title"), &t("browser.share.profile.detail"), window, cx);
            return;
        }
        let server = ShareServer::current();
        let session = account::load_session();
        let (Some(server), Some(session)) = (server, session) else {
            let answer = ask(
                &t("browser.share.sign_in.title"),
                &t("browser.share.sign_in.detail"),
                &t("browser.share.open_settings"),
                Some(&t("browser.share.cancel")),
                window,
                cx,
            );
            cx.spawn(async move |_, cx| {
                if answer.recv().await == Ok(true) {
                    cx.update(|cx| {
                        crate::ui::settings::open(Some(crate::ui::settings::Pane::Accounts), cx);
                    });
                }
            })
            .detach();
            return;
        };
        if kind == ShareKind::Split {
            self.share_split(source_id, server, session, window, cx);
            return;
        }
        if matches!(kind, ShareKind::Easel | ShareKind::Boost) {
            self.share_document(kind, source_id, server, session, window, cx);
            return;
        }
        let Some(collection) = self.share_collection(kind, source_id) else {
            let detail =
                if kind == ShareKind::Folder { "browser.share.nothing.folder" } else { "browser.share.nothing.space" };
            tell(&t("browser.share.nothing.title"), &t(detail), window, cx);
            return;
        };
        BUSY.store(true, Ordering::Relaxed);
        let previous = {
            let session = session.clone();
            let source = collection.source_id.clone();
            cx.background_executor().spawn(async move {
                let links = ShareServer::current().map(|server| server.list(&session));
                links
                    .and_then(Result::ok)
                    .and_then(|links| {
                        links.into_iter().find(|link| link.source_id == source && link.kind == kind.name())
                    })
                    .and_then(|link| link.updated_at)
            })
        };
        cx.spawn_in(window, async move |this, cx| {
            let shared_on = previous.await;
            BUSY.store(false, Ordering::Relaxed);
            if account::load_session().as_ref() != Some(&session) {
                return;
            }
            let Ok(answer) = this.update_in(cx, |_, window, cx| {
                ask(
                    &tf("browser.share.confirm.title", &[&collection.title]),
                    &confirm_detail(kind, collection.tab_count(), shared_on),
                    &t("browser.share.confirm.action"),
                    Some(&t("browser.share.cancel")),
                    window,
                    cx,
                )
            }) else {
                return;
            };
            if answer.recv().await == Ok(true) {
                let body = crate::share::publish_body(kind, &collection);
                this.update_in(cx, |this, window, cx| this.publish(body, server, session, window, cx)).ok();
            }
        })
        .detach();
    }

    /// What Share View-Only Link… or Share Boost… publishes; `None` for an Easel or Boost that is gone or empty.
    fn share_document_of(&self, kind: ShareKind, source_id: &str) -> Option<ShareDocument> {
        let (title, json, host, has_script) = if kind == ShareKind::Easel {
            let mut store = self.easels.borrow_mut();
            let document = store.document(source_id)?;
            if document.objects.iter().all(|object| {
                matches!(&object.content, openarc_core::easels::CoreEaselContent::Text { text } if text.string.is_empty())
            }) {
                return None;
            }
            let title = crate::easels::title(&document);
            let images = openarc_core::easels::easel_file_names(document.clone())
                .into_iter()
                .filter_map(|name| {
                    let data = easel_share_image(&store.image_data(&name, source_id)?)?;
                    Some(openarc_core::easels::share::CoreEaselShareImage {
                        name,
                        data: openarc_core::bytes::Bytes(data),
                    })
                })
                .collect();
            let json = openarc_core::easels::share::easel_share_request(document, title.clone(), images);
            (title, json, String::new(), false)
        } else {
            let boost = self.boosts.borrow().boost(source_id).cloned()?;
            if !crate::boosts::has_content(&boost) {
                return None;
            }
            let title = crate::boosts::display_title(&boost);
            let has_script = !boost.java_script.trim().is_empty();
            let host = boost.host.clone();
            (title, openarc_core::boosts::boost_share_request(boost), host, has_script)
        };
        let body = serde_json::from_str(&json).ok()?;
        Some(ShareDocument { source_id: source_id.to_owned(), title, body, host, has_script })
    }

    /// Share View-Only Link… or Share Boost…: asks, publishes, copies the link and offers to open it.
    fn share_document(
        &mut self,
        kind: ShareKind,
        source_id: &str,
        server: ShareServer,
        session: account::AuthSession,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(document) = self.share_document_of(kind, source_id) else {
            let detail =
                if kind == ShareKind::Easel { "browser.share.nothing.easel" } else { "browser.share.nothing.space" };
            tell(&t("browser.share.nothing.title"), &t(detail), window, cx);
            return;
        };
        BUSY.store(true, Ordering::Relaxed);
        let previous = {
            let session = session.clone();
            let source = document.source_id.clone();
            cx.background_executor().spawn(async move {
                let links = ShareServer::current().map(|server| server.list(&session));
                links
                    .and_then(Result::ok)
                    .and_then(|links| {
                        links.into_iter().find(|link| link.source_id == source && link.kind == kind.name())
                    })
                    .and_then(|link| link.updated_at)
            })
        };
        cx.spawn_in(window, async move |this, cx| {
            let shared_on = previous.await;
            BUSY.store(false, Ordering::Relaxed);
            if account::load_session().as_ref() != Some(&session) {
                return;
            }
            let Ok(answer) = this.update_in(cx, |_, window, cx| {
                ask(
                    &tf("browser.share.confirm.title", &[&document.title]),
                    &confirm_document_detail(kind, &document.host, document.has_script, shared_on),
                    &t("browser.share.confirm.action"),
                    Some(&t("browser.share.cancel")),
                    window,
                    cx,
                )
            }) else {
                return;
            };
            if answer.recv().await == Ok(true) {
                this.update_in(cx, |this, window, cx| this.publish(document.body, server, session, window, cx)).ok();
            }
        })
        .detach();
    }

    fn publish(
        &mut self,
        body: serde_json::Value,
        server: ShareServer,
        session: account::AuthSession,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if account::load_session().as_ref() != Some(&session) {
            return;
        }
        BUSY.store(true, Ordering::Relaxed);
        let kind = body.get("kind").and_then(serde_json::Value::as_str).and_then(ShareKind::parse);
        let destination = split::Destination::capture(self);
        let published = {
            let session = session.clone();
            cx.background_executor().spawn(async move { server.publish_json(body, &session) })
        };
        cx.spawn_in(window, async move |this, cx| {
            let result = published.await;
            BUSY.store(false, Ordering::Relaxed);
            if account::load_session().as_ref() != Some(&session) {
                return;
            }
            let link = match result {
                Ok(link) => link,
                Err(error) => {
                    this.update_in(cx, |_, window, cx| match unsupported_kind(kind, &error) {
                        Some(title) => tell(&title, &t("browser.share.unavailable.detail"), window, cx),
                        None => tell(&t("browser.share.failed"), &message(&error), window, cx),
                    })
                    .ok();
                    return;
                }
            };
            if !openarc_core::share::is_web_address(&link.share_url) {
                return;
            }
            this.update_in(cx, |view, _, cx| {
                if !destination.current(view, cx) {
                    return;
                }
                crate::ui::settings::accounts::shares_changed(cx);
                if !crate::ui::page_link::copy_shared_link(&link.share_url, cx) {
                    return;
                }
                view.show_action_note(
                    t(copied_link_key(kind)),
                    t("browser.share.open_link"),
                    super::page_note::NoteAction::OpenSharedLink(std::rc::Rc::new(PublishedLink {
                        destination,
                        url: link.share_url,
                    })),
                    cx,
                );
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn open_published_link(&mut self, link: &PublishedLink, window: &mut Window, cx: &mut Context<Self>) {
        if link.destination.current(self, cx) {
            self.session.open_tab(&link.url);
            self.show_current_tab(window, cx);
            self.schedule_save(cx);
            cx.notify();
        }
    }

    /// `openarc://share/<id>`: reads the shared link and adds it after asking (`addShared(id:…)`): a Space, a folder
    /// or a Boost. An Easel's link opens its page.
    pub(crate) fn add_shared(
        &mut self,
        id: String,
        source: Option<crate::engine::PageId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_spaceless() || !self.is_front_window(cx) || BUSY.load(Ordering::Relaxed) {
            return;
        }
        if source.is_some_and(|page| !self.accepts_share_from(page, cx)) {
            return;
        }
        BUSY.store(true, Ordering::Relaxed);
        let mut destination = split::Destination::capture(self);
        destination.source = source;
        let server = ShareServer::current();
        let read = cx
            .background_executor()
            .spawn(async move { server.ok_or(ShareError::NotFound).and_then(|server| server.read(&id)) });
        cx.spawn_in(window, async move |this, cx| {
            let content = read.await;
            BUSY.store(false, Ordering::Relaxed);
            this.update_in(cx, |this, window, cx| match content {
                Err(error) => {
                    let (title, detail) = if error == ShareError::NotFound {
                        (t("browser.share.removed.title"), t("browser.share.removed.detail"))
                    } else {
                        (t("browser.share.add.failed"), message(&error))
                    };
                    tell(&title, &detail, window, cx);
                }
                Ok(content) if content.kind == ShareKind::Split => {
                    if let Some(split) = content.split {
                        this.confirm_adding_split(split, destination, window, cx);
                    } else {
                        tell(&t("browser.share.add.failed"), &t("browser.share.split.invalid"), window, cx);
                    }
                }
                // Split reports its own stale destination. Never present or apply another link in a different context.
                Ok(_) if !destination.current(this, cx) => {}
                Ok(content) if content.kind == ShareKind::Boost => {
                    this.confirm_adding_boost(content, destination, window, cx)
                }
                Ok(content) if content.kind == ShareKind::Easel => {
                    if let Some(url) =
                        content.page_url.as_deref().filter(|url| openarc_core::share::is_web_address(url))
                    {
                        this.session.open_tab(url);
                        this.show_current_tab(window, cx);
                        this.schedule_save(cx);
                        cx.notify();
                    }
                }
                Ok(content) if content.kind == ShareKind::Quote || content.tab_count() == 0 => {
                    tell(&t("browser.share.removed.title"), &t("browser.share.removed.detail"), window, cx);
                }
                Ok(content) => this.confirm_adding(content, destination, window, cx),
            })
            .ok();
        })
        .detach();
    }

    /// A shared Boost: added after asking, and a Boost with JavaScript asks whether to keep it
    /// (`confirmAddingBoost`).
    fn confirm_adding_boost(
        &mut self,
        content: SharedContent,
        destination: split::Destination,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let json = content.boost.as_ref().map(serde_json::Value::to_string);
        let read = json.clone().and_then(|json| openarc_core::boosts::boost_from_share(json, String::new(), true));
        let (Some(json), Some(read)) = (json, read) else {
            tell(&t("browser.share.add.boost_unavailable"), "", window, cx);
            return;
        };
        let host = read.host.clone();
        let has_script = !read.java_script.trim().is_empty();
        let title = content.title.clone().unwrap_or_else(|| host.clone());
        cx.spawn_in(window, async move |this, cx| {
            if !this.update_in(cx, |this, _, cx| destination.current(this, cx)).unwrap_or(false) {
                return;
            }
            let keeps_script = if has_script {
                let (without, cancel, with) = (
                    t("browser.share.add.boost_without_script"),
                    t("browser.share.cancel"),
                    t("browser.share.add.boost_with_script"),
                );
                let chosen = crate::ui::dialogs::alert(
                    cx,
                    &tf("browser.share.add.boost_script.title", &[&host]),
                    &tf("browser.share.add.boost_script.detail", &[&host]),
                    // Escape, closing the window or a failed dialog selects the last button.
                    &[&without, &with, &cancel],
                )
                .await;
                let Some(keep) = boost_script_choice(chosen) else { return };
                keep
            } else {
                let Ok(answer) = this.update_in(cx, |_, window, cx| {
                    ask(
                        &tf("browser.share.add.title", &[&title]),
                        &tf("browser.share.add.boost", &[&host]),
                        &t("browser.share.add.boost_action"),
                        Some(&t("browser.share.cancel")),
                        window,
                        cx,
                    )
                }) else {
                    return;
                };
                if answer.recv().await != Ok(true) {
                    return;
                }
                false
            };
            this.update_in(cx, |this, window, cx| {
                if !destination.current(this, cx) {
                    return;
                }
                let added = openarc_core::boosts::boost_from_share(json, crate::session::new_id(), keeps_script);
                let Some(boost) = added else {
                    tell(&t("browser.share.add.failed"), "", window, cx);
                    return;
                };
                use super::boosts::BoostsHost as _;
                let target = crate::boosts::BoostTarget::of(&boost);
                this.set_boost(&target, Some(boost), cx);
                if this.boosts.borrow().boost(&target.id).is_none() {
                    tell(&t("browser.share.add.failed"), "", window, cx);
                    return;
                }
                this.show_page_tool_note(t("browser.toast.boost_installed"), cx);
                this.view_boosts(&super::ViewBoosts, window, cx);
            })
            .ok();
        })
        .detach();
    }

    fn confirm_adding(
        &mut self,
        content: SharedContent,
        destination: split::Destination,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let title = content.title.clone().unwrap_or_else(|| t("browser.pinned_tab_folder.default_title"));
        let space = self.session.selected_space().title.clone();
        let confirm = if content.kind == ShareKind::Folder {
            t("browser.share.add.folder_action")
        } else {
            t("browser.share.add.space_action")
        };
        let answer = ask(
            &tf("browser.share.add.title", &[&title]),
            &add_detail(&content, Some(&space)),
            &confirm,
            Some(&t("browser.share.cancel")),
            window,
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if answer.recv().await == Ok(true) {
                this.update_in(cx, |this, window, cx| {
                    if destination.current(this, cx) {
                        this.add_shared_content(&content, window, cx);
                    }
                })
                .ok();
            }
        })
        .detach();
    }

    /// A shared folder at the top of the shown Space; a shared Space after the others, then shown.
    fn add_shared_content(&mut self, content: &SharedContent, window: &mut Window, cx: &mut Context<Self>) {
        match content.kind {
            ShareKind::Folder => {
                let folder = imported_folder(content.title.as_deref(), content.icon.as_deref(), &content.items);
                let space = self.session.selected_space().id.clone();
                if self.session.add_imported_folder(&folder, &space, &crate::ui::symbols::exists).is_none() {
                    tell(&t("browser.share.add.failed"), "", window, cx);
                    return;
                }
            }
            ShareKind::Easel | ShareKind::Boost | ShareKind::Split => return,
            ShareKind::Space | ShareKind::Quote => {
                let space =
                    imported_space(content.title.as_deref(), content.icon.as_deref(), &content.colors, &content.items);
                let before: Vec<String> = self.session.spaces.iter().map(|space| space.id.clone()).collect();
                let sidebar = CoreImportedSidebar { spaces: vec![space], favorites: Vec::new(), ..Default::default() };
                let counts = self.import_sidebar(&sidebar, &ProfileChoice::default(), cx);
                let added = self.session.spaces.iter().find(|space| !before.contains(&space.id)).map(|s| s.id.clone());
                let Some(added) = added.filter(|_| counts.spaces > 0) else {
                    tell(&t("browser.share.already_added"), "", window, cx);
                    return;
                };
                self.select_space(&added, window, cx);
            }
        }
        self.schedule_save(cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn published_links_identify_the_copied_item() {
        for (kind, key) in [
            (ShareKind::Boost, "browser.toast.copied_boost_url"),
            (ShareKind::Easel, "browser.toast.copied_easel_url"),
            (ShareKind::Folder, "browser.toast.copied_folder_url"),
            (ShareKind::Split, "browser.toast.copied_shared_url"),
            (ShareKind::Space, "browser.toast.copied_shared_url"),
        ] {
            assert_eq!(copied_link_key(Some(kind)), key);
        }
    }

    #[test]
    fn only_a_deliberate_choice_keeps_shared_javascript() {
        let actions = openarc_native::settings::AlertActions::cancel_last(3);
        assert_eq!(boost_script_choice(0), Some(false));
        assert_eq!(boost_script_choice(1), Some(true));
        assert_eq!(boost_script_choice(actions.cancel), None);
        assert_eq!(boost_script_choice(actions.resolve(None, 3)), None);
        assert_eq!(boost_script_choice(actions.resolve(Some(99), 3)), None);
    }

    #[test]
    fn the_questions_read_as_the_mac_app_words_them() {
        assert_eq!(contents(1, 0), "1 tab");
        assert_eq!(contents(7, 2), "7 tabs in 2 folders");
        assert_eq!(contents(3, 1), "3 tabs in 1 folder");
        assert_eq!(
            confirm_detail(ShareKind::Folder, 2, None),
            "Anyone with the link can see this folder’s name and the titles and addresses of its 2 tabs. You can stop \
             sharing in Settings, under Account."
        );
        assert!(confirm_detail(ShareKind::Space, 1, Some(0.)).contains("The link you shared on "));
        assert_eq!(icon_ink(&[]), [0x31, 0x39, 0xFB]);
        let old_server = ShareError::Rejected(Some("kind: Invalid option".to_owned()));
        assert_eq!(
            unsupported_kind(Some(ShareKind::Easel), &old_server).as_deref(),
            Some("Sharing Easels isn’t available yet")
        );
        assert_eq!(unsupported_kind(Some(ShareKind::Space), &old_server), None);
        for error in [old_server, ShareError::SplitUnavailable] {
            assert_eq!(unsupported_kind(Some(ShareKind::Split), &error), Some(t("browser.share.split.unavailable")));
        }
        assert_eq!(
            unsupported_kind(Some(ShareKind::Boost), &ShareError::Rejected(Some("title: Required".into()))),
            None
        );
        assert_eq!(icon_ink(&["#000000".to_owned()]), [0xFF, 0xFA, 0xDD]);
        assert_eq!(icon_ink(&["#FFFFFF".to_owned()]), [0x1B, 0x1D, 0x3A]);
    }

    #[test]
    fn a_page_opened_at_a_link_the_app_takes_stays_blank() {
        assert_eq!(opened_page_address("openarc://share/abcdefghij"), "about:blank");
        assert_eq!(opened_page_address("OpenArc-Auth://callback?code=1"), "about:blank");
        assert_eq!(opened_page_address("https://example.com/"), "https://example.com/");
        assert_eq!(opened_page_address("openarc://settings"), "openarc://settings");
    }
}
