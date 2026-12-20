//! Chromium's address and payment prompts. The frame is identified by the engine,
//! never by a field of the message. A choice belongs to one visible page and profile.
use super::{
    password_prompt::{PasswordAsk, PasswordChoice, PasswordPrompt},
    settings::{
        profiles::{save_fields, saved_fields},
        t,
    },
    theme::Theme,
};
use crate::engine::PageId;
use gpui::{App, Context, Entity, Subscription, Window, prelude::*};
use openarc_core::autofill;
use std::collections::HashMap;

type Fields = HashMap<String, String>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Address,
    Card,
}

impl Kind {
    fn store(self) -> &'static str {
        match self {
            Self::Address => "addresses",
            Self::Card => "cards",
        }
    }

    fn allowed(self, url: &str, top: &str) -> bool {
        let check = match self {
            Self::Address => autofill::is_address_frame,
            Self::Card => autofill::is_card_frame,
        };
        check(url.to_owned(), Some(top.to_owned()))
    }

    fn summary(self, fields: &Fields) -> String {
        match self {
            Self::Address => autofill::address_summary(fields.clone()),
            Self::Card => autofill::card_summary(fields.clone()),
        }
    }

    fn covered(self, fields: &Fields, saved: &[Fields]) -> bool {
        saved.iter().any(|other| match self {
            Self::Address => autofill::address_is_covered(fields.clone(), other.clone()),
            Self::Card => fields.get("cc-number") == other.get("cc-number"),
        })
    }

    // Only the observer's autocomplete fields. In particular, never retain a security code.
    fn validated(self, mut fields: Fields) -> Option<Fields> {
        match self {
            Self::Card => {
                fields.retain(|key, _| {
                    matches!(
                        key.as_str(),
                        "cc-name"
                            | "cc-given-name"
                            | "cc-family-name"
                            | "cc-number"
                            | "cc-exp"
                            | "cc-exp-month"
                            | "cc-exp-year"
                    )
                });
                autofill::saved_card(fields)
            }
            Self::Address => {
                fields.retain(|key, value| {
                    !value.trim().is_empty()
                        && matches!(
                            key.as_str(),
                            "name"
                                | "given-name"
                                | "family-name"
                                | "organization"
                                | "email"
                                | "tel"
                                | "street-address"
                                | "address-line1"
                                | "address-line2"
                                | "address-level1"
                                | "address-level2"
                                | "postal-code"
                                | "country"
                                | "country-name"
                        )
                });
                (fields.len() >= 3
                    && fields.keys().any(|key| {
                        matches!(key.as_str(), "street-address" | "address-line1" | "address-level2" | "postal-code")
                    }))
                .then_some(fields)
            }
        }
    }
}

struct Request {
    page: PageId,
    frame: String,
    url: String,
    kind: Kind,
    submitted: Option<Fields>,
}

impl Request {
    fn parse(page: PageId, frame: String, url: String, json: String) -> Option<Self> {
        if frame.is_empty() {
            return None;
        }
        let message: serde_json::Value = serde_json::from_str(&json).ok()?;
        let (kind, submitted) = match message.get("type")?.as_str()? {
            "addressForm" => (Kind::Address, None),
            "cardForm" => (Kind::Card, None),
            "addressSubmit" => {
                let fields: Fields = serde_json::from_str(message.get("json")?.as_str()?).ok()?;
                let kind = if fields.contains_key("cc-number") { Kind::Card } else { Kind::Address };
                (kind, Some(kind.validated(fields)?))
            }
            _ => return None,
        };
        Some(Self { page, frame, url, kind, submitted })
    }
}

pub(crate) trait Host: Sized + 'static {
    /// Current document and storage profile, only when the page can receive a prompt.
    fn form_site(&self, page: PageId) -> Option<(&str, String)>;
    fn form_prompt(&mut self) -> &mut Option<Prompt>;
}

#[derive(Clone)]
struct Target {
    page: PageId,
    top: String,
    profile: String,
}

impl Target {
    fn current(&self, owner: &impl Host) -> bool {
        owner.form_site(self.page).is_some_and(|(url, profile)| self.top == url && self.profile == profile)
    }
}

pub(crate) struct Prompt {
    target: Target,
    view: Entity<PasswordPrompt>,
    _choice: Subscription,
}

pub(crate) fn overlay(owner: &mut impl Host) -> Option<Entity<PasswordPrompt>> {
    let target = owner.form_prompt().as_ref()?.target.clone();
    if !target.current(owner) {
        owner.form_prompt().take();
        return None;
    }
    Some(owner.form_prompt().as_ref()?.view.clone())
}

pub(crate) fn install(cx: &mut App) {
    let (send, recv) = async_channel::bounded(32);
    openarc_chrome::set_form_handler(move |page, frame, url, json| {
        if let Some(request) = Request::parse(page, frame, url, json) {
            send.try_send(request).ok();
        }
    });
    cx.spawn(async move |cx| {
        while let Ok(request) = recv.recv().await {
            cx.update(|cx| {
                if crate::userscripts::is_private_page(request.page) {
                    return;
                }
                for handle in super::window::windows::handles(cx) {
                    let Ok(browser) = handle.read(cx) else { continue };
                    if let Some(peek) = browser.shown_peek_panel()
                        && peek.read(cx).is_ok_and(|card| card.owns_page(request.page))
                    {
                        peek.update(cx, |view, window, cx| show(view, request, window, cx)).ok();
                        return;
                    }
                    if browser.form_site(request.page).is_some() {
                        handle.update(cx, |view, window, cx| show(view, request, window, cx)).ok();
                        return;
                    }
                }
                for handle in super::small_window::handles(cx) {
                    if handle.read(cx).is_ok_and(|panel| panel.owns_page(request.page)) {
                        handle.update(cx, |view, window, cx| show(view, request, window, cx)).ok();
                        return;
                    }
                }
            });
        }
    })
    .detach();
}

fn show<T: Host>(owner: &mut T, request: Request, window: &mut Window, cx: &mut Context<T>) {
    let Request { page, frame, url, kind, submitted } = request;
    let Some((top, profile)) = owner.form_site(page) else { return };
    if !kind.allowed(&url, top) {
        return;
    }
    let target = Target { page, top: top.to_owned(), profile };
    if submitted.is_none() && owner.form_prompt().is_some() {
        return;
    }
    let items = saved_fields(kind.store(), &target.profile);
    let key = if kind == Kind::Card { "browser.card" } else { "browser.address" };
    let Some(origin) = openarc_core::import::password_origin(&url) else { return };
    let (title, detail, options) = if let Some(fields) = &submitted {
        if kind.covered(fields, &items) {
            return;
        }
        (t(&format!("{key}.save_title")), kind.summary(fields), None)
    } else {
        if items.is_empty() {
            return;
        }
        (
            t(&format!("{key}.fill_title")),
            t(&format!("{key}.fill_detail")),
            Some(items.iter().map(|item| kind.summary(item)).collect()),
        )
    };
    let title = format!("{title} · {origin}");
    let view = cx.new(|_| PasswordPrompt::new(PasswordAsk::Form { title, detail, options }, Theme::for_window(window)));
    let check = target.clone();
    let choice = cx.subscribe_in(&view, window, move |owner, view, choice: &PasswordChoice, window, cx| {
        if !owner.form_prompt().as_ref().is_some_and(|open| open.view == *view) {
            return;
        }
        owner.form_prompt().take();
        cx.notify();
        if !check.current(owner) {
            return;
        }
        match (*choice, &submitted) {
            (PasswordChoice::Save, Some(fields)) => {
                let mut saved = saved_fields(kind.store(), &check.profile);
                if !kind.covered(fields, &saved) {
                    saved.push(fields.clone());
                    save_fields(kind.store(), &check.profile, &saved);
                }
            }
            (PasswordChoice::Fill(index), None) => {
                let Some(item) = items.get(index).cloned() else { return };
                let (check, frame, url) = (check.clone(), frame.clone(), url.clone());
                let (send, recv) = async_channel::bounded(1);
                if kind == Kind::Card {
                    openarc_native::settings::authenticate(
                        &t("browser.card.fill_reason"),
                        crate::platform::native_window(window),
                        move |ok| {
                            send.try_send(ok).ok();
                        },
                    );
                } else {
                    send.try_send(true).ok();
                }
                cx.spawn(async move |owner, cx| {
                    if recv.recv().await != Ok(true) {
                        return;
                    }
                    owner
                        .update(cx, |owner, _| {
                            if check.current(owner)
                                && saved_fields(kind.store(), &check.profile).contains(&item)
                                && let Some(fields) = kind.validated(item)
                                && let Ok(json) = serde_json::to_string(&fields)
                            {
                                openarc_chrome::fill_form(page, &frame, &url, &json);
                            }
                        })
                        .ok();
                })
                .detach();
            }
            _ => {}
        }
    });
    *owner.form_prompt() = Some(Prompt { target, view, _choice: choice });
    cx.notify();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payment_requires_a_secure_same_origin_frame() {
        assert!(!Kind::Card.allowed("http://shop.test/pay", "http://shop.test/"));
        assert!(!Kind::Address.allowed("https://shop.test:8443/", "https://shop.test/"));
        assert!(!Kind::Card.allowed("https://other.test/", "https://shop.test/"));
        assert!(Kind::Card.allowed("https://shop.test/pay", "https://shop.test/"));
    }

    #[test]
    fn only_supported_fields_reach_the_store_and_a_number_is_never_a_label() {
        let card = Kind::Card
            .validated(Fields::from([
                ("cc-number".into(), "4242 4242 4242 4242".into()),
                ("cc-csc".into(), "123".into()),
            ]))
            .unwrap();
        assert_eq!(card.len(), 1);
        assert_eq!(Kind::Card.summary(&card), "•••• 4242");
        assert!(Kind::Card.covered(&card, std::slice::from_ref(&card)));
        assert!(Kind::Card.validated(Fields::new()).is_none());
        assert!(Kind::Address.validated(card).is_none());
    }
}
