//! General's Open at Login. The system keeps the answer (System Settings' login items, the desktop's autostart
//! folder), and the person can change it there, so it is read again each time Settings comes forward.

use std::cell::Cell;

use gpui::{AnyElement, IntoElement as _};

use super::{controls, controls::Colors, refresh, t};

const ID: &str = "browser.settings.open-at-login";

thread_local! {
    static ON: Cell<Option<bool>> = const { Cell::new(None) };
}

/// Settings came forward: the system's answer may have changed.
pub(super) fn forget() {
    ON.set(None);
}

fn is_on() -> bool {
    ON.get().unwrap_or_else(|| {
        let on = read();
        ON.set(Some(on));
        on
    })
}

#[cfg(target_os = "macos")]
fn read() -> bool {
    openarc_native::login_item::is_on()
}

/// A Flatpak cannot ask what the desktop has: the portal's last answer is kept.
#[cfg(target_os = "linux")]
fn read() -> bool {
    if openarc_native::login_item::sandboxed() {
        super::prefs::flag(super::prefs::key::OPENS_AT_LOGIN, false)
    } else {
        openarc_native::login_item::is_on()
    }
}

pub(super) fn row(colors: &Colors) -> AnyElement {
    let title = t("browser.settings.open_at_login");
    let control = controls::switch(ID.to_owned(), title.clone(), is_on(), true, colors, |on, _, cx| {
        #[cfg(target_os = "linux")]
        if openarc_native::login_item::sandboxed() {
            // The switch shows the wish while the desktop asks the person.
            ON.set(Some(on));
            refresh(cx);
            cx.spawn(async move |cx| {
                let granted = portal::set(on).await.unwrap_or_else(|error| {
                    log::warn!("the desktop's portal did not change opening at login: {error}");
                    !on
                });
                cx.update(|cx| {
                    super::prefs::set_flag(super::prefs::key::OPENS_AT_LOGIN, granted);
                    ON.set(Some(granted));
                    refresh(cx);
                });
            })
            .detach();
            return;
        }
        if !openarc_native::login_item::set(on) {
            log::warn!("the system did not change opening at login");
        }
        forget();
        refresh(cx);
    });
    controls::setting_row(title, None, control, colors).into_any_element()
}

/// org.freedesktop.portal.Background: the desktop may ask the person before a Flatpak opens at login.
#[cfg(target_os = "linux")]
mod portal {
    use std::collections::HashMap;

    use zbus::{
        export::ordered_stream::OrderedStreamExt as _,
        zvariant::{OwnedObjectPath, OwnedValue, Value},
    };

    const DESKTOP: &str = "org.freedesktop.portal.Desktop";

    /// Whether OpenArc opens at login once the desktop has answered.
    pub(super) async fn set(on: bool) -> zbus::Result<bool> {
        let connection = zbus::Connection::session().await?;
        let token = format!("openarc_login_{}", std::process::id());
        let sender = connection.unique_name().map(|name| name.trim_start_matches(':').replace('.', "_"));
        let path = format!("/org/freedesktop/portal/desktop/request/{}/{token}", sender.unwrap_or_default());
        // Listens before it asks: the answer may come before the call returns.
        let request = zbus::Proxy::new(&connection, DESKTOP, path, "org.freedesktop.portal.Request").await?;
        let mut answers = request.receive_signal("Response").await?;
        let options = HashMap::from([("handle_token", Value::from(token.as_str())), ("autostart", Value::from(on))]);
        let _: OwnedObjectPath = connection
            .call_method(
                Some(DESKTOP),
                "/org/freedesktop/portal/desktop",
                Some("org.freedesktop.portal.Background"),
                "RequestBackground",
                &("", options),
            )
            .await?
            .body()
            .deserialize()?;
        let answer = answers.next().await.ok_or(zbus::Error::InvalidReply)?;
        let (response, results): (u32, HashMap<String, OwnedValue>) = answer.body().deserialize()?;
        if response != 0 {
            return Ok(!on);
        }
        Ok(results.get("autostart").and_then(|value| bool::try_from(value).ok()).unwrap_or(on))
    }
}
