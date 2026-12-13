//! Split links keep the sidebar row and destination that the person confirmed, even across asynchronous prompts.

use gpui::{Context, Window};
use openarc_core::share::{CoreSharedSplit, split_request};

use super::{BUSY, BrowserWindow, Ordering, ShareKind, ShareServer, account, ask, message, t, tell};

/// The window itself is pinned by spawn_in/update_in. A different Space, profile, backend
/// or account in that window must never receive the previous confirmation.
#[derive(PartialEq)]
pub(super) struct Destination {
    pub(super) source: Option<crate::engine::PageId>,
    space: String,
    profile: Option<String>,
    server: Option<String>,
    account: Option<account::AuthSession>,
}

impl Destination {
    pub(super) fn capture(view: &BrowserWindow) -> Self {
        let space = view.session.selected_space();
        Self {
            source: None,
            space: space.id.clone(),
            profile: space.profile_directory.clone(),
            server: account::base_url(),
            account: (view.session.window_profile() == crate::profiles::WINDOW_PROFILE)
                .then(account::load_session)
                .flatten(),
        }
    }

    pub(super) fn current(&self, view: &BrowserWindow, cx: &Context<BrowserWindow>) -> bool {
        !view.is_spaceless()
            && view.is_front_window(cx)
            && self.source.is_none_or(|page| view.accepts_share_from(page, cx))
            && *self == Self { source: self.source, ..Self::capture(view) }
    }
}

/// A replacement tab with an identical URL and title is still a different source.
#[derive(PartialEq)]
struct Selection {
    members: Vec<String>,
    split: CoreSharedSplit,
}

fn detail(split: &CoreSharedSplit, disclosure: &str) -> String {
    let mut lines = vec![disclosure.to_owned(), split.title.clone()];
    for (index, pane) in split.panes.iter().enumerate() {
        let title = pane.title.as_deref().unwrap_or_default();
        lines.push(format!("{}. {}\n{}", index + 1, title, pane.url));
    }
    lines.join("\n\n")
}

fn changed(window: &mut Window, cx: &mut Context<BrowserWindow>) {
    tell(&t("browser.share.split.title"), &t("browser.share.split.changed"), window, cx);
}

impl BrowserWindow {
    fn split_selection(&self, id: &str) -> Option<Selection> {
        let split = self.session.shared_split(id, t("browser.share.split.fallback"))?;
        let members = self.session.split_group_of(&self.session.split_anchor(id)?)?.tab_ids;
        Some(Selection { members, split })
    }

    pub(super) fn share_split(
        &mut self,
        id: &str,
        server: ShareServer,
        session: account::AuthSession,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(selected) = self.split_selection(id) else {
            tell(&t("browser.share.split.title"), &t("browser.share.split.invalid"), window, cx);
            return;
        };
        let destination = Destination::capture(self);
        if !destination.current(self, cx) || destination.account.as_ref() != Some(&session) {
            return;
        }
        let id = id.to_owned();
        // The list carries no pane data from this client. Do not guess that a failed lookup means a new link.
        BUSY.store(true, Ordering::Relaxed);
        let listed = {
            let session = session.clone();
            cx.background_executor().spawn(async move { (server.list(&session), server) })
        };
        cx.spawn_in(window, async move |this, cx| {
            let (links, server) = listed.await;
            BUSY.store(false, Ordering::Relaxed);
            let Ok(Some(answer)) = this.update_in(cx, |view, window, cx| {
                if !destination.current(view, cx) || view.split_selection(&id).as_ref() != Some(&selected) {
                    changed(window, cx);
                    return None;
                }
                let links = match links {
                    Ok(links) => links,
                    Err(error) => {
                        tell(&t("browser.share.failed"), &message(&error), window, cx);
                        return None;
                    }
                };
                let update = links.iter().any(|link| link.kind == ShareKind::Split.name() && link.source_id == id);
                let disclosure = t(if update { "browser.share.split.update" } else { "browser.share.split.confirm" });
                Some(ask(
                    &t("browser.share.split.title"),
                    &detail(&selected.split, &disclosure),
                    &t("browser.share.confirm.action"),
                    Some(&t("browser.share.cancel")),
                    window,
                    cx,
                ))
            }) else {
                return;
            };
            BUSY.store(true, Ordering::Relaxed);
            let confirmed = answer.recv().await == Ok(true);
            BUSY.store(false, Ordering::Relaxed);
            if !confirmed {
                return;
            }
            this.update_in(cx, |view, window, cx| {
                if !destination.current(view, cx) || view.split_selection(&id).as_ref() != Some(&selected) {
                    changed(window, cx);
                    return;
                }
                let Some(body) = split_request(id, selected.split).and_then(|json| serde_json::from_str(&json).ok())
                else {
                    tell(&t("browser.share.split.title"), &t("browser.share.split.invalid"), window, cx);
                    return;
                };
                view.publish(body, server, session, window, cx);
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn confirm_adding_split(
        &mut self,
        split: CoreSharedSplit,
        destination: Destination,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !destination.current(self, cx) {
            changed(window, cx);
            return;
        }
        let answer = ask(
            &t("browser.share.split.fallback"),
            &detail(&split, &t("browser.share.split.add")),
            &t("browser.downloads.open"),
            Some(&t("browser.share.cancel")),
            window,
            cx,
        );
        BUSY.store(true, Ordering::Relaxed);
        cx.spawn_in(window, async move |this, cx| {
            let confirmed = answer.recv().await == Ok(true);
            BUSY.store(false, Ordering::Relaxed);
            if !confirmed {
                return;
            }
            this.update_in(cx, |view, window, cx| {
                if !destination.current(view, cx) {
                    changed(window, cx);
                    return;
                }
                if !view.session.add_shared_split(split) {
                    tell(&t("browser.share.add.failed"), &t("browser.share.split.changed"), window, cx);
                    return;
                }
                view.show_current_tab(window, cx);
                view.schedule_save(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
