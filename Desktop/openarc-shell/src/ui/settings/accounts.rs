//! Accounts: the OpenArc account and the default browser (`configureAccounts`). Signed out, the panel shows the
//! server's sign-in methods and an email code's steps; signed in, the account with Sign Out, the Sync switch, Delete
//! Account… and the account's shared links, as the AppKit interface's `refreshAccounts` lays them out. The answers
//! come through `crate::account`'s traits: the server's API, and the profile's binding in the core's sync service.

use std::{rc::Rc, sync::Arc, time::Duration};

use gpui::{
    AnyElement, App, Context, FontWeight, Global, InteractiveElement as _, IntoElement, ParentElement, Role,
    SharedString, StatefulInteractiveElement as _, Styled, Window, div, prelude::FluentBuilder as _, px,
};
use openarc_core::sync::service::CoreSyncBindingState;

use super::{SettingsWindow, controls, controls::Colors, refresh, t, tf};
use crate::account::{
    self, AccountError, AccountServer, AuthSession, HttpAccountServer, SharedLink, SignInMethods, SyncBinding,
};

/// `BrowserSettingsLayout`: the sign-in column's width, the app icon's and the account's initial's.
const SIGN_IN_WIDTH: f32 = 280.;
const ACCOUNT_ICON_SIZE: f32 = 64.;
const AVATAR_SIZE: f32 = 36.;
const LARGE_CONTROL_HEIGHT: f32 = 28.;

/// `BrowserHostedService.isEnabled`: this build talks to OpenArc's hosted service, so Accounts shows.
pub fn hosted_service_enabled() -> bool {
    true
}

#[derive(Clone, Debug, Default, PartialEq)]
enum Shares {
    #[default]
    Idle,
    Loading,
    Loaded(Vec<SharedLink>),
    Failed(String),
}

/// The ways to sign in to the account.
#[derive(Clone, Debug, Default, PartialEq)]
enum Methods {
    #[default]
    Idle,
    Loading,
    Loaded(SignInMethods),
    /// The server is from before they could change: no section.
    Unavailable,
    Failed(String),
}

/// The account as the panel shows it (`BrowserAccountStore`'s published state).
#[derive(Default)]
struct AccountModel {
    started: bool,
    server: Option<Arc<dyn AccountServer>>,
    binding: Option<Rc<dyn SyncBinding>>,
    session: Option<AuthSession>,
    binding_state: Option<CoreSyncBindingState>,
    providers: Option<Vec<String>>,
    loading_providers: bool,
    /// The last load of the sign-in methods failed: the pane offers Show Sign-In Options instead of loading again.
    providers_failed: bool,
    entering_email: bool,
    /// The email a code went to, while the code is typed.
    email_sign_in: Option<String>,
    can_resend: bool,
    signing_in: bool,
    deleting: bool,
    last_error: Option<String>,
    methods: Methods,
    /// Why the last change of a sign-in method failed, shown in their section.
    method_error: Option<String>,
    shares: Shares,
    shares_revision: u64,
    /// Bumped by each sign-in step, so a late answer of one superseded is dropped.
    generation: u64,
    /// A sign-in on a provider's page, while its small window shows.
    web_sign_in: Option<WebSignIn>,
}

/// A sign-in on a provider's page: the verifier whose challenge started it, and where the page shows. The Chrome
/// engine and Ladybird hand its end over.
struct WebSignIn {
    generation: u64,
    verifier: String,
    place: SignInPlace,
    /// Adds the provider to the signed-in account instead of signing in.
    is_link: bool,
}

/// Where a provider's page shows: a small window, or on Ladybird, which shows none, a tab of the front window (with
/// the window and the tab shown before it).
enum SignInPlace {
    Window(gpui::WindowHandle<crate::ui::small_window::SmallWindow>),
    Tab(gpui::WindowHandle<crate::ui::window::BrowserWindow>, Option<String>, String),
}

impl SignInPlace {
    fn is_window(&self, id: gpui::WindowId) -> bool {
        matches!(self, Self::Window(window) if window.window_id() == id)
    }

    /// Closes the page's window or tab.
    fn close(self, cx: &mut App) {
        match self {
            Self::Window(window) => {
                window.update(cx, |view, window, cx| view.close(window, cx)).ok();
            }
            // Only the engines without small windows show the page in a tab.
            Self::Tab(handle, previous, opened) => {
                crate::ui::window::windows::close_sign_in_tab(handle, previous, opened, cx)
            }
        }
    }
}

impl Global for AccountModel {}

impl AccountModel {
    /// Says why a provider's page did not end well, where it was opened from.
    fn web_sign_in_failed(&mut self, is_link: bool, error: String) {
        if is_link { self.method_error = Some(error) } else { self.last_error = Some(error) }
    }
}

fn message(error: &AccountError) -> String {
    match error {
        AccountError::Key(key) => t(key),
        AccountError::Message(message) => message.clone(),
    }
}

/// Reads the saved session at launch and hands it to sync.
pub(crate) fn load_account(cx: &mut App) {
    model(cx);
    // Closing the provider's window ends the sign-in, as the person's refusal there does.
    cx.on_window_closed(|cx, closed| {
        let Some(state) = cx.try_global::<AccountModel>() else { return };
        if state.web_sign_in.as_ref().is_some_and(|pending| pending.place.is_window(closed)) {
            let state = model(cx);
            state.web_sign_in = None;
            state.signing_in = false;
            refresh(cx);
        }
    })
    .detach();
}

/// Takes the address a provider's page ends a web sign-in at, and a shared page's Add to OpenArc link, from the
/// engines that hand them over: from launch on, before the account's session is read (on Windows and Linux the
/// credential store answers later). Once per process.
pub(crate) fn take_handed_over_links(cx: &mut App) {
    static TAKEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if TAKEN.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let (sender, receiver) = async_channel::unbounded::<(openarc_chrome::PageId, String)>();
    crate::engine::webkit::set_share_sender(sender.clone());
    // Ladybird's process on Linux and Windows hands it over too.
    #[cfg(any(target_os = "linux", windows))]
    {
        let sender = sender.clone();
        crate::engine::ladybird_host::set_sign_in_callback(move |page, url| {
            sender.try_send((page, url.to_owned())).ok();
        });
    }
    openarc_chrome::set_sign_in_callback(move |page, url| {
        sender.try_send((page, url.to_owned())).ok();
    });
    cx.spawn(async move |cx| {
        while let Ok((page, url)) = receiver.recv().await {
            cx.update(|cx| {
                // A page's registerProtocolHandler call, or its link to a scheme a chosen site opens (the Mac's
                // engine hands both over here).
                if crate::protocol_handlers::take_handoff(&url)
                    || crate::protocol_handlers::open_with_handler(page, &url)
                {
                    return;
                }
                crate::ui::window::windows::link_handed_over(page, &url, cx);
                match openarc_core::share::link_id(&url) {
                    Some(id) => crate::ui::window::windows::open_share_link(id, page, cx),
                    None if url
                        .split_once(':')
                        .is_some_and(|(scheme, _)| scheme.eq_ignore_ascii_case("openarc-auth")) =>
                    {
                        web_sign_in_returned(url, cx)
                    }
                    // The person may have removed a handler since the engine claimed its link.
                    None => {}
                }
            });
        }
    })
    .detach();
}

/// Whether the provider's page can end a sign-in here: the Chrome engine and Ladybird hand its callback over.
fn web_sign_in_available(cx: &App) -> bool {
    crate::WINDOWLESS
        || crate::ui::window::windows::engine(cx)
            .is_some_and(|(engine, _)| engine.name() == "chrome" || engine.name() == "ladybird")
}

/// Signs in on the provider's page in a small window, then exchanges the code it ends with for a session
/// (`signIn(with:)`).
fn sign_in_with_web(provider: String, cx: &mut App) {
    let Some(generation) = begin_sign_in(cx) else { return };
    open_provider_page(&provider, generation, false, cx);
}

/// Adds a provider to the signed-in account on its page. The generation stays: the account does not change.
fn link_provider(provider: &str, cx: &mut App) {
    let state = model(cx);
    if state.signing_in || state.session.is_none() {
        return;
    }
    state.signing_in = true;
    state.method_error = None;
    let generation = state.generation;
    open_provider_page(provider, generation, true, cx);
}

fn open_provider_page(provider: &str, generation: u64, is_link: bool, cx: &mut App) {
    let verifier = openarc_core::account::random_verifier();
    let url = account::base_url().and_then(|base_url| {
        if is_link {
            openarc_core::account::web_link_url(&base_url, provider, &verifier)
        } else {
            openarc_core::account::web_sign_in_url(&base_url, provider, &verifier)
        }
    });
    let place = url.and_then(|url| {
        // Ladybird and the system's web view show no small window: the page opens in a tab, which closes once the
        // person is back.
        if !crate::engine::switching::opens_small_windows() {
            let (handle, previous, opened) = crate::ui::window::windows::open_sign_in_tab(&url, cx)?;
            watch_sign_in_tab(handle, opened.clone(), cx);
            return Some(SignInPlace::Tab(handle, previous, opened));
        }
        crate::ui::small_window::open_sign_in(url, cx).map(SignInPlace::Window)
    });
    let state = model(cx);
    match place {
        Some(place) => state.web_sign_in = Some(WebSignIn { generation, verifier, place, is_link }),
        None => {
            state.signing_in = false;
            state.web_sign_in_failed(is_link, t("browser.sync.account.provider_failed"));
        }
    }
    refresh(cx);
}

/// The person can close the provider's tab before the callback arrives, even after a redirect.
pub(crate) fn is_sign_in_tab(tab: &str, cx: &App) -> bool {
    cx.try_global::<AccountModel>()
        .and_then(|state| state.web_sign_in.as_ref())
        .is_some_and(|pending| matches!(&pending.place, SignInPlace::Tab(_, _, opened) if opened == tab))
}

/// Closing the sign-in's tab ends the sign-in, as closing its small window does: checked each second while it runs.
fn watch_sign_in_tab(handle: gpui::WindowHandle<crate::ui::window::BrowserWindow>, tab: String, cx: &mut App) {
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            let ended = cx.update(|cx| {
                if !is_sign_in_tab(&tab, cx) {
                    return true;
                }
                if crate::ui::window::windows::has_tab(handle, &tab, cx) {
                    return false;
                }
                let state = model(cx);
                state.web_sign_in = None;
                state.signing_in = false;
                refresh(cx);
                true
            });
            if ended {
                break;
            }
        }
    })
    .detach();
}

/// The provider's page ended at `openarc-auth://callback?…`: its window closes, and the code goes to the server. A
/// refusal on the page ends the sign-in like closing it.
fn web_sign_in_returned(url: String, cx: &mut App) {
    let Some(pending) = model(cx).web_sign_in.take() else { return };
    pending.place.close(cx);
    if model(cx).generation != pending.generation {
        return;
    }
    let generation = pending.generation;
    match openarc_core::account::web_sign_in_code(&url) {
        Ok(code) if pending.is_link => {
            let verifier = pending.verifier;
            change_methods(cx, move |server, session| server.link_provider(session, &code, &verifier));
        }
        Ok(code) => {
            let verifier = pending.verifier;
            request(
                cx,
                move |server| server.exchange_web_sign_in(&code, &verifier),
                move |answer, cx| {
                    let state = model(cx);
                    if state.generation != generation {
                        return;
                    }
                    state.signing_in = false;
                    match answer.and_then(|session| complete_sign_in(session, cx)) {
                        Ok(()) => model(cx).shares = Shares::Idle,
                        Err(error) => model(cx).last_error = Some(message(&error)),
                    }
                },
            );
        }
        Err(error) => {
            let state = model(cx);
            state.signing_in = false;
            match error {
                openarc_core::account::CoreWebSignInCallbackError::Cancelled if pending.is_link => {}
                openarc_core::account::CoreWebSignInCallbackError::Cancelled => state.last_error = None,
                openarc_core::account::CoreWebSignInCallbackError::Expired => {
                    state.web_sign_in_failed(pending.is_link, t("browser.sync.account.sign_in_expired"))
                }
                _ => state.web_sign_in_failed(pending.is_link, t("browser.sync.account.provider_failed")),
            }
        }
    }
    refresh(cx);
}

/// Loads the ways to sign in once per sign-in.
fn load_methods(cx: &mut App) {
    if model(cx).methods == Methods::Idle {
        model(cx).methods = Methods::Loading;
        fetch_methods(cx);
    }
}

fn fetch_methods(cx: &mut App) {
    let state = model(cx);
    let Some(session) = state.session.clone() else { return };
    let generation = state.generation;
    request(
        cx,
        move |server| server.sign_in_methods(&session),
        move |answer, cx| {
            let state = model(cx);
            // An answer from before a change would undo it.
            if state.generation != generation || state.signing_in {
                return;
            }
            match answer {
                Ok(Some(methods)) => state.methods = Methods::Loaded(methods),
                Ok(None) => state.methods = Methods::Unavailable,
                Err(error) if state.methods == Methods::Loading => state.methods = Methods::Failed(message(&error)),
                // A list already shown stays.
                Err(_) => {}
            }
        },
    );
}

/// Links or unlinks a provider and shows the list the server answers with.
fn change_methods(
    cx: &mut App,
    change: impl FnOnce(&dyn AccountServer, &AuthSession) -> Result<SignInMethods, AccountError> + Send + 'static,
) {
    let state = model(cx);
    let Some(session) = state.session.clone() else { return };
    let generation = state.generation;
    state.signing_in = true;
    state.method_error = None;
    refresh(cx);
    request(
        cx,
        move |server| change(server.as_ref(), &session),
        move |answer, cx| {
            let state = model(cx);
            if state.generation != generation {
                return;
            }
            state.signing_in = false;
            match (answer, &mut state.methods) {
                (Ok(methods), Methods::Loaded(shown)) => {
                    let offered = std::mem::take(&mut shown.offered);
                    *shown = SignInMethods { offered, ..methods };
                }
                (Ok(_), methods) => *methods = Methods::Idle,
                (Err(error), _) => {
                    state.method_error = Some(message(&error));
                    // Another device may have changed them.
                    fetch_methods(cx);
                }
            }
        },
    );
}

/// The model, set up the first time: the saved session, if it is still this server's, and its binding, with sync
/// turned on for a profile that has not chosen yet (`BrowserAccountStore.init`, `enablesSyncOnSignIn`).
fn model(cx: &mut App) -> &mut AccountModel {
    if !cx.has_global::<AccountModel>() {
        cx.set_global(AccountModel::default());
    }
    if !cx.global::<AccountModel>().started {
        let base_url = account::base_url();
        let binding = crate::ui::sync::binding(cx);
        let state = cx.global_mut::<AccountModel>();
        state.started = true;
        #[cfg(feature = "ui-check")]
        {
            state.server = Some(Arc::new(account::StandInServer));
        }
        if let (Some(base_url), Some(binding)) = (base_url, binding) {
            state.server = Some(Arc::new(HttpAccountServer { base_url: base_url.clone() }));
            state.binding = Some(binding.clone());
            if binding.requires_sign_in() {
                state.last_error = Some(t("browser.sync.account.sign_in_again"));
            } else if let Some(session) = account::load_session() {
                if !session.belongs_to(&base_url) {
                    state.last_error = Some(t("browser.sync.account.sign_in_again"));
                } else {
                    match binding.binding_state(&session) {
                        Ok(mut binding_state) => {
                            if binding_state == CoreSyncBindingState::NeedsConsent && binding.enable(&session).is_ok() {
                                binding_state =
                                    binding.binding_state(&session).unwrap_or(CoreSyncBindingState::NeedsConsent);
                            }
                            if binding_state != CoreSyncBindingState::Paused {
                                binding.session_did_change(Some(&session));
                            }
                            state.session = Some(session);
                            state.binding_state = Some(binding_state);
                        }
                        Err(error) => state.last_error = Some(message(&error)),
                    }
                }
            }
        }
    }
    cx.global_mut::<AccountModel>()
}

/// Runs a server request off the main thread, then `done` with its answer.
fn request<T: Send + 'static>(
    cx: &mut App,
    work: impl FnOnce(Arc<dyn AccountServer>) -> T + Send + 'static,
    done: impl FnOnce(T, &mut App) + 'static,
) {
    let Some(server) = model(cx).server.clone() else { return };
    let task = cx.background_executor().spawn(async move { work(server) });
    cx.spawn(async move |cx| {
        let answer = task.await;
        cx.update(|cx| {
            done(answer, cx);
            refresh(cx);
        });
    })
    .detach();
}

fn load_providers(cx: &mut App) {
    let state = model(cx);
    if state.loading_providers || state.server.is_none() {
        return;
    }
    state.loading_providers = true;
    // Their own failure's message goes once they load; one from before (a session of another server) stays.
    let retry = std::mem::take(&mut state.providers_failed);
    request(
        cx,
        |server| server.providers(),
        move |answer, cx| {
            let state = model(cx);
            state.loading_providers = false;
            match answer {
                Ok(providers) => {
                    state.providers = Some(providers);
                    if retry {
                        state.last_error = None;
                    }
                }
                Err(error) => {
                    state.providers_failed = true;
                    state.last_error = Some(message(&error));
                }
            }
        },
    );
}

/// Starts a sign-in step, unless one runs; its generation.
fn begin_sign_in(cx: &mut App) -> Option<u64> {
    let state = model(cx);
    if state.signing_in {
        return None;
    }
    state.signing_in = true;
    state.generation += 1;
    Some(state.generation)
}

fn request_email_code(email: String, cx: &mut App) {
    let Some(email) = openarc_core::account::sign_in_email(&email) else {
        model(cx).last_error = Some(t("browser.sync.account.invalid_email"));
        refresh(cx);
        return;
    };
    let Some(generation) = begin_sign_in(cx) else { return };
    refresh(cx);
    let sent = email.clone();
    request(
        cx,
        move |server| server.start_email_sign_in(&sent),
        move |answer, cx| {
            let state = model(cx);
            if state.generation != generation {
                return;
            }
            state.signing_in = false;
            match answer {
                Ok(resend_in) => {
                    state.email_sign_in = Some(email);
                    state.can_resend = false;
                    state.last_error = None;
                    // Another code can be asked for once the server allows it.
                    cx.spawn(async move |cx| {
                        cx.background_executor().timer(Duration::from_secs(resend_in.max(0) as u64)).await;
                        cx.update(|cx| {
                            let state = model(cx);
                            if state.generation == generation && state.email_sign_in.is_some() {
                                state.can_resend = true;
                                refresh(cx);
                            }
                        });
                    })
                    .detach();
                }
                Err(error) => state.last_error = Some(message(&error)),
            }
        },
    );
}

fn sign_in_with_code(code: String, cx: &mut App) {
    let Some(email) = model(cx).email_sign_in.clone() else { return };
    // Codes pasted from the email may carry spaces.
    let Some(code) = openarc_core::account::sign_in_code(&code) else {
        model(cx).last_error = Some(t("browser.sync.account.invalid_code"));
        refresh(cx);
        return;
    };
    let Some(generation) = begin_sign_in(cx) else { return };
    refresh(cx);
    request(
        cx,
        move |server| server.verify_email_sign_in(&email, &code),
        move |answer, cx| {
            let state = model(cx);
            if state.generation != generation {
                return;
            }
            state.signing_in = false;
            match answer.and_then(|session| complete_sign_in(session, cx)) {
                Ok(()) => {
                    let state = model(cx);
                    state.email_sign_in = None;
                    state.can_resend = false;
                    state.shares = Shares::Idle;
                }
                Err(error) => model(cx).last_error = Some(message(&error)),
            }
        },
    );
}

/// Saves the session and binds the profile to it, turning sync on: signing in is the consent (`completeSignIn`).
fn complete_sign_in(session: AuthSession, cx: &mut App) -> Result<(), AccountError> {
    let state = model(cx);
    let Some(binding) = state.binding.clone() else {
        return Err(AccountError::Key("browser.sync.account.unavailable"));
    };
    if !account::base_url().is_some_and(|base_url| session.belongs_to(&base_url)) {
        return Err(AccountError::Key("browser.sync.account.sign_in_again"));
    }
    if binding.binding_state(&session)? == CoreSyncBindingState::DifferentAccount {
        return Err(AccountError::Key("browser.sync.account.different_owner"));
    }
    if !account::save_session(&session) {
        return Err(AccountError::Key("browser.sync.account.unavailable"));
    }
    binding.complete_authentication(&session)?;
    let mut binding_state = binding.binding_state(&session)?;
    state.last_error = None;
    if binding_state == CoreSyncBindingState::NeedsConsent {
        // A profile that cannot start syncing still signs in and offers Enable.
        match binding.enable(&session) {
            Ok(()) => binding_state = binding.binding_state(&session)?,
            Err(error) => state.last_error = Some(message(&error)),
        }
    }
    binding.session_did_change(Some(&session));
    state.session = Some(session);
    state.binding_state = Some(binding_state);
    Ok(())
}

fn cancel_email_sign_in(cx: &mut App) {
    let state = model(cx);
    state.generation += 1;
    state.signing_in = false;
    state.email_sign_in = None;
    state.can_resend = false;
    state.last_error = None;
    refresh(cx);
}

/// The Sync switch, and Enable: on adopts or resumes the profile, off pauses it (`setSyncEnabled`).
fn set_sync_enabled(enabled: bool, cx: &mut App) {
    let state = model(cx);
    let (Some(session), Some(binding)) = (state.session.clone(), state.binding.clone()) else { return };
    let result = match openarc_core::account::sync_switch_action(enabled, state.binding_state) {
        openarc_core::account::CoreSyncSwitchAction::Enable => binding.enable(&session),
        openarc_core::account::CoreSyncSwitchAction::Resume => binding.resume(&session),
        openarc_core::account::CoreSyncSwitchAction::Pause => binding.suspend(),
        openarc_core::account::CoreSyncSwitchAction::Nothing => return,
    };
    match result.and_then(|()| binding.binding_state(&session)) {
        Ok(binding_state) => {
            if binding_state == CoreSyncBindingState::Enabled {
                binding.session_did_change(Some(&session));
            }
            state.binding_state = Some(binding_state);
            state.last_error = None;
        }
        Err(error) => state.last_error = Some(message(&error)),
    }
    refresh(cx);
}

/// Requires a new sign-in, then removes the credentials; the profile keeps its owner and cursor (`signOut`).
fn sign_out(cx: &mut App) {
    let state = model(cx);
    state.generation += 1;
    state.signing_in = false;
    state.email_sign_in = None;
    state.entering_email = false;
    state.session = None;
    state.binding_state = None;
    state.last_error = None;
    state.shares = Shares::Idle;
    state.methods = Methods::Idle;
    state.method_error = None;
    let page = state.web_sign_in.take();
    let mut failures = Vec::new();
    if let Some(binding) = &state.binding {
        binding.session_did_change(None);
        if let Err(error) = binding.sign_out() {
            failures.push(message(&error));
        }
    }
    if !account::clear_session() {
        failures.push(t("browser.sync.account.unavailable"));
    }
    if !failures.is_empty() {
        state.last_error = Some(failures.join("\n"));
    }
    // A provider being added has no account to go to.
    if let Some(page) = page {
        page.place.close(cx);
    }
    refresh(cx);
}

// MARK: - The account without a window

/// The account as `openarc account` prints it in headless mode (`crate::headless`): whether this build has a server,
/// who is signed in, whether the profile syncs, and an email a code went to.
pub(crate) fn command_line_status(cx: &mut App) -> serde_json::Value {
    let last_sync = crate::ui::sync::last_sync(cx)
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|since| since.as_secs());
    let state = model(cx);
    let sync = state.binding_state.map(|binding| match binding {
        CoreSyncBindingState::Enabled => "on",
        CoreSyncBindingState::Paused => "paused",
        CoreSyncBindingState::NeedsConsent => "off",
        CoreSyncBindingState::DifferentAccount => "another account's profile",
    });
    serde_json::json!({
        "available": state.server.is_some() && state.binding.is_some(),
        "server": account::base_url(),
        "signedIn": state.session.is_some(),
        "email": state.session.as_ref().and_then(|session| session.user_email.clone()),
        "sync": sync,
        "lastSync": last_sync,
        "codeSentTo": state.email_sign_in,
        "error": state.last_error,
    })
}

/// The server and a new sign-in step's generation, for a step the command line starts.
fn begin_command_line_step(cx: &mut App) -> Result<(Arc<dyn AccountServer>, u64), String> {
    let state = model(cx);
    let (Some(server), Some(_)) = (state.server.clone(), state.binding.clone()) else {
        return Err("This OpenArc has no account server or keeps its session in memory, so it cannot sign in.".into());
    };
    if let Some(session) = &state.session {
        let who = session.user_email.clone().unwrap_or_else(|| "an account".into());
        return Err(format!("Already signed in as {who}. To change accounts, run `openarc account signout` first."));
    }
    let generation = begin_sign_in(cx).ok_or("Another sign-in step is running. Try again in a moment.")?;
    Ok((server, generation))
}

/// `openarc account signin <email>`: asks the server to email a code, as the panel's email step does.
pub(crate) async fn command_line_send_code(email: String, cx: &gpui::AsyncApp) -> Result<serde_json::Value, String> {
    let email = openarc_core::account::sign_in_email(&email).ok_or_else(|| t("browser.sync.account.invalid_email"))?;
    let (server, generation) = cx.update(begin_command_line_step)?;
    let sent = email.clone();
    let answer = cx.background_executor().spawn(async move { server.start_email_sign_in(&sent) }).await;
    cx.update(|cx| {
        let state = model(cx);
        if state.generation != generation {
            return Err("Another sign-in step replaced this one.".to_owned());
        }
        state.signing_in = false;
        let result = match answer {
            Ok(resend_in) => {
                state.email_sign_in = Some(email.clone());
                state.can_resend = false;
                state.last_error = None;
                Ok(serde_json::json!({ "codeSentTo": email, "resendIn": resend_in }))
            }
            Err(error) => Err(message(&error)),
        };
        refresh(cx);
        result
    })
}

/// `openarc account verify <code> [email]`: signs in with the emailed code and binds the profile, exactly as the
/// panel does (`complete_sign_in`). The email is the one the code went to, unless the command names it.
pub(crate) async fn command_line_verify_code(
    code: String,
    email: Option<String>,
    cx: &gpui::AsyncApp,
) -> Result<serde_json::Value, String> {
    let code = openarc_core::account::sign_in_code(&code).ok_or_else(|| t("browser.sync.account.invalid_code"))?;
    let email = match email {
        Some(email) => {
            openarc_core::account::sign_in_email(&email).ok_or_else(|| t("browser.sync.account.invalid_email"))?
        }
        None => cx.update(|cx| model(cx).email_sign_in.clone()).ok_or(
            "No code was asked for since OpenArc started. Run `openarc account signin <email>`, or name the email:              `openarc account verify <code> <email>`.",
        )?,
    };
    let (server, generation) = cx.update(begin_command_line_step)?;
    let answer = cx.background_executor().spawn(async move { server.verify_email_sign_in(&email, &code) }).await;
    cx.update(|cx| {
        let state = model(cx);
        if state.generation != generation {
            return Err("Another sign-in step replaced this one.".to_owned());
        }
        state.signing_in = false;
        let result = match answer.and_then(|session| complete_sign_in(session, cx)) {
            Ok(()) => {
                let state = model(cx);
                state.email_sign_in = None;
                state.can_resend = false;
                state.shares = Shares::Idle;
                Ok(command_line_status(cx))
            }
            Err(error) => {
                let text = message(&error);
                model(cx).last_error = Some(text.clone());
                Err(text)
            }
        };
        refresh(cx);
        result
    })
}

/// `openarc account signout`: as the panel's Sign Out.
pub(crate) fn command_line_sign_out(cx: &mut App) -> serde_json::Value {
    sign_out(cx);
    command_line_status(cx)
}

fn load_shares(cx: &mut App) {
    let state = model(cx);
    let Some(session) = state.session.clone() else { return };
    if state.shares != Shares::Idle {
        return;
    }
    state.shares = Shares::Loading;
    state.shares_revision += 1;
    let revision = state.shares_revision;
    let generation = state.generation;
    request(
        cx,
        move |server| server.shared_links(&session),
        move |answer, cx| {
            let state = model(cx);
            if state.generation != generation || state.shares_revision != revision || state.shares != Shares::Loading {
                return;
            }
            state.shares = match answer {
                Ok(links) => Shares::Loaded(links),
                Err(error) => Shares::Failed(message(&error)),
            };
        },
    );
}

pub(super) fn render(
    view: &mut SettingsWindow,
    colors: &Colors,
    window: &mut Window,
    cx: &mut Context<SettingsWindow>,
) -> Vec<AnyElement> {
    let signed_in = model(cx).session.is_some();
    let mut elements = Vec::new();
    if signed_in {
        elements.push(controls::card(signed_in_rows(colors, cx), colors).person_only().into_any_element());
        load_methods(cx);
        let methods = method_rows(colors, cx);
        if !methods.is_empty() {
            elements.push(
                controls::section(t("browser.sync.account.method.methods"), methods, colors)
                    .person_only()
                    .into_any_element(),
            );
        }
        load_shares(cx);
        elements.push(
            controls::section(t("browser.settings.shared_links"), shared_link_rows(colors, cx), colors)
                .into_any_element(),
        );
    } else {
        let state = model(cx);
        // A message from before, as a session of another server, still lets the sign-in methods load
        // (`viewWillAppear`); only their own failure waits for Show Sign-In Options.
        if state.server.is_some() && state.providers.is_none() && !state.providers_failed {
            load_providers(cx);
        }
        let panel = sign_in_panel(view, colors, window, cx);
        elements.push(controls::card(vec![panel], colors).person_only().into_any_element());
    }
    elements
}

/// OpenArc as the default browser, and whether it asks again.
pub(super) fn default_browser_rows(colors: &Colors) -> Vec<AnyElement> {
    let default_browser = openarc_native::settings::is_default_browser();
    let button = controls::button(
        "browser.settings.default-browser",
        t("browser.settings.default_browser.action"),
        !default_browser && crate::launch::may_change_system_handlers(),
        colors,
        |_, cx| {
            crate::ui::default_browser_prompt::make_default();
            refresh(cx);
        },
    );
    vec![
        controls::setting_row(
            t(if default_browser {
                "browser.onboarding.default_done"
            } else {
                "browser.settings.default_browser.prompt"
            }),
            None,
            button,
            colors,
        )
        .into_any_element(),
        super::toggle(
            "default-browser-ask-again",
            "browser.settings.default_browser.ask_again",
            None,
            crate::ui::default_browser_prompt::ENABLED,
            true,
            colors,
            |_, _| {},
        ),
    ]
}

/// The signed-in account: its initial in a circle, the address and this device, Sign Out; the binding's row; an
/// error; Delete Account….
fn signed_in_rows(colors: &Colors, cx: &mut Context<SettingsWindow>) -> Vec<AnyElement> {
    let state = model(cx);
    let Some(session) = state.session.clone() else { return Vec::new() };
    let binding_state = state.binding_state;
    let last_error = state.last_error.clone();
    let deleting = state.deleting;
    let name = session.user_email.clone().unwrap_or_else(|| t("browser.sync.account.signed_in"));
    let initial = name.chars().next().map(|initial| initial.to_uppercase().collect::<String>()).unwrap_or_default();
    let avatar = div()
        .flex_none()
        .size(px(AVATAR_SIZE))
        .rounded_full()
        .bg(crate::ui::theme::accent_color())
        .flex()
        .items_center()
        .justify_center()
        .child(controls::text(initial, 16., FontWeight::SEMIBOLD, gpui::white()));
    let text =
        div().flex().flex_col().gap(px(2.)).child(controls::text(name, 14., FontWeight::SEMIBOLD, colors.label)).child(
            controls::text(
                tf("browser.sync.account.device", &[&session.device_id]),
                12.,
                FontWeight::NORMAL,
                colors.secondary,
            ),
        );
    let sign_out_button = controls::button(
        "browser.settings.account.sign-out",
        t("browser.sync.account.sign_out"),
        true,
        colors,
        |window, cx| {
            sign_out(cx);
            window.refresh();
        },
    );
    let mut rows = vec![
        div()
            .py(px(4.))
            .child(controls::row(
                div().flex().flex_row().items_center().gap(px(12.)).child(avatar).child(text),
                sign_out_button,
            ))
            .into_any_element(),
    ];
    match binding_state {
        Some(CoreSyncBindingState::NeedsConsent) => {
            let enable = controls::button(
                "browser.settings.account.enable",
                t("browser.sync.account.enable"),
                true,
                colors,
                |window, cx| {
                    set_sync_enabled(true, cx);
                    window.refresh();
                },
            );
            rows.push(
                controls::row(
                    controls::title_detail(
                        t("browser.sync.account.enable"),
                        Some(t("browser.sync.account.enable_detail")),
                        colors,
                    ),
                    enable,
                )
                .into_any_element(),
            );
        }
        Some(CoreSyncBindingState::DifferentAccount) => {
            rows.push(note(t("browser.sync.account.different_owner"), colors));
        }
        Some(state @ (CoreSyncBindingState::Enabled | CoreSyncBindingState::Paused)) => {
            rows.push(sync_row(state == CoreSyncBindingState::Enabled, colors, cx));
        }
        None => {}
    }
    if let Some(error) = last_error {
        rows.push(error_note(error, colors));
    }
    let delete = controls::button(
        "browser.settings.account.delete",
        t(if deleting { "browser.sync.account.deleting" } else { "browser.sync.account.delete" }),
        !deleting,
        colors,
        |window, cx| {
            confirm_deletion(window, cx);
            window.refresh();
        },
    );
    rows.push(
        controls::row(
            // A wrapping label's lines sit 16 pt apart, in the row's height for 15 pt ones.
            controls::text(t("browser.sync.account.delete_detail"), 12., FontWeight::NORMAL, colors.secondary)
                .line_height(px(16.))
                .my(px(-1.)),
            delete,
        )
        .into_any_element(),
    );
    rows
}

/// The line under Sync Sidebar (`syncRow`).
#[derive(Clone, Copy, Debug, PartialEq)]
enum SyncStatus {
    Paused,
    LastSynced(std::time::SystemTime),
    Syncing,
}

/// Paused while the switch is off; on, when a step last reached the server, else Syncing…. A step the server refuses
/// (401, a session whose account it no longer has) only goes to the log (`ui::sync`), as the Mac app's
/// `BrowserSyncService` reports it only: the switch stays on and the line at Syncing…, and sharing then says to sign
/// in again.
fn sync_status(on: bool, last_sync: Option<std::time::SystemTime>) -> SyncStatus {
    match (on, last_sync) {
        (false, _) => SyncStatus::Paused,
        (true, Some(date)) => SyncStatus::LastSynced(date),
        (true, None) => SyncStatus::Syncing,
    }
}

/// Sync Sidebar: the switch pauses and resumes the profile's sync, and the line under it says when it last reached
/// the server.
fn sync_row(on: bool, colors: &Colors, cx: &App) -> AnyElement {
    let status = match sync_status(on, crate::ui::sync::last_sync(cx)) {
        SyncStatus::Paused => t("browser.sync.account.paused"),
        SyncStatus::LastSynced(date) => {
            let seconds = date.duration_since(std::time::UNIX_EPOCH).map_or(0., |since| since.as_secs_f64());
            tf("browser.sync.account.last_synced", &[&super::date_time(seconds)])
        }
        SyncStatus::Syncing => t("browser.sync.account.syncing"),
    };
    let dot_color = if on { controls::SystemColor::Green.rgba(colors.dark) } else { colors.tertiary };
    let detail = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .child(div().flex_none().size(px(7.)).rounded_full().bg(dot_color))
        .child(controls::text(status, 12., FontWeight::NORMAL, colors.secondary));
    let label = div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(controls::text(t("browser.sync.account.sync_sidebar"), 13., FontWeight::NORMAL, colors.label))
        .child(detail);
    let switch = controls::switch(
        "browser.settings.account.sync",
        t("browser.sync.account.sync_sidebar"),
        on,
        true,
        colors,
        |enabled, window, cx| {
            set_sync_enabled(enabled, cx);
            window.refresh();
        },
    );
    controls::row(label, switch).into_any_element()
}

/// A secondary note in a card, 10 pt above and below (`BrowserSettingsViewController.note`).
fn note(value: String, colors: &Colors) -> AnyElement {
    let shown = controls::text(value.clone(), 12., FontWeight::NORMAL, colors.secondary);
    controls::spoken(format!("browser.settings.note.{value}"), value, div().py(px(10.)).child(shown)).into_any_element()
}

fn error_note(error: String, colors: &Colors) -> AnyElement {
    let glyph = crate::ui::symbols::symbol("exclamationmark.triangle.fill", 12., crate::ui::symbols::Weight::Regular);
    let shown = div()
        .py(px(10.))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .child(
            gpui::svg()
                .path(glyph.path)
                .w(glyph.size.width)
                .h(glyph.size.height)
                .text_color(controls::SystemColor::Red.rgba(colors.dark)),
        )
        .child(controls::text(error.clone(), 12., FontWeight::NORMAL, colors.secondary));
    controls::spoken("browser.settings.error", error, shown).into_any_element()
}

fn provider_name(provider: &str) -> &'static str {
    match provider {
        "apple" => "Apple",
        "google" => "Google",
        _ => "GitHub",
    }
}

/// The ways to sign in: the email a code goes to, which always stays, and each provider with Connect or Disconnect.
fn method_rows(colors: &Colors, cx: &mut Context<SettingsWindow>) -> Vec<AnyElement> {
    let web = web_sign_in_available(cx);
    let state = model(cx);
    let busy = state.signing_in || state.deleting;
    let mut rows = match state.methods.clone() {
        // The section comes with its rows: a server from before linking has none.
        Methods::Idle | Methods::Loading | Methods::Unavailable => Vec::new(),
        Methods::Failed(error) => {
            let retry = controls::button(
                "browser.settings.sign-in-methods.retry",
                t("browser.settings.shared_links.retry"),
                true,
                colors,
                |window, cx| {
                    model(cx).methods = Methods::Idle;
                    load_methods(cx);
                    window.refresh();
                },
            );
            vec![controls::row(error_note(error, colors), retry).into_any_element()]
        }
        Methods::Loaded(methods) => {
            let email = methods.email.clone().map(|email| {
                let label = controls::title_detail(t("browser.sync.account.email_placeholder"), Some(email), colors);
                controls::row(label, div()).into_any_element()
            });
            let providers = methods.providers().into_iter().map(|(provider, linked)| {
                let name = provider_name(provider);
                let (detail, title, enabled) = match linked {
                    Some(linked) if !linked.can_unlink => {
                        (Some(t("browser.sync.account.method.last_way")), "disconnect", false)
                    }
                    Some(linked) => (linked.email.clone(), "disconnect", !busy),
                    None => (Some(t("browser.sync.account.method.not_connected")), "connect", !busy && web),
                };
                let is_linked = linked.is_some();
                let button = controls::button(
                    SharedString::from(format!("browser.settings.sign-in-methods.{provider}")),
                    t(&format!("browser.sync.account.method.{title}")),
                    enabled,
                    colors,
                    move |window, cx| {
                        if is_linked {
                            confirm_unlinking(provider, window, cx);
                        } else {
                            link_provider(provider, cx);
                        }
                        window.refresh();
                    },
                );
                controls::row(controls::title_detail(name.to_owned(), detail, colors), button).into_any_element()
            });
            email.into_iter().chain(providers).collect()
        }
    };
    if let Some(error) = model(cx).method_error.clone().filter(|_| !rows.is_empty()) {
        rows.push(error_note(error, colors));
    }
    rows
}

/// Disconnect asks first.
fn confirm_unlinking(provider: &'static str, window: &mut Window, cx: &mut App) {
    let name = provider_name(provider);
    confirm_account_action(
        window,
        cx,
        &tf("browser.sync.account.method.disconnect_title", &[name]),
        &tf("browser.sync.account.method.disconnect_detail", &[name]),
        account_action_buttons(t("browser.sync.account.delete_cancel"), t("browser.sync.account.method.disconnect")),
        move |cx| {
            if !model(cx).signing_in {
                change_methods(cx, move |server, session| server.unlink_provider(session, provider));
            }
        },
    );
}

/// The account's shared links: a note while they load, when there are none, or when they did not come.
fn shared_link_rows(colors: &Colors, cx: &mut Context<SettingsWindow>) -> Vec<AnyElement> {
    let generation = model(cx).generation;
    match model(cx).shares.clone() {
        Shares::Idle | Shares::Loading => vec![note(t("browser.settings.shared_links.loading"), colors)],
        Shares::Failed(message) => {
            let retry = controls::button(
                "browser.settings.shared-links.retry",
                t("browser.settings.shared_links.retry"),
                true,
                colors,
                |window, cx| {
                    model(cx).shares = Shares::Idle;
                    load_shares(cx);
                    window.refresh();
                },
            );
            vec![controls::row(error_note(message, colors), retry).into_any_element()]
        }
        Shares::Loaded(links) if links.is_empty() => {
            vec![note(t("browser.settings.shared_links.empty"), colors)]
        }
        Shares::Loaded(links) => links
            .into_iter()
            .map(|link| {
                let url = link.share_url.clone();
                let copy = controls::button(
                    SharedString::from(format!("browser.settings.shared-link.copy.{}", link.id)),
                    t("browser.settings.shared_links.copy"),
                    true,
                    colors,
                    move |_, cx| {
                        if model(cx).generation == generation {
                            crate::ui::page_link::copy_shared_link(&url, cx);
                        }
                    },
                );
                let stopped = link.clone();
                let stop = controls::button(
                    SharedString::from(format!("browser.settings.shared-link.stop.{}", link.id)),
                    t("browser.settings.shared_links.stop"),
                    true,
                    colors,
                    move |window, cx| {
                        if model(cx).generation == generation {
                            confirm_stop_sharing(&stopped, window, cx);
                        }
                    },
                );
                let symbol = match link.kind.as_str() {
                    "space" => "square.stack",
                    "folder" => "folder",
                    "easel" => "scribble.variable",
                    "boost" => "paintbrush.pointed",
                    "split" => "rectangle.split.2x1",
                    _ => "quote.opening",
                };
                let glyph = crate::ui::symbols::symbol(symbol, 13., crate::ui::symbols::Weight::Regular);
                let label = div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        gpui::svg()
                            .path(glyph.path)
                            .w(glyph.size.width)
                            .h(glyph.size.height)
                            .text_color(colors.secondary),
                    )
                    .child(controls::title_detail(link.title.clone(), Some(shared_link_detail(&link)), colors));
                let buttons = div().flex().flex_row().items_center().gap(px(8.)).child(copy).child(stop);
                controls::row(label, buttons).into_any_element()
            })
            .collect(),
    }
}

/// What a shared link's row says under its title (`sharedLinkRow`): its kind, its tabs or the quote, and the day it
/// was last shared.
fn shared_link_detail(link: &SharedLink) -> String {
    let kind = match link.kind.as_str() {
        "space" => t("browser.share.kind.space"),
        "folder" => t("browser.share.kind.folder"),
        "easel" => t("browser.share.kind.easel"),
        "boost" => t("browser.share.kind.boost"),
        "split" => t("browser.share.split.fallback"),
        _ => t("browser.share.kind.quote"),
    };
    let mut parts = vec![kind];
    match link.kind.as_str() {
        "quote" => parts.extend(link.excerpt.as_ref().map(|excerpt| format!("“{excerpt}”"))),
        "boost" => parts.extend(link.excerpt.clone()),
        "easel" => {}
        _ => parts.push(if link.item_count == 1 {
            t("browser.share.count.tab")
        } else {
            crate::ui::settings::strings::tf("browser.share.count.tabs", &[&link.item_count.to_string()])
        }),
    }
    parts.extend(link.updated_at.map(super::short_date));
    parts.join(" · ")
}

/// The first button handles Return. Escape and dismissal also keep the link live.
fn account_action_buttons(cancel: String, action: String) -> [gpui::PromptButton; 2] {
    [gpui::PromptButton::cancel(cancel), gpui::PromptButton::destructive(action)]
}

fn confirmed_for_account(answer: Option<usize>, requested: u64, current: u64) -> bool {
    answer == Some(1) && requested == current
}

/// Attach to the Settings window that owns the button, even if another window is key.
fn confirm_account_action(
    window: &mut Window,
    cx: &mut App,
    title: &str,
    detail: &str,
    buttons: [gpui::PromptButton; 2],
    confirm: impl FnOnce(&mut App) + 'static,
) {
    if !crate::ui::dialogs::can_prompt(window) {
        return;
    }
    let generation = model(cx).generation;
    let answer =
        crate::ui::dialogs::for_person(|| window.prompt(gpui::PromptLevel::Warning, title, Some(detail), &buttons, cx));
    cx.spawn(async move |cx| {
        let choice = answer.await.ok();
        cx.update(|cx| {
            if confirmed_for_account(choice, generation, model(cx).generation) {
                confirm(cx);
            }
        });
    })
    .detach();
}

/// Stop Sharing asks first; the link then stops working for everyone (`confirmStopSharing`).
fn confirm_stop_sharing(link: &SharedLink, window: &mut Window, cx: &mut App) {
    let link = link.clone();
    confirm_account_action(
        window,
        cx,
        &crate::ui::settings::strings::tf("browser.settings.shared_links.stop.title", &[&link.title]),
        &t("browser.settings.shared_links.stop.detail"),
        account_action_buttons(t("browser.share.cancel"), t("browser.settings.shared_links.stop")),
        move |cx| stop_sharing(&link, cx),
    );
}

/// Stops sharing the link on the server and drops it from the list.
fn stop_sharing(link: &SharedLink, cx: &mut App) {
    let Some(session) = model(cx).session.clone() else { return };
    let generation = model(cx).generation;
    let id = link.id.clone();
    let task = cx.background_executor().spawn(async move {
        crate::share::ShareServer::current()
            .map_or(Err(crate::share::ShareError::SignedOut), |server| server.remove(&id, &session))
    });
    let id = link.id.clone();
    cx.spawn(async move |cx| {
        let removed = task.await;
        cx.update(|cx| {
            if model(cx).generation != generation {
                return;
            }
            match removed {
                Ok(()) => {
                    let state = model(cx);
                    match &mut state.shares {
                        Shares::Loaded(links) => links.retain(|link| link.id != id),
                        // A list requested before the deletion may still include this link.
                        Shares::Loading => state.shares = Shares::Idle,
                        _ => {}
                    }
                }
                Err(error) => {
                    let detail = match error {
                        crate::share::ShareError::SignedOut => t("browser.share.signed_out"),
                        crate::share::ShareError::TooManyRequests(Some(message))
                        | crate::share::ShareError::Rejected(Some(message))
                        | crate::share::ShareError::Server(Some(message)) => message,
                        _ => t("browser.share.failed.detail"),
                    };
                    crate::ui::dialogs::alert_then(
                        cx,
                        &t("browser.share.failed"),
                        &detail,
                        &[crate::ui::settings::ts("browser.js_dialog.ok")],
                        |_, _| {},
                    );
                }
            }
            refresh(cx);
        });
    })
    .detach();
}

/// A link was shared from a window: the list loads again the next time Accounts shows.
pub(crate) fn shares_changed(cx: &mut App) {
    if cx.has_global::<AccountModel>() {
        cx.global_mut::<AccountModel>().shares = Shares::Idle;
        refresh(cx);
    }
}

/// Delete Account…, which asks first; the server deletes the account, then this profile forgets it.
fn confirm_deletion(window: &mut Window, cx: &mut App) {
    use super::ts;
    if !crate::ui::dialogs::can_prompt(window) || model(cx).deleting {
        return;
    }
    let generation = model(cx).generation;
    window
        .spawn(cx, async move |cx| {
            let question = openarc_native::Confirmation {
                title: ts("browser.sync.account.delete_title"),
                message: ts("browser.sync.account.delete_message"),
                confirm: ts("browser.sync.account.delete_confirm"),
                cancel: ts("browser.sync.account.delete_cancel"),
                suppression: super::profiles::DataPages::current()
                    .can_clear(crate::profiles::WINDOW_PROFILE)
                    .then(|| ts("browser.settings.profiles.clear_browsing_data")),
            };
            let style =
                openarc_native::ConfirmationStyle { icon: Some("trash"), destructive: true, cancel_by_default: true };
            let (confirmed, clear) = crate::ui::dialogs::confirm_styled(cx, &question, style, true).await;
            cx.update(|_, cx| {
                if confirmed && generation == model(cx).generation && !model(cx).deleting {
                    delete_account(clear, cx);
                }
            })
            .ok();
        })
        .detach();
}

/// This is a request to open the browser's own confirmation, never consent to erase anything.
fn after_deletion(clear: bool) -> Option<(&'static str, &'static str)> {
    // Accounts is bound to the primary profile, even if a secondary window is now in front.
    clear.then_some((crate::profiles::WINDOW_PROFILE, super::profiles::CLEAR_DATA_URL))
}

/// Deletes the account on the server, then this profile forgets it.
fn delete_account(clear: bool, cx: &mut App) {
    let state = model(cx);
    let Some(session) = state.session.clone() else { return };
    let generation = state.generation;
    state.deleting = true;
    refresh(cx);
    request(
        cx,
        move |server| server.delete_account(&session),
        move |answer, cx| {
            let state = model(cx);
            state.deleting = false;
            if state.generation != generation {
                return;
            }
            match answer {
                Ok(()) => {
                    let forgotten = match state.binding.clone() {
                        Some(binding) => binding.forget_account(&account::clear_session),
                        None if account::clear_session() => Ok(()),
                        None => Err(AccountError::Key("browser.sync.account.unavailable")),
                    };
                    let state = model(cx);
                    state.session = None;
                    state.binding_state = None;
                    state.shares = Shares::Idle;
                    state.methods = Methods::Idle;
                    state.method_error = None;
                    state.last_error = forgotten.err().map(|error| message(&error));
                    crate::ui::dialogs::alert_then(
                        cx,
                        &t("browser.sync.account.deleted_title"),
                        &t("browser.sync.account.deleted_message"),
                        &[&t("browser.js_dialog.ok")],
                        move |_, cx| {
                            if let Some((profile, url)) = after_deletion(clear) {
                                super::profiles::open_data_page(profile.to_owned(), url, cx);
                            }
                        },
                    );
                }
                Err(error) => state.last_error = Some(message(&error)),
            }
        },
    );
}

/// Signed out: the app's icon and what an account is for above the server's sign-in methods, all centered.
fn sign_in_panel(
    view: &mut SettingsWindow,
    colors: &Colors,
    window: &mut Window,
    cx: &mut Context<SettingsWindow>,
) -> AnyElement {
    let icon = view.picture("application-icon", || crate::ui::assets::application_icon_png(64., 2.));
    let state = model(cx);
    // The windowless check's server needs no profile that syncs.
    let configured = state.server.is_some() && (state.binding.is_some() || crate::WINDOWLESS);
    let detail = if configured {
        t("browser.settings.accounts.sign_in_detail")
    } else if account::base_url().is_none() {
        t("browser.sync.account.server_not_configured")
    } else {
        t("browser.sync.account.unavailable")
    };
    let last_error = state.last_error.clone();
    let mut panel = div()
        .w_full()
        .py(px(22.))
        .flex()
        .flex_col()
        .items_center()
        .child(match icon {
            Some(icon) => controls::picture(&icon, ACCOUNT_ICON_SIZE).into_any_element(),
            None => div().size(px(ACCOUNT_ICON_SIZE)).into_any_element(),
        })
        .child(controls::spoken(
            "browser.settings.account.title",
            t("browser.settings.accounts.sign_in_title"),
            div().mt(px(14.)).child(controls::text(
                t("browser.settings.accounts.sign_in_title"),
                17.,
                FontWeight::SEMIBOLD,
                colors.label,
            )),
        ))
        .child(controls::spoken(
            "browser.settings.account.detail",
            detail.clone(),
            div().mt(px(4.)).max_w(px(SIGN_IN_WIDTH + 80.)).text_center().child(controls::text(
                detail,
                13.,
                FontWeight::NORMAL,
                colors.secondary,
            )),
        ));
    if configured {
        let rows = sign_in_rows(view, colors, window, cx);
        if !rows.is_empty() {
            panel = panel.child(div().mt(px(18.)).flex().flex_col().items_center().gap(px(10.)).children(rows));
        }
    }
    if let Some(error) = last_error {
        panel = panel.child(controls::spoken(
            "browser.settings.account.error",
            error.clone(),
            div().mt(px(10.)).max_w(px(SIGN_IN_WIDTH)).text_center().child(controls::text(
                error,
                12.,
                FontWeight::NORMAL,
                colors.error,
            )),
        ));
    }
    panel.into_any_element()
}

/// A text field as wide as the sign-in column, large, that assistive technology can put the keys in.
fn sign_in_field(
    view: &mut SettingsWindow,
    key: &str,
    placeholder: &str,
    colors: &Colors,
    cx: &mut Context<SettingsWindow>,
) -> (AnyElement, gpui::Entity<crate::ui::text_input::TextInput>) {
    let field = view.field(key, "", placeholder, colors, |_, _| {}, cx);
    field.update(cx, |field, _| field.name(format!("browser.settings.account.{key}"), placeholder.to_owned()));
    let element = div()
        .relative()
        .w(px(SIGN_IN_WIDTH))
        .h(px(LARGE_CONTROL_HEIGHT))
        .px(px(6.))
        .flex()
        .items_center()
        .bg(colors.field_fill)
        .border_1()
        .border_color(colors.field_stroke)
        .rounded(px(6.))
        .text_size(px(13.))
        .child(field.clone())
        .into_any_element();
    (element, field)
}

/// A button as wide as the sign-in column, large like a sheet's.
fn sign_in_button(
    id: &str,
    title: String,
    enabled: bool,
    colors: &Colors,
    press: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    // A press inside the window's own update reaches no `refresh`: the window draws again itself.
    let press = move |window: &mut Window, cx: &mut App| {
        press(window, cx);
        window.refresh();
    };
    controls::button(SharedString::from(format!("browser.settings.account.{id}")), title, enabled, colors, press)
        .w(px(SIGN_IN_WIDTH))
        .h(px(LARGE_CONTROL_HEIGHT))
        .into_any_element()
}

/// The server's sign-in methods: a button per web provider, then a code sent by email (`signInRows`).
fn sign_in_rows(
    view: &mut SettingsWindow,
    colors: &Colors,
    _window: &mut Window,
    cx: &mut Context<SettingsWindow>,
) -> Vec<AnyElement> {
    let state = model(cx);
    let Some(providers) = state.providers.clone() else {
        if state.last_error.is_none() {
            return Vec::new();
        }
        return vec![sign_in_button(
            "load-providers",
            t("browser.sync.account.load_providers"),
            true,
            colors,
            |_, cx| {
                model(cx).last_error = None;
                load_providers(cx);
                refresh(cx);
            },
        )];
    };
    let enabled = !state.signing_in;
    let entering_email = state.entering_email;
    let email_sign_in = state.email_sign_in.clone();
    let can_resend = state.can_resend;
    let mut rows = Vec::new();
    // The provider's page opens in a small window, which hands its callback over on the Mac's Chrome engine; other
    // engines show the buttons unavailable.
    let web = enabled && web_sign_in_available(cx);
    for provider in providers.iter().filter(|provider| ["apple", "google", "github"].contains(&provider.as_str())) {
        let chosen = provider.clone();
        rows.push(sign_in_button(
            &format!("continue-with-{provider}"),
            t(&format!("browser.sync.account.continue_with_{provider}")),
            web,
            colors,
            move |_, cx| sign_in_with_web(chosen.clone(), cx),
        ));
    }
    if !providers.iter().any(|provider| provider == "email") {
        return rows;
    }
    if !rows.is_empty() {
        rows.push(
            div()
                .w(px(SIGN_IN_WIDTH))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.))
                .child(div().flex_1().h(px(1.)).bg(colors.separator))
                .child(controls::text(t("browser.settings.accounts.or"), 12., FontWeight::NORMAL, colors.tertiary))
                .child(div().flex_1().h(px(1.)).bg(colors.separator))
                .into_any_element(),
        );
    }
    if !entering_email && email_sign_in.is_none() {
        rows.push(sign_in_button(
            "continue-with-email",
            t("browser.sync.account.continue_email"),
            enabled,
            colors,
            |_, cx| {
                model(cx).entering_email = true;
                refresh(cx);
            },
        ));
        return rows;
    }
    let Some(email) = email_sign_in else {
        let (field, entity) = sign_in_field(view, "email", &t("browser.sync.account.email_placeholder"), colors, cx);
        rows.push(field);
        rows.push(sign_in_button("send-code", t("browser.sync.account.send_code"), enabled, colors, move |_, cx| {
            let email = entity.read(cx).text().to_owned();
            request_email_code(email, cx);
        }));
        return rows;
    };
    let sent = tf("browser.sync.account.code_sent", &[&email]);
    let shown = controls::text(sent.clone(), 12., FontWeight::NORMAL, colors.secondary);
    rows.push(
        controls::spoken(
            "browser.settings.account.code-sent",
            sent,
            div().max_w(px(SIGN_IN_WIDTH)).text_center().child(shown),
        )
        .into_any_element(),
    );
    let (field, entity) = sign_in_field(view, "code", &t("browser.sync.account.code_placeholder"), colors, cx);
    rows.push(field);
    rows.push(sign_in_button(
        "sign-in-with-code",
        t("browser.sync.account.sign_in_with_code"),
        enabled,
        colors,
        move |_, cx| {
            let code = entity.read(cx).text().to_owned();
            sign_in_with_code(code, cx);
        },
    ));
    let link = |id: &'static str, title: String, enabled: bool, press: Box<dyn Fn(&mut App)>| {
        div()
            .id(SharedString::from(format!("browser.settings.account.{id}")))
            .role(Role::Button)
            .accessibility_id(SharedString::from(format!("browser.settings.account.{id}")))
            .aria_label(SharedString::from(title.clone()))
            .when(!enabled, |link| link.aria_disabled(true))
            .text_size(px(12.))
            .text_color(if enabled { controls::SystemColor::Blue.rgba(colors.dark) } else { colors.tertiary })
            .child(title)
            .when(enabled, |link| {
                link.on_click(move |_, window, cx| {
                    press(cx);
                    window.refresh();
                })
            })
    };
    let resend_email = email.clone();
    rows.push(
        div()
            .flex()
            .flex_row()
            .gap(px(16.))
            .child(link(
                "send-again",
                t("browser.sync.account.send_again"),
                enabled && can_resend,
                Box::new(move |cx| request_email_code(resend_email.clone(), cx)),
            ))
            .child(link(
                "use-different-email",
                t("browser.sync.account.use_different_email"),
                true,
                Box::new(cancel_email_sign_in),
            ))
            .into_any_element(),
    );
    rows
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use super::*;

    #[test]
    fn account_actions_require_the_explicit_destructive_button_and_original_account() {
        let [cancel, stop] = account_action_buttons(t("browser.share.cancel"), t("browser.settings.shared_links.stop"));
        assert!(cancel.is_cancel());
        assert_eq!(cancel.label(), "Cancel");
        assert!(matches!(stop, gpui::PromptButton::Destructive(_)));
        assert_eq!(stop.label(), "Stop Sharing");
        for answer in [None, Some(0), Some(2)] {
            assert!(!confirmed_for_account(answer, 3, 3));
        }
        assert!(!confirmed_for_account(Some(1), 3, 4));
        assert!(confirmed_for_account(Some(1), 3, 3));
    }

    #[test]
    fn local_data_cleanup_only_opens_the_browser_confirmation_when_requested() {
        assert_eq!(after_deletion(false), None);
        let (profile, url) = after_deletion(true).unwrap();
        assert_eq!(profile, "Default");
        assert_eq!(
            openarc_core::web::internal_urls::chrome_engine_load_url(url.into()),
            "chrome://settings/clearBrowserData"
        );
    }

    #[test]
    fn document_links_name_their_kind_without_tab_counts() {
        let mut link = SharedLink {
            id: "AbCdEfGh12".into(),
            kind: "easel".into(),
            title: "Trip".into(),
            share_url: String::new(),
            item_count: 1,
            source_id: "E".into(),
            excerpt: None,
            updated_at: None,
        };
        assert_eq!(shared_link_detail(&link), "Easel");
        link.kind = "boost".into();
        link.excerpt = Some("example.com".into());
        assert_eq!(shared_link_detail(&link), "Boost · example.com");
        link.kind = "split".into();
        link.item_count = 3;
        assert_eq!(shared_link_detail(&link), "Split View · 3 tabs");
    }

    #[test]
    fn the_sync_line_reads_as_the_mac_apps_and_a_refused_step_leaves_it_syncing() {
        let date = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        assert_eq!(sync_status(false, Some(date)), SyncStatus::Paused);
        assert_eq!(sync_status(true, Some(date)), SyncStatus::LastSynced(date));
        // Signed in with a session the server answers 401: no step succeeds, and the switch stays on.
        assert_eq!(sync_status(true, None), SyncStatus::Syncing);
    }
}
