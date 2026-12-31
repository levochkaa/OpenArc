//! Windows: WebView2, Edge's runtime, which Windows 11 carries. Each page is a controller in a host window of the
//! layer's own inside the shell's page holder; the host follows the holder's size and gives it to the controller.
//! WebView2 runs on the UI thread's message loop (Chrome's, or GPUI's own without Chromium), so nothing else drives
//! it. The loader is linked statically (WebView2LoaderStatic.lib), so the shell starts where the runtime is missing,
//! and [`installed`] says whether it is there.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    ffi::c_void,
    rc::Rc,
};

use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::{
    Win32::{
        Foundation::{ERROR_INVALID_STATE, HWND, LPARAM, LRESULT, RECT, WPARAM},
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree},
            LibraryLoader::GetModuleHandleW,
        },
        UI::{
            Input::KeyboardAndMouse::{
                ACTIVATE_KEYBOARD_LAYOUT_FLAGS, ActivateKeyboardLayout, GetAsyncKeyState, GetFocus, GetKeyState,
                GetKeyboardLayout, SetFocus, VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
            },
            WindowsAndMessaging::*,
        },
    },
    core::{BOOL, HSTRING, Interface, PCWSTR, PWSTR, w},
};

use crate::{Download, PageEvent, PageId, emit, recovery::Recovery, scripts};

type Callback<T> = Box<dyn FnOnce(T)>;
type Ready = Box<dyn FnOnce(&ICoreWebView2)>;

#[link(name = "WebView2LoaderStatic", kind = "static")]
unsafe extern "system" {
    #[link_name = "CreateCoreWebView2EnvironmentWithOptions"]
    fn create_environment(
        browser_folder: PCWSTR,
        data_folder: PCWSTR,
        options: *mut c_void,
        handler: *mut c_void,
    ) -> windows::core::HRESULT;
    #[link_name = "GetAvailableCoreWebView2BrowserVersionString"]
    fn browser_version(browser_folder: PCWSTR, version: *mut PWSTR) -> windows::core::HRESULT;
}

/// A page: its host window and, once WebView2 made them, its controller and web view.
struct Page {
    host: HWND,
    controller: Option<ICoreWebView2Controller>,
    webview: Option<ICoreWebView2>,
    /// What waits for the web view.
    pending: Vec<Ready>,
    profile: String,
    private: bool,
    hidden: bool,
    /// The scripts added for the current document's address, removed when the next navigation starts.
    scripts: Vec<String>,
    /// The current navigation's scripts, also run as its content starts loading: WebView2 may create the document
    /// before it has the scripts added as the navigation started.
    sources: Vec<String>,
    find: Option<ICoreWebView2Find>,
    find_text: String,
    /// The page's address, as the blocker asks for requests' pages.
    url: String,
    /// The `view-source:` address the page was sent to: WebView2 shows the source but reports the page's own
    /// address, which the shell gets with the prefix back while it is the page's.
    view_source: Option<String>,
    security: crate::security::EdgeSecurity,
    /// Between a navigation's start and its content's: the focus the shell asked for meanwhile waits, as WebView2
    /// moving it while it makes the next document's window can hold the navigation until the system's input arrives.
    navigating: bool,
    focus_waiting: bool,
    generation: u64,
    recovery: Recovery,
}

impl Page {
    /// InPrivate shares a profile name with regular pages, but none of their pending cookies or grants.
    fn regular_profile(&self) -> Option<&str> {
        (!self.private).then_some(&self.profile)
    }
}

#[derive(Default)]
struct State {
    environment: Option<ICoreWebView2Environment>,
    generation: u64,
    waiting: Vec<Callback<Option<ICoreWebView2Environment>>>,
    pages: HashMap<PageId, Page>,
    next_page: PageId,
    next_prompt: u64,
    next_download: u32,
    prompts: HashMap<u64, (PageId, ICoreWebView2Deferral, ICoreWebView2PermissionRequestedEventArgs)>,
    downloads: HashMap<u32, ICoreWebView2DownloadOperation>,
    /// Open JavaScript dialogs: their page, request and deferral.
    dialogs: HashMap<u64, (PageId, ICoreWebView2ScriptDialogOpeningEventArgs, ICoreWebView2Deferral)>,
    /// Each page's last context menu request, whose items the shell's menu runs, held open until then.
    menus: HashMap<PageId, (ICoreWebView2ContextMenuRequestedEventArgs, ICoreWebView2Deferral)>,
    /// Cookies a profile gets before its next page's first navigation (`add_cookies`).
    cookies: HashMap<String, Vec<serde_json::Value>>,
    /// The extensions each profile runs (`set_extensions`): id and folder, and whether private pages run it.
    extensions: HashMap<String, Vec<(String, String, bool)>>,
    /// The profiles whose WebView2 profile has the extensions above.
    extensions_applied: std::collections::HashSet<String>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State { next_page: 1, next_prompt: 1, next_download: 1, ..State::default() });
    static FILTER: RefCell<Option<crate::RequestFilter>> = const { RefCell::new(None) };
    static MESSAGES: Cell<HWND> = const { Cell::new(HWND(std::ptr::null_mut())) };
    static PARKING: Cell<HWND> = const { Cell::new(HWND(std::ptr::null_mut())) };
    static INSTALLED: Cell<Option<bool>> = const { Cell::new(None) };
}

const VIEW_SOURCE: &str = "view-source:";

const HOST_CLASS: PCWSTR = w!("OpenArcWebView2Host");
const MESSAGE_CLASS: PCWSTR = w!("OpenArcWebView2Messages");
const RUN: u32 = WM_APP + 0x31;
/// Runs the next of the thread's [`LATER`] work.
const RUN_LATER: u32 = WM_APP + 0x32;

thread_local! {
    /// Work the shell asked for inside its own update that sends the windows messages at once (focus, navigation):
    /// it runs from the message loop right after, as GPUI's window must not get input while it updates.
    static LATER: RefCell<std::collections::VecDeque<Box<dyn FnOnce()>>> = RefCell::default();
}

/// Runs `work` from the thread's message loop, after the caller returns.
fn later(work: impl FnOnce() + 'static) {
    let waiting = LATER.with(|later| {
        let mut later = later.borrow_mut();
        later.push_back(Box::new(work));
        later.len()
    });
    log::debug!("web view work for the message loop ({waiting} waiting)");
    // SAFETY: the message window lives for the process.
    if unsafe { PostMessageW(Some(MESSAGES.with(Cell::get)), RUN_LATER, WPARAM(0), LPARAM(0)) }.is_err() {
        if let Some(work) = LATER.with(|later| later.borrow_mut().pop_back()) {
            work();
        }
    }
}

fn with_state<T>(work: impl FnOnce(&mut State) -> T) -> T {
    STATE.with(|state| work(&mut state.borrow_mut()))
}

/// The text a WebView2 getter writes, freed after.
fn take(getter: impl FnOnce(*mut PWSTR) -> windows::core::Result<()>) -> String {
    let mut value = PWSTR::null();
    if getter(&mut value).is_err() || value.is_null() {
        return String::new();
    }
    // SAFETY: WebView2 wrote a NUL-terminated string it allocated with CoTaskMemAlloc.
    let text = unsafe { value.to_string() }.unwrap_or_default();
    // SAFETY: as above, freed once.
    unsafe { CoTaskMemFree(Some(value.0 as *const c_void)) };
    text
}

pub fn installed() -> bool {
    if let Some(known) = INSTALLED.with(Cell::get) {
        return known;
    }
    let mut version = PWSTR::null();
    // SAFETY: the loader writes a string it allocated, or nothing.
    let found = unsafe { browser_version(PCWSTR::null(), &mut version) }.is_ok() && !version.is_null();
    if !version.is_null() {
        // SAFETY: as above, freed once.
        unsafe { CoTaskMemFree(Some(version.0 as *const c_void)) };
    }
    INSTALLED.with(|known| known.set(Some(found)));
    found
}

pub fn available() -> bool {
    installed() && register_classes()
}

/// The host passes the keyboard on to its page.
const PASS_FOCUS: u32 = WM_APP + 0x25;
/// The host's timer that waits for the page's language to change, and how often and how many times it looks.
const LANGUAGE_TIMER: usize = 1;
const LANGUAGE_LOOK: u32 = 50;
const LANGUAGE_LOOKS: u32 = 12;

thread_local! {
    static HAD_KEYBOARD: Cell<bool> = const { Cell::new(false) };
    static LANGUAGE_LOOKED: Cell<u32> = const { Cell::new(0) };
}

/// Keys that can switch the keyboard's language with another (Win+Space, Alt+Shift, Ctrl+Shift) went up in a page. Its
/// language is its own process's thread's, while Windows counts the next one of Win+Space from this thread's, the window's
/// in front: this thread takes the page's, or each press leads to the same language. WebView2 tells of no change.
fn follow_language(page: PageId, key: u32) {
    if ![VK_LWIN, VK_RWIN, VK_SHIFT, VK_MENU, VK_CONTROL].contains(&VIRTUAL_KEY(key as u16)) {
        return;
    }
    if let Some(host) = with_state(|state| state.pages.get(&page).map(|page| page.host)) {
        LANGUAGE_LOOKED.set(0);
        // SAFETY: a page's live host window of this thread.
        unsafe { SetTimer(Some(host), LANGUAGE_TIMER, LANGUAGE_LOOK, None) };
    }
}

/// Takes the language of the page with the keyboard, whose thread shares this one's input: whether to look again.
fn take_page_language(host: HWND) -> bool {
    // SAFETY: plain queries of this thread's input state and a layout the person has loaded.
    unsafe {
        let focus = GetFocus();
        if focus.is_invalid() {
            return false;
        }
        let language = GetKeyboardLayout(GetWindowThreadProcessId(focus, None));
        if language != GetKeyboardLayout(0) {
            // The page had the keyboard before its host kept it.
            if !HAD_KEYBOARD.get() {
                let _ = SetFocus(Some(host));
            }
            let _ = ActivateKeyboardLayout(language, ACTIVATE_KEYBOARD_LAYOUT_FLAGS(0));
            return false;
        }
    }
    LANGUAGE_LOOKED.replace(LANGUAGE_LOOKED.get() + 1) < LANGUAGE_LOOKS
}

unsafe extern "system" fn host_procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // As the process exits, Windows destroys the window after the thread's storage is gone: the layer's state is
    // out of reach then, and a panic here could not unwind.
    if STATE.try_with(|_| ()).is_err() {
        // SAFETY: the window's own message.
        return unsafe { DefWindowProcW(window, message, wparam, lparam) };
    }
    // SAFETY: Windows calls this with the window's own messages.
    unsafe {
        match message {
            WM_SIZE => {
                let page = GetWindowLongPtrW(window, GWLP_USERDATA) as PageId;
                fit(page);
                LRESULT(0)
            }
            // At first the host keeps the keyboard for a turn of the message loop, which joins this thread to
            // Windows' text services: Win+Space overlooks the language changes of a thread outside them (as
            // `pass_focus` in Desktop/openarc-native/src/windows.rs).
            WM_SETFOCUS if !HAD_KEYBOARD.get() => {
                let _ = PostMessageW(Some(window), PASS_FOCUS, WPARAM(0), LPARAM(0));
                LRESULT(0)
            }
            WM_SETFOCUS => {
                let page = GetWindowLongPtrW(window, GWLP_USERDATA) as PageId;
                focus(page);
                LRESULT(0)
            }
            PASS_FOCUS => {
                if GetFocus() == window {
                    // The keyboard of a window in the background joins nothing.
                    HAD_KEYBOARD.set(GetForegroundWindow() == GetAncestor(window, GA_ROOT));
                    focus(GetWindowLongPtrW(window, GWLP_USERDATA) as PageId);
                }
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == LANGUAGE_TIMER => {
                if !take_page_language(window) {
                    let _ = KillTimer(Some(window), LANGUAGE_TIMER);
                }
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            _ => DefWindowProcW(window, message, wparam, lparam),
        }
    }
}

unsafe extern "system" fn message_procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if message == RUN_LATER {
        let work = LATER.try_with(|later| later.borrow_mut().pop_front()).ok().flatten();
        log::debug!("web view work from the message loop ({})", if work.is_some() { "run" } else { "none" });
        if let Some(work) = work {
            work();
        }
        return LRESULT(0);
    }
    if message == RUN {
        // SAFETY: `run_on_main` posted a leaked box, handed back once.
        let work = unsafe { Box::from_raw(lparam.0 as *mut Box<dyn FnOnce() + Send>) };
        work();
        return LRESULT(0);
    }
    // SAFETY: the window's own messages.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

fn register_classes() -> bool {
    if !MESSAGES.with(Cell::get).is_invalid() {
        return true;
    }
    // SAFETY: registering window classes and making two windows of this thread.
    unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
            return false;
        }
        let Ok(module) = GetModuleHandleW(None) else { return false };
        let host = WNDCLASSW {
            lpfnWndProc: Some(host_procedure),
            hInstance: module.into(),
            lpszClassName: HOST_CLASS,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassW(&host);
        let messages = WNDCLASSW {
            lpfnWndProc: Some(message_procedure),
            hInstance: module.into(),
            lpszClassName: MESSAGE_CLASS,
            ..Default::default()
        };
        RegisterClassW(&messages);
        let Ok(window) = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            MESSAGE_CLASS,
            PCWSTR::null(),
            WINDOW_STYLE::default(),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(module.into()),
            None,
        ) else {
            return false;
        };
        MESSAGES.with(|messages| messages.set(window));
        // Pages a page opened wait in a hidden window until the shell gives them a holder.
        if let Ok(parking) = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            HOST_CLASS,
            PCWSTR::null(),
            WS_POPUP,
            -32000,
            -32000,
            800,
            600,
            None,
            None,
            Some(module.into()),
            None,
        ) {
            PARKING.with(|parking_window| parking_window.set(parking));
        }
    }
    true
}

pub fn run_on_main(work: Box<dyn FnOnce() + Send>) {
    let window = MESSAGES.with(Cell::get);
    let work: Box<Box<dyn FnOnce() + Send>> = Box::new(work);
    let pointer = Box::into_raw(work);
    // SAFETY: the message window lives for the process; the box comes back once in `message_procedure`.
    if unsafe { PostMessageW(Some(window), RUN, WPARAM(0), LPARAM(pointer as isize)) }.is_err() {
        // SAFETY: not posted: the box is still ours.
        drop(unsafe { Box::from_raw(pointer) });
    }
}

/// The controller takes its host's whole client area.
fn fit(page: PageId) {
    with_state(|state| {
        let Some(page) = state.pages.get(&page) else { return };
        let Some(controller) = &page.controller else { return };
        let mut rect = RECT::default();
        // SAFETY: the host lives while its page does.
        unsafe {
            let _ = GetClientRect(page.host, &mut rect);
            let _ = controller.SetBounds(rect);
        }
    });
}

fn focus(page: PageId) {
    let controller = with_state(|state| {
        let entry = state.pages.get_mut(&page)?;
        if entry.navigating {
            log::debug!("web view page {page} takes the focus once its navigation has content");
            entry.focus_waiting = true;
            return None;
        }
        entry.controller.clone()
    });
    if let Some(controller) = controller {
        log::debug!("web view page {page} takes the focus");
        // SAFETY: a live controller.
        let _ = unsafe { controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC) };
    }
}

/// The page's navigation has its content (or ended): the focus it was asked for meanwhile goes to it now.
fn focus_after_navigation(page: PageId) {
    let waiting = with_state(|state| {
        state.pages.get_mut(&page).is_some_and(|page| {
            page.navigating = false;
            std::mem::take(&mut page.focus_waiting)
        })
    });
    if waiting {
        later(move || focus(page));
    }
}

/// Makes the host window of a page inside `parent` (or the parking window), filling it.
fn new_host(parent: HWND, page: PageId) -> Option<HWND> {
    // SAFETY: a child window of a live window of this thread.
    unsafe {
        let mut rect = RECT::default();
        let _ = GetClientRect(parent, &mut rect);
        let module = GetModuleHandleW(None).ok()?;
        let host = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            HOST_CLASS,
            PCWSTR::null(),
            WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN,
            0,
            0,
            (rect.right - rect.left).max(1),
            (rect.bottom - rect.top).max(1),
            Some(parent),
            None,
            Some(module.into()),
            None,
        )
        .ok()?;
        SetWindowLongPtrW(host, GWLP_USERDATA, page as isize);
        Some(host)
    }
}

/// WebView2's profile name for the Chromium profile folder `key`: letters and digits, at most 64.
fn profile_name(key: Option<&str>) -> String {
    key.map_or_else(|| "Default".to_owned(), |key| format!("P{:016x}", crate::digest(key)))
}

/// The runtime can accept an unusable user data folder and leave its controllers pending. Reject it before the
/// first page gets a host, so the shell can fall back to Chrome synchronously.
fn user_data_folder(root: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
    let folder = root.join("WebView2");
    if with_state(|state| state.environment.is_none() && state.waiting.is_empty()) {
        std::fs::create_dir_all(&folder)?;
    }
    Ok(folder)
}

#[test]
fn a_file_in_place_of_the_webview_folder_prevents_startup() {
    let root = std::env::temp_dir().join(format!("openarc-webview2-folder-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let folder = root.join("WebView2");
    std::fs::write(&folder, b"existing file").unwrap();
    assert!(user_data_folder(&root).is_err());
    assert_eq!(std::fs::read(&folder).unwrap(), b"existing file");
    std::fs::remove_file(&folder).unwrap();
    assert_eq!(user_data_folder(&root).unwrap(), folder);
    assert!(folder.is_dir());
    assert_eq!(user_data_folder(&root).unwrap(), folder);
    std::fs::remove_dir(&folder).unwrap();
    std::fs::remove_dir(root).unwrap();
}

/// # Safety
///
/// `parent` is a live HWND of this thread.
pub unsafe fn create_page(
    parent: *mut c_void,
    url: &str,
    hidden: bool,
    profile_key: Option<&str>,
    ephemeral: bool,
) -> Option<PageId> {
    if !available() {
        return None;
    }
    let folder = user_data_folder(&crate::data_directory()?)
        .inspect_err(|error| log::error!("WebView2 could not prepare its data folder: {error}"))
        .ok()?;
    let id = with_state(|state| {
        let id = state.next_page;
        state.next_page += 1;
        id
    });
    let host = new_host(HWND(parent), id)?;
    let page = Page {
        host,
        controller: None,
        webview: None,
        pending: Vec::new(),
        profile: profile_name(profile_key),
        private: ephemeral,
        hidden,
        scripts: Vec::new(),
        sources: Vec::new(),
        find: None,
        find_text: String::new(),
        url: url.to_owned(),
        view_source: url.starts_with(VIEW_SOURCE).then(|| url.to_owned()),
        security: Default::default(),
        navigating: false,
        focus_waiting: false,
        generation: 0,
        recovery: Recovery::Idle,
    };
    with_state(|state| state.pages.insert(id, page));
    if hidden {
        // SAFETY: the host just made.
        let _ = unsafe { ShowWindow(host, SW_HIDE) };
    }
    emit(PageEvent::Created(id));
    let url = url.to_owned();
    if !url.is_empty() {
        when_ready(id, move |webview| navigate(id, webview, &url, true));
    }
    request_controller(id, &folder);
    Some(id)
}

/// Finish the whole batch, including on failure. A later attempt must not revive a closed page.
fn environment_ready(environment: Option<ICoreWebView2Environment>) {
    let waiting = with_state(|state| {
        state.environment = environment.clone();
        std::mem::take(&mut state.waiting)
    });
    for ready in waiting {
        ready(environment.clone());
    }
}

fn request_controller(id: PageId, folder: &std::path::Path) {
    request_environment(
        folder,
        Box::new(move |environment| {
            if let Some(environment) = environment {
                make_controller(id, &environment, None);
            } else {
                creation_failed(id, None);
            }
        }),
    );
}

fn request_environment(folder: &std::path::Path, ready: Callback<Option<ICoreWebView2Environment>>) {
    if let Some(environment) = with_state(|state| state.environment.clone()) {
        ready(Some(environment));
        return;
    }
    if with_state(|state| {
        state.waiting.push(ready);
        state.waiting.len() > 1
    }) {
        return;
    }
    let options = CoreWebView2EnvironmentOptions::default();
    // SAFETY: options of the crate's own implementation.
    unsafe {
        // The app's own pages: openarc:// answers from the shell.
        let scheme = CoreWebView2CustomSchemeRegistration::new("openarc".to_owned());
        scheme.set_treat_as_secure(true);
        scheme.set_has_authority_component(true);
        scheme.set_allowed_origins(vec!["*".to_owned()]);
        options.set_scheme_registrations(vec![Some(scheme.into())]);
        // The profile's Chromium extensions run in its pages, as WebKit's run them on the Mac.
        options.set_are_browser_extensions_enabled(true);
    }
    let options: ICoreWebView2EnvironmentOptions = options.into();
    let handler = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |result, environment| {
        if let Err(error) = &result {
            log::error!("WebView2 did not start: {error}");
        }
        environment_ready(environment.filter(|_| result.is_ok()));
        Ok(())
    }));
    let folder = HSTRING::from(folder.as_os_str());
    // SAFETY: COM objects that live through the call; the loader keeps its own references.
    let started =
        unsafe { create_environment(PCWSTR::null(), PCWSTR(folder.as_ptr()), options.as_raw(), handler.as_raw()) };
    if let Err(error) = started.ok() {
        log::error!("WebView2 did not start: {error}");
        environment_ready(None);
    }
}

type NewWindow = (ICoreWebView2NewWindowRequestedEventArgs, ICoreWebView2Deferral);

fn creation_failed(id: PageId, opened: Option<NewWindow>) {
    if let Some((args, deferral)) = opened {
        // SAFETY: cancel this request, without letting the runtime open an unmanaged window.
        unsafe {
            let _ = args.SetHandled(true);
            let _ = deferral.Complete();
        }
    }
    let recovering = with_state(|state| {
        let page = state.pages.get_mut(&id)?;
        if matches!(page.recovery, Recovery::Rebuilding) {
            page.pending.clear();
            page.recovery = Recovery::Lost;
            return Some(true);
        }
        Some(false)
    });
    match recovering {
        Some(true) => emit(PageEvent::BrowserProcessExited(id)),
        Some(false) => emit(PageEvent::CreationFailed(id)),
        None => {}
    }
}

/// Makes the page's controller in its host; `opened` is the window request of a page a page opened, which gets the
/// new web view.
fn make_controller(id: PageId, environment: &ICoreWebView2Environment, opened: Option<NewWindow>) {
    let Some((host, profile, private)) =
        with_state(|state| state.pages.get(&id).map(|page| (page.host, page.profile.clone(), page.private)))
    else {
        creation_failed(id, opened);
        return;
    };
    let generation = with_state(|state| state.generation);
    let callback_opened = opened.clone();
    let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |result, controller| {
        let Some(controller) = controller.filter(|_| result.is_ok()) else {
            log::error!("WebView2 made no page: {:?}", result);
            creation_failed(id, callback_opened);
            return Ok(());
        };
        if with_state(|state| state.generation != generation) {
            // SAFETY: this controller belongs to the retired environment.
            let _ = unsafe { controller.Close() };
            creation_failed(id, callback_opened);
            return Ok(());
        }
        set_up(id, controller, callback_opened, generation);
        Ok(())
    }));
    // SAFETY: COM calls on live objects of this thread.
    unsafe {
        let made = environment.cast::<ICoreWebView2Environment10>().and_then(|environment| {
            let options = environment.CreateCoreWebView2ControllerOptions()?;
            options.SetProfileName(&HSTRING::from(profile.as_str()))?;
            options.SetIsInPrivateModeEnabled(private)?;
            environment.CreateCoreWebView2ControllerWithOptions(host, &options, &handler)
        });
        if let Err(error) = made {
            // The legacy controller would silently open the default, persistent profile.
            log::error!("WebView2 could not create the requested profile: {error}");
            creation_failed(id, opened);
        }
    }
}

/// Runs `work` with the page's web view once WebView2 made it.
fn when_ready(id: PageId, work: impl FnOnce(&ICoreWebView2) + 'static) {
    let webview = with_state(|state| {
        let page = state.pages.get_mut(&id)?;
        if page.webview.is_none() {
            if matches!(page.recovery, Recovery::Rebuilding) {
                // Only a navigation can be pending. A new address supersedes the automatic retry.
                page.pending.clear();
            }
            page.pending.push(Box::new(work));
            return None;
        }
        page.webview.clone().map(|webview| (webview, work))
    });
    if let Some((webview, work)) = webview {
        work(&webview);
    }
}

/// The web view of a page, once made.
fn webview(id: PageId) -> Option<ICoreWebView2> {
    with_state(|state| state.pages.get(&id).and_then(|page| page.webview.clone()))
}

fn controller(id: PageId) -> Option<ICoreWebView2Controller> {
    with_state(|state| state.pages.get(&id).and_then(|page| page.controller.clone()))
}

/// The state of the modifier keys, as the shell numbers them: shift 1, control 2, alt 4, Windows 8.
fn modifiers() -> u32 {
    // The page's keys go to WebView2's own process, so this thread's keyboard state (`GetKeyState`) has not seen the
    // modifiers held for them: the keyboard's own state (`GetAsyncKeyState`) has.
    // SAFETY: reads the thread's and the keyboard's state.
    let down = |key: u16| unsafe { GetKeyState(i32::from(key)) < 0 || GetAsyncKeyState(i32::from(key)) < 0 };
    let mut flags = 0;
    if down(VK_SHIFT.0) {
        flags |= 1;
    }
    if down(VK_CONTROL.0) {
        flags |= 2;
    }
    if down(VK_MENU.0) {
        flags |= 4;
    }
    if down(VK_LWIN.0) || down(VK_RWIN.0) {
        flags |= 8;
    }
    flags
}

/// The page id and HWND survive a browser restart. Events from its previous controller do not.
fn current(id: PageId, generation: u64) -> bool {
    STATE
        .try_with(|state| {
            state.try_borrow().is_ok_and(|state| {
                state.pages.get(&id).is_some_and(|page| page.generation == generation && page.webview.is_some())
            })
        })
        .unwrap_or(false)
}

// Cancelling a child navigation in WebView2 can replace the frame with a blank document.
// Stop the default action earlier. This script grants no authority; keep cancelling at the native boundary.
const BLOCK_CHILD_SHARE: &str = r#"(() => {
  if (window === window.top) return;
  addEventListener('click', e => {
    const a = e.composedPath().find(n => n instanceof HTMLAnchorElement);
    if (a && a.href.toLowerCase().startsWith('openarc://share/')) e.preventDefault();
  }, true);
})();"#;

const SHARE_CLICKS: &str = r#"(() => {
  if (window !== window.top) return;
  let click;
  const clear = () => { click = null; };
  addEventListener('blur', clear);
  addEventListener('pagehide', clear);
  addEventListener('pointerdown', clear, true);
  addEventListener('keydown', clear, true);
  addEventListener('click', e => {
    if (!e.isTrusted) return;
    clear();
    // WebView2 can consume activation during navigation, before the native callback reads the click.
    if (!navigator.userActivation.isActive || e.ctrlKey || e.shiftKey || e.altKey || e.metaKey || e.button !== 0) return;
    const a = e.composedPath().find(n => n instanceof HTMLAnchorElement);
    const target = a?.getAttribute('target') ?? document.querySelector('base[target]')?.target ?? '';
    click = a && !a.hasAttribute('download') && a.href.toLowerCase().startsWith('openarc://share/')
      && ['', '_self', '_top', '_parent'].includes(target.toLowerCase()) ? {e, a, href: a.href, time: performance.now()} : null;
  }, true);
  return () => {
    const c = click;
    click = null;
    // Also expire a click that did not produce a navigation event.
    return c && performance.now() - c.time < 1000 && c.a.href === c.href && !c.e.defaultPrevented ? c.href : '';
  };
})()"#;

/// Verify trusted input in the top document's isolated world. A child frame can target
/// the main window and a page can post arbitrary messages to the host. Neither should
/// trigger a shell action. Only the native navigation and accelerator callbacks ask here.
struct DocumentInput {
    page: PageId,
    generation: u64,
    document: Cell<u64>,
    reader: RefCell<Option<String>>,
}

impl DocumentInput {
    fn request(
        self: &Rc<Self>,
        method: &str,
        params: serde_json::Value,
        done: impl FnOnce(&Rc<Self>, serde_json::Value) + 'static,
    ) {
        let input = self.clone();
        let document = self.document.get();
        devtools(
            self.page,
            method,
            &params.to_string(),
            Box::new(move |result| {
                if input.document.get() != document || !current(input.page, input.generation) {
                    return;
                }
                if let Some(json) = result.and_then(|s| serde_json::from_str(&s).ok()) {
                    done(&input, json);
                }
            }),
        );
    }

    fn install(self: &Rc<Self>) {
        self.reader.take();
        self.document.set(self.document.get().wrapping_add(1));
        let regular = with_state(|state| state.pages.get(&self.page).is_some_and(|page| !page.private));
        self.request("Page.getFrameTree", serde_json::json!({}), move |input, tree| {
            let Some(frame) = tree["frameTree"]["frame"]["id"].as_str() else { return };
            let params = serde_json::json!({"frameId":frame, "worldName":"OpenArcInput"});
            input.request("Page.createIsolatedWorld", params, move |input, world| {
                let Some(context) = world["executionContextId"].as_u64() else { return };
                let click = if regular { SHARE_CLICKS } else { "null" };
                let shortcut = include_str!("webview2_shortcuts.js");
                let expression = format!("({{click: {click}, shortcut: {shortcut}}})");
                let params = serde_json::json!({"contextId":context, "expression":expression, "silent":true});
                input.request("Runtime.evaluate", params, |input, answer| {
                    if answer["result"]["type"] == "object" {
                        input.reader.replace(answer["result"]["objectId"].as_str().map(str::to_owned));
                    }
                });
            });
        });
    }

    fn check_shortcut(self: &Rc<Self>, code: u32, flags: u32, shortcut: u32) {
        let Some(reader) = self.reader.borrow().clone() else { return };
        let params = serde_json::json!({
            "objectId":reader, "functionDeclaration":"function(code,flags){return this.shortcut(code,flags)}",
            "arguments":[{"value":code},{"value":flags}], "awaitPromise":true, "returnByValue":true, "silent":true
        });
        self.request("Runtime.callFunctionOn", params, move |input, answer| {
            if answer["result"]["value"] == true
                && crate::reserved_key(code as i32, flags | crate::KEY_UNHANDLED) == Some(shortcut)
                && with_state(|state| state.pages.get(&input.page).is_some_and(|page| !page.hidden))
            {
                emit(PageEvent::ReservedKey(input.page, shortcut));
            }
        });
    }

    fn verify(self: &Rc<Self>, accept: crate::ShareClick) {
        let Some(reader) = self.reader.borrow().clone() else { return };
        let params = serde_json::json!({
            "objectId":reader, "functionDeclaration":"function(){return this.click?.()}",
            "returnByValue":true, "silent":true
        });
        self.request("Runtime.callFunctionOn", params, move |_, answer| {
            if let Some(href) = answer["result"]["value"].as_str() {
                accept(href);
            }
        });
    }
}

/// Hooks up a page's new controller: its settings, events and scripts, the cookies its profile waits for, and the
/// work queued for it.
fn set_up(id: PageId, controller: ICoreWebView2Controller, opened: Option<NewWindow>, generation: u64) {
    macro_rules! live_event {
        (move |$sender:tt, $args:tt| $body:block) => {
            Box::new(move |$sender, $args| {
                if !current(id, generation) {
                    return Ok(());
                }
                $body
            })
        };
    }

    // SAFETY: COM calls on live objects of this thread throughout.
    unsafe {
        let Some(webview) =
            controller.CoreWebView2().ok().filter(|_| with_state(|state| state.pages.contains_key(&id)))
        else {
            let _ = controller.Close();
            creation_failed(id, opened);
            return;
        };
        let mut token = 0i64;
        if let Ok(settings) = webview.Settings() {
            let _ = settings.SetIsStatusBarEnabled(false);
            let _ = settings.SetAreDevToolsEnabled(true);
            let _ = settings.SetIsZoomControlEnabled(true);
            // The shell shows the page's dialogs and its context menu itself.
            let _ = settings.SetAreDefaultScriptDialogsEnabled(false);
            if let Ok(settings) = settings.cast::<ICoreWebView2Settings9>() {
                let _ = settings.SetIsNonClientRegionSupportEnabled(false);
            }
        }
        let _ = webview.AddScriptToExecuteOnDocumentCreated(
            &HSTRING::from(format!("{BLOCK_CHILD_SHARE}\n{}", scripts::media_observer())),
            &AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(|_, _| Ok(()))),
        );
        let _ = webview.add_SourceChanged(
            &SourceChangedEventHandler::create(live_event!(move |sender, args| {
                if let Some(sender) = sender {
                    let url = take(|value| sender.Source(value));
                    let mut new_document = BOOL(1);
                    if let Some(args) = args {
                        let _ = args.IsNewDocument(&mut new_document);
                    }
                    if new_document.as_bool() {
                        withdraw_prompts(id);
                    }
                    with_state(|state| {
                        let Some(page) = state.pages.get_mut(&id) else { return };
                        page.recovery.committed();
                        page.url = url.clone();
                        // WebView2 reports a source view at the address of the page it shows.
                        let source_shown = page
                            .view_source
                            .as_deref()
                            .is_some_and(|source| &source[VIEW_SOURCE.len()..] == url.as_str());
                        if !source_shown {
                            page.view_source = None;
                        }
                        let shown = page.view_source.clone().unwrap_or(url);
                        log::debug!("web view page {id} shows {shown}");
                        emit(PageEvent::AddressChanged(id, shown.clone()));
                        page.security.source_changed(shown, new_document.as_bool());
                        emit(page.security.event(id));
                    });
                }
                Ok(())
            })),
            &mut token,
        );
        let _ = webview.add_DocumentTitleChanged(
            &DocumentTitleChangedEventHandler::create(live_event!(move |sender, _| {
                if let Some(sender) = sender {
                    emit(PageEvent::TitleChanged(id, take(|value| sender.DocumentTitle(value))));
                }
                Ok(())
            })),
            &mut token,
        );
        let report_loading = move |sender: &ICoreWebView2, loading: bool| {
            let (mut back, mut forward) = (BOOL(0), BOOL(0));
            let _ = sender.CanGoBack(&mut back);
            let _ = sender.CanGoForward(&mut forward);
            emit(PageEvent::LoadingChanged {
                page: id,
                loading,
                can_go_back: back.as_bool(),
                can_go_forward: forward.as_bool(),
            });
        };
        let loading = Rc::new(Cell::new(false));
        let starting_loading = loading.clone();
        let _ = webview.add_FrameNavigationStarting(
            &NavigationStartingEventHandler::create(live_event!(move |_, args| {
                if let Some(args) = args
                    && crate::is_share_navigation(&take(|value| args.Uri(value)))
                {
                    args.SetCancel(true)?;
                }
                Ok(())
            })),
            &mut token,
        );
        let input = Rc::new(DocumentInput { page: id, generation, document: Cell::new(0), reader: RefCell::new(None) });
        let install_input = input.clone();
        let shortcut_input = input.clone();
        let _ = webview.add_NavigationStarting(
            &NavigationStartingEventHandler::create(live_event!(move |sender, args| {
                let (Some(sender), Some(args)) = (sender, args) else { return Ok(()) };
                let url = take(|value| args.Uri(value));
                let mut pending = None;
                if crate::cancel_navigation(id, &url, |accept| {
                    let mut user = BOOL(0);
                    let mut redirected = BOOL(1);
                    if crate::can_check_share_click(
                        args.IsUserInitiated(&mut user).ok().map(|_| user.as_bool()),
                        args.IsRedirected(&mut redirected).ok().map(|_| redirected.as_bool()),
                        with_state(|state| state.pages.get(&id).map(|page| page.private)),
                    ) {
                        pending = Some(accept);
                    }
                }) {
                    args.SetCancel(true)?;
                    if let Some(accept) = pending {
                        input.verify(accept);
                    }
                    return Ok(());
                }
                log::debug!("web view page {id} starts navigating to {url}");
                let mut navigation = 0;
                let navigation = args.NavigationId(&mut navigation).ok().map(|_| navigation);
                close_dialogs(id);
                with_state(|state| {
                    if let Some(page) = state.pages.get_mut(&id) {
                        // A web app still displays the previous address until SourceChanged.
                        if page.url != url {
                            emit(crate::security::event(id, &page.url, crate::security::NONE));
                        }
                        page.security.start(navigation, url.clone());
                        emit(page.security.event(id));
                        page.recovery.starting(&url);
                        page.navigating = true;
                    }
                });
                install_scripts(id, generation, &sender, &url);
                starting_loading.set(true);
                report_loading(&sender, true);
                Ok(())
            })),
            &mut token,
        );
        let _ = webview.add_ContentLoading(
            &ContentLoadingEventHandler::create(live_event!(move |sender, _| {
                let Some(sender) = sender else { return Ok(()) };
                // A reload can replace the document without changing its URL.
                withdraw_prompts(id);
                with_state(|state| {
                    if let Some(page) = state.pages.get_mut(&id) {
                        page.recovery.committed();
                    }
                });
                install_input.install();
                log::debug!("web view page {id} content loading");
                focus_after_navigation(id);
                let sources = with_state(|state| state.pages.get(&id).map(|page| page.sources.clone()));
                for source in sources.unwrap_or_default() {
                    let _ = sender.ExecuteScript(
                        &HSTRING::from(source),
                        &ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(()))),
                    );
                }
                Ok(())
            })),
            &mut token,
        );
        let completed_loading = loading.clone();
        let _ = webview.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(live_event!(move |sender, args| {
                if let (Some(sender), Some(args)) = (&sender, &args) {
                    with_state(|state| {
                        if let Some(page) = state.pages.get_mut(&id) {
                            page.recovery.committed();
                        }
                    });
                    let mut navigation = 0;
                    let mut success = BOOL(0);
                    let mut status = COREWEBVIEW2_WEB_ERROR_STATUS::default();
                    let _ = args.IsSuccess(&mut success);
                    let _ = args.WebErrorStatus(&mut status);
                    if args.NavigationId(&mut navigation).is_ok() {
                        let certificate_error = matches!(
                            status,
                            COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_COMMON_NAME_IS_INCORRECT
                                | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_EXPIRED
                                | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_IS_INVALID
                                | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_REVOKED
                                | COREWEBVIEW2_WEB_ERROR_STATUS_CLIENT_CERTIFICATE_CONTAINS_ERRORS
                        );
                        let source = take(|value| sender.Source(value));
                        let refresh = with_state(|state| {
                            let Some(page) = state.pages.get_mut(&id) else { return false };
                            let refresh =
                                page.security.complete(navigation, &source, success.as_bool(), certificate_error);
                            if !refresh {
                                emit(page.security.event(id));
                            }
                            refresh
                        });
                        if refresh {
                            watch_security(id, generation, navigation);
                        }
                    }
                    log::debug!(
                        "web view page {id} navigation completed: success {} status {}",
                        success.as_bool(),
                        status.0
                    );
                }
                focus_after_navigation(id);
                if let Some(sender) = sender {
                    completed_loading.set(false);
                    report_loading(&sender, false);
                }
                Ok(())
            })),
            &mut token,
        );
        let history_loading = loading.clone();
        let _ = webview.add_HistoryChanged(
            &HistoryChangedEventHandler::create(live_event!(move |sender, _| {
                if let Some(sender) = sender {
                    report_loading(&sender, history_loading.get());
                }
                Ok(())
            })),
            &mut token,
        );
        if let Ok(webview15) = webview.cast::<ICoreWebView2_15>() {
            let _ = webview15.add_FaviconChanged(
                &FaviconChangedEventHandler::create(live_event!(move |sender, _| {
                    if let Some(sender) = sender.and_then(|sender| sender.cast::<ICoreWebView2_15>().ok()) {
                        let url = take(|value| sender.FaviconUri(value));
                        if !url.is_empty() {
                            emit(PageEvent::FaviconChanged(id, url));
                        }
                    }
                    Ok(())
                })),
                &mut token,
            );
        }
        if let Ok(webview12) = webview.cast::<ICoreWebView2_12>() {
            let _ = webview12.add_StatusBarTextChanged(
                &StatusBarTextChangedEventHandler::create(live_event!(move |sender, _| {
                    if let Some(sender) = sender.and_then(|sender| sender.cast::<ICoreWebView2_12>().ok()) {
                        emit(PageEvent::StatusChanged(id, take(|value| sender.StatusBarText(value))));
                    }
                    Ok(())
                })),
                &mut token,
            );
        }
        let _ = webview.add_WebMessageReceived(
            &WebMessageReceivedEventHandler::create(live_event!(move |_, args| {
                if let Some(args) = args {
                    let json = take(|value| args.WebMessageAsJson(value));
                    crate::script_message(id, &json, print);
                }
                Ok(())
            })),
            &mut token,
        );
        let _ = webview.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(live_event!(move |_, args| {
                if let Some(args) = args {
                    new_window(id, args);
                }
                Ok(())
            })),
            &mut token,
        );
        let _ = webview.add_WindowCloseRequested(
            &WindowCloseRequestedEventHandler::create(live_event!(move |_, _| {
                close(id);
                Ok(())
            })),
            &mut token,
        );
        let _ = webview.add_ContainsFullScreenElementChanged(
            &ContainsFullScreenElementChangedEventHandler::create(live_event!(move |sender, _| {
                if let Some(sender) = sender {
                    let mut fullscreen = BOOL(0);
                    let _ = sender.ContainsFullScreenElement(&mut fullscreen);
                    emit(PageEvent::FullscreenChanged { page: id, fullscreen: fullscreen.as_bool() });
                }
                Ok(())
            })),
            &mut token,
        );
        let _ = webview.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(live_event!(move |sender, args| {
                if let (Some(sender), Some(args)) = (sender, args) {
                    permission_requested(id, &sender, args);
                }
                Ok(())
            })),
            &mut token,
        );
        let _ = webview.add_ScriptDialogOpening(
            &ScriptDialogOpeningEventHandler::create(live_event!(move |_, args| {
                if let Some(args) = args {
                    dialog_opening(id, args);
                }
                Ok(())
            })),
            &mut token,
        );
        if let Ok(webview11) = webview.cast::<ICoreWebView2_11>() {
            let _ = webview11.add_ContextMenuRequested(
                &ContextMenuRequestedEventHandler::create(live_event!(move |_, args| {
                    if let Some(args) = args {
                        context_menu_requested(id, args);
                    }
                    Ok(())
                })),
                &mut token,
            );
        }
        let _ = webview.add_ProcessFailed(
            &ProcessFailedEventHandler::create(live_event!(move |sender, args| {
                let (Some(sender), Some(args)) = (sender, args) else { return Ok(()) };
                let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
                args.ProcessFailedKind(&mut kind)?;
                if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED {
                    browser_exited(id, generation);
                    return Ok(());
                }
                if matches!(
                    kind,
                    COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED
                        | COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE
                ) {
                    with_state(|state| {
                        if let Some(page) = state.pages.get_mut(&id) {
                            page.security.start(None, page.url.clone());
                            emit(page.security.event(id));
                        }
                    });
                }
                if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED
                    || kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE
                {
                    let _ = sender.Reload();
                }
                Ok(())
            })),
            &mut token,
        );
        if let Ok(webview4) = webview.cast::<ICoreWebView2_4>() {
            let _ = webview4.add_FrameCreated(
                &FrameCreatedEventHandler::create(live_event!(move |_, args| {
                    if let Some(frame) = args.and_then(|args| args.Frame().ok()) {
                        watch_frame(id, frame);
                    }
                    Ok(())
                })),
                &mut token,
            );
            let _ = webview4.add_DownloadStarting(
                &DownloadStartingEventHandler::create(live_event!(move |_, args| {
                    if let Some(args) = args {
                        download_starting(id, args);
                    }
                    Ok(())
                })),
                &mut token,
            );
        }
        // Each request asks the blocker; openarc:// asks the shell for the page.
        let _ = webview.AddWebResourceRequestedFilter(w!("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL);
        let _ = webview.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(live_event!(move |_, args| {
                if let Some(args) = args {
                    resource_requested(id, args);
                }
                Ok(())
            })),
            &mut token,
        );
        let _ = controller.add_GotFocus(
            &FocusChangedEventHandler::create(live_event!(move |_, _| {
                emit(PageEvent::Focused(id));
                Ok(())
            })),
            &mut token,
        );
        // The window's shortcuts reach the shell before the page.
        let _ = controller.add_AcceleratorKeyPressed(
            &AcceleratorKeyPressedEventHandler::create(live_event!(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
                let _ = args.KeyEventKind(&mut kind);
                let mut key = 0u32;
                let _ = args.VirtualKey(&mut key);
                if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN {
                    follow_language(id, key);
                    return Ok(());
                }
                let held = modifiers();
                let reserved = crate::reserved_key(key as i32, held);
                if let Some(reserved) = reserved {
                    let _ = args.SetHandled(true);
                    emit(PageEvent::ReservedKey(id, reserved));
                } else if let Some(shortcut) = crate::reserved_key(key as i32, held | crate::KEY_UNHANDLED)
                    && shortcut_input.reader.borrow().is_some()
                    && args
                        .cast::<ICoreWebView2AcceleratorKeyPressedEventArgs2>()
                        .and_then(|args| args.SetIsBrowserAcceleratorKeyEnabled(false))
                        .is_ok()
                {
                    // Suppress Edge's own accelerator, leaving the page its chance to handle the key.
                    // WebView2 blocks synchronous calls until this callback returns.
                    let input = shortcut_input.clone();
                    let document = input.document.get();
                    later(move || {
                        if input.document.get() == document && current(id, generation) {
                            input.check_shortcut(key, held, shortcut);
                        }
                    });
                }
                Ok(())
            })),
            &mut token,
        );
        apply_extensions(id, &webview);
        let cookies = with_state(|state| {
            let profile = state.pages.get(&id)?.regular_profile()?;
            state.cookies.remove(profile)
        })
        .unwrap_or_default();
        if !cookies.is_empty() {
            set_cookies(&webview, &cookies);
        }
        let hidden = with_state(|state| state.pages.get(&id).is_some_and(|page| page.hidden));
        let _ = controller.SetIsVisible(!hidden);
        let pending = with_state(|state| {
            let page = state.pages.get_mut(&id)?;
            page.generation = generation;
            page.recovery = Recovery::Idle;
            page.controller = Some(controller.clone());
            page.webview = Some(webview.clone());
            Some(std::mem::take(&mut page.pending))
        });
        fit(id);
        if let Some((args, deferral)) = opened {
            let _ = args.SetNewWindow(&webview);
            let _ = args.SetHandled(true);
            let _ = deferral.Complete();
        }
        // Register after SetNewWindow: a receiver on the initial blank page stops receiving events when the
        // opener takes it over. NavigationCompleted enables the stream for each document.
        if let Ok(receiver) = webview.GetDevToolsProtocolEventReceiver(w!("Security.visibleSecurityStateChanged")) {
            let _ = receiver.add_DevToolsProtocolEventReceived(
                &DevToolsProtocolEventReceivedEventHandler::create(live_event!(move |sender, args| {
                    if let (Some(sender), Some(args)) = (sender, args) {
                        let source = take(|value| sender.Source(value));
                        let json = take(|value| args.ParameterObjectAsJson(value));
                        with_state(|state| {
                            if let Some(page) = state.pages.get_mut(&id)
                                && page.security.update(&source, &json)
                            {
                                emit(page.security.event(id));
                            }
                        });
                    }
                    Ok(())
                })),
                &mut token,
            );
        }
        for work in pending.unwrap_or_default() {
            work(&webview);
        }
    }
}

/// The page's scripts for a main-frame navigation to `url`: the site's Boost, the userscripts and the blocker's
/// hiding style, each replacing the last document's.
fn install_scripts(id: PageId, generation: u64, webview: &ICoreWebView2, url: &str) {
    let old = with_state(|state| {
        state.pages.get_mut(&id).map(|page| {
            page.url = url.to_owned();
            page.sources.clear();
            std::mem::take(&mut page.scripts)
        })
    });
    // SAFETY: a live web view.
    unsafe {
        for script in old.unwrap_or_default() {
            let _ = webview.RemoveScriptToExecuteOnDocumentCreated(&HSTRING::from(script));
        }
        if url.is_empty() || !(url.starts_with("http:") || url.starts_with("https:") || url.starts_with("file:")) {
            return;
        }
        for source in crate::document_scripts(id, url, url, true) {
            // Runs once a document, from whichever comes first: WebView2's document start or the content's. The
            // mark names the script by its text: the last navigation's scripts, whose removal WebView2 may not
            // have made yet, would otherwise mark a new one as run.
            let key = scripts::serde_json_string(&format!("{}{}", scripts::once_key(), crate::digest(&source)));
            let guarded = format!(
                "if (window.top === window && location.href === {} && !window[{key}]) {{\n\
                 Object.defineProperty(window, {key}, {{ value: true }});\n{source}\n}}",
                scripts::serde_json_string(url)
            );
            with_state(|state| {
                if let Some(page) = state.pages.get_mut(&id) {
                    page.sources.push(guarded.clone());
                }
            });
            let _ = webview.AddScriptToExecuteOnDocumentCreated(
                &HSTRING::from(guarded),
                &AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(move |_, script_id| {
                    with_state(|state| {
                        if let Some(page) = state.pages.get_mut(&id) {
                            if page.generation == generation && page.webview.is_some() {
                                page.scripts.push(script_id);
                            }
                        }
                    });
                    Ok(())
                })),
            );
        }
    }
}

/// A child frame of the page: as each of its documents starts loading, it runs the scripts for frames at its address
/// (a site's Boost, the userscripts that run in frames), as the Mac's WebKit pages add them per frame.
fn watch_frame(id: PageId, frame: ICoreWebView2Frame) {
    let Ok(frame) = frame.cast::<ICoreWebView2Frame2>() else { return };
    let address = Rc::new(RefCell::new(String::new()));
    let starting = address.clone();
    let mut token = 0i64;
    // SAFETY: COM calls on the live frame; the handlers run on this thread.
    unsafe {
        let _ = frame.add_NavigationStarting(
            &FrameNavigationStartingEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    *starting.borrow_mut() = take(|value| args.Uri(value));
                }
                Ok(())
            })),
            &mut token,
        );
        let _ = frame.add_ContentLoading(
            &FrameContentLoadingEventHandler::create(Box::new(move |sender, _| {
                let url = address.borrow().clone();
                let Some(frame) = sender.and_then(|sender| sender.cast::<ICoreWebView2Frame2>().ok()) else {
                    return Ok(());
                };
                if !(url.starts_with("http:") || url.starts_with("https:")) {
                    return Ok(());
                }
                let page_url =
                    with_state(|state| state.pages.get(&id).map(|page| page.url.clone())).unwrap_or_default();
                for source in crate::document_scripts(id, &url, &page_url, false) {
                    let guarded = format!(
                        "if (window.top !== window && location.href === {}) {{\n{source}\n}}",
                        scripts::serde_json_string(&url)
                    );
                    let _ = frame.ExecuteScript(
                        &HSTRING::from(guarded),
                        &ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(()))),
                    );
                }
                Ok(())
            })),
            &mut token,
        );
    }
}

/// A page asks for a new window: a Control-click opens a tab at the address; `window.open` and links with a
/// target get a page of their own, which keeps `window.opener`, and the shell gives it a tab.
fn new_window(opener: PageId, args: ICoreWebView2NewWindowRequestedEventArgs) {
    // SAFETY: COM calls on the live request.
    unsafe {
        let url = take(|value| args.Uri(value));
        if crate::is_share_navigation(&url) {
            let _ = args.SetHandled(true);
            return;
        }
        let flags = modifiers();
        let mut user = BOOL(0);
        let _ = args.IsUserInitiated(&mut user);
        if flags & 2 != 0 && user.as_bool() {
            let _ = args.SetHandled(true);
            emit(PageEvent::OpenRequested { opener, url, foreground: flags & 1 != 0 });
            return;
        }
        let Ok(deferral) = args.GetDeferral() else { return };
        let parking = PARKING.with(Cell::get);
        let Some((profile, private)) =
            with_state(|state| state.pages.get(&opener).map(|page| (page.profile.clone(), page.private)))
        else {
            let _ = deferral.Complete();
            return;
        };
        let id = with_state(|state| {
            let id = state.next_page;
            state.next_page += 1;
            id
        });
        let Some(host) = new_host(parking, id) else {
            let _ = deferral.Complete();
            return;
        };
        with_state(|state| {
            state.pages.insert(
                id,
                Page {
                    host,
                    controller: None,
                    webview: None,
                    pending: Vec::new(),
                    profile,
                    private,
                    hidden: false,
                    scripts: Vec::new(),
                    sources: Vec::new(),
                    find: None,
                    find_text: String::new(),
                    url: url.clone(),
                    view_source: None,
                    security: Default::default(),
                    navigating: false,
                    focus_waiting: false,
                    generation: 0,
                    recovery: Recovery::Idle,
                },
            )
        });
        emit(PageEvent::Created(id));
        let background = flags & 2 != 0 && flags & 1 == 0;
        emit(PageEvent::Opened { opener, page: id, url, foreground: !background });
        // The opener already owns a live controller in this environment.
        let opened = Some((args, deferral));
        if let Some(environment) = with_state(|state| state.environment.clone()) {
            make_controller(id, &environment, opened);
        } else {
            creation_failed(id, opened);
        }
    }
}

fn permission_requested(id: PageId, webview: &ICoreWebView2, args: ICoreWebView2PermissionRequestedEventArgs) {
    // SAFETY: COM calls on the live request.
    unsafe {
        let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
        let _ = args.PermissionKind(&mut kind);
        let name = match kind {
            COREWEBVIEW2_PERMISSION_KIND_CAMERA => "camera",
            COREWEBVIEW2_PERMISSION_KIND_MICROPHONE => "microphone",
            COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION => "location",
            COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ => "clipboard",
            COREWEBVIEW2_PERMISSION_KIND_WINDOW_MANAGEMENT => "windowManagement",
            COREWEBVIEW2_PERMISSION_KIND_MIDI_SYSTEM_EXCLUSIVE_MESSAGES => "midi",
            COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS => {
                // Site notifications: refused, as the Mac's WebKit pages refuse them.
                let _ = args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY);
                return;
            }
            // Autoplay, downloads and the rest: WebView2's own answer.
            _ => return,
        };
        let media = matches!(name, "camera" | "microphone");
        // WebView2 otherwise persists both Allow and Deny and can skip future permission events.
        // A runtime unable to limit a decision to this request must not retain a grant.
        if media
            && args
                .cast::<ICoreWebView2PermissionRequestedEventArgs3>()
                .and_then(|request| request.SetSavesInProfile(false))
                .is_err()
        {
            let _ = args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY);
            return;
        }
        let Ok(deferral) = args.GetDeferral() else {
            if media {
                let _ = args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY);
            }
            return;
        };
        let origin = take(|value| args.Uri(value));
        let origin = origin_of(&origin);
        let prompt = with_state(|state| {
            let prompt = crate::PROMPT_TAG | state.next_prompt;
            state.next_prompt += 1;
            prompt
        });
        let profile = with_state(|state| state.pages.get(&id)?.regular_profile().map(str::to_owned));
        if let Some(allowed) = crate::permissions::ask(id, prompt, profile.as_deref(), &origin, vec![name.to_owned()]) {
            let _ = args.SetState(if allowed {
                COREWEBVIEW2_PERMISSION_STATE_ALLOW
            } else {
                COREWEBVIEW2_PERMISSION_STATE_DENY
            });
            let _ = deferral.Complete();
            return;
        }
        with_state(|state| state.prompts.insert(prompt, (id, deferral, args)));
        let _ = webview;
    }
}

fn dialog_opening(id: PageId, args: ICoreWebView2ScriptDialogOpeningEventArgs) {
    // SAFETY: COM calls on the live request.
    unsafe {
        let mut kind = COREWEBVIEW2_SCRIPT_DIALOG_KIND::default();
        let _ = args.Kind(&mut kind);
        let kind = match kind {
            COREWEBVIEW2_SCRIPT_DIALOG_KIND_CONFIRM => 1,
            COREWEBVIEW2_SCRIPT_DIALOG_KIND_PROMPT => 2,
            COREWEBVIEW2_SCRIPT_DIALOG_KIND_BEFOREUNLOAD => 3,
            _ => 0,
        };
        let message = take(|value| args.Message(value));
        let default_text = take(|value| args.DefaultText(value));
        let origin = origin_of(&take(|value| args.Uri(value)));
        let Ok(deferral) = args.GetDeferral() else { return };
        let dialog = with_state(|state| {
            let dialog = crate::PROMPT_TAG | state.next_prompt;
            state.next_prompt += 1;
            state.dialogs.insert(dialog, (id, args, deferral));
            dialog
        });
        emit(PageEvent::DialogRequested { page: id, dialog, kind, message, default_text, origin });
    }
}

pub fn answer_dialog(dialog: u64, accepted: bool, text: Option<&str>) {
    let Some((_, args, deferral)) = with_state(|state| state.dialogs.remove(&dialog)) else { return };
    // SAFETY: the request's own deferral, completed once.
    unsafe {
        if accepted {
            if let Some(text) = text {
                let _ = args.SetResultText(&HSTRING::from(text));
            }
            let _ = args.Accept();
        }
        let _ = deferral.Complete();
    }
}

/// A page navigating or closing takes its dialogs away unanswered.
fn close_dialogs(id: PageId) {
    let open: Vec<u64> = with_state(|state| {
        state.dialogs.iter().filter(|(_, (page, ..))| *page == id).map(|(dialog, _)| *dialog).collect()
    });
    for dialog in open {
        answer_dialog(dialog, false, None);
        emit(PageEvent::DialogClosed { page: id, dialog });
    }
}

/// A context menu asked for in the page: WebView2 shows none; the shell's menu shows from what is under the
/// pointer, and the request stays open so its items can run (`context_command`).
fn context_menu_requested(id: PageId, args: ICoreWebView2ContextMenuRequestedEventArgs) {
    // SAFETY: COM calls on the live request.
    unsafe {
        let _ = args.SetHandled(true);
        let Ok(target) = args.ContextMenuTarget() else { return };
        let flag = |getter: &dyn Fn(*mut BOOL) -> windows::core::Result<()>| {
            let mut value = BOOL(0);
            let _ = getter(&mut value);
            value.as_bool()
        };
        let mut kind = COREWEBVIEW2_CONTEXT_MENU_TARGET_KIND::default();
        let _ = target.Kind(&mut kind);
        let media_type = match kind {
            COREWEBVIEW2_CONTEXT_MENU_TARGET_KIND_IMAGE => "image",
            COREWEBVIEW2_CONTEXT_MENU_TARGET_KIND_VIDEO => "video",
            COREWEBVIEW2_CONTEXT_MENU_TARGET_KIND_AUDIO => "audio",
            _ => "none",
        };
        let link =
            if flag(&|value| target.HasLinkUri(value)) { take(|value| target.LinkUri(value)) } else { String::new() };
        let link_text = if link.is_empty() { String::new() } else { take(|value| target.LinkText(value)) };
        let source = if flag(&|value| target.HasSourceUri(value)) {
            take(|value| target.SourceUri(value))
        } else {
            String::new()
        };
        let selection = if flag(&|value| target.HasSelection(value)) {
            take(|value| target.SelectionText(value))
        } else {
            String::new()
        };
        let editable = flag(&|value| target.IsEditable(value));
        let page_url = take(|value| target.PageUri(value));
        let mut location = windows::Win32::Foundation::POINT::default();
        let _ = args.Location(&mut location);
        // WebView2 places the menu in the web view's pixels; the shell takes points.
        let scale = dpi_scale(id);
        let at = ((f64::from(location.x) / scale).round() as i32, (f64::from(location.y) / scale).round() as i32);
        let Ok(deferral) = args.GetDeferral() else { return };
        if let Some((_, old)) = with_state(|state| state.menus.insert(id, (args, deferral))) {
            let _ = old.Complete();
        }
        emit(PageEvent::ContextMenu(
            id,
            crate::context_menu_json(at, &link, &link_text, &source, media_type, &selection, editable, &page_url),
        ));
    }
}

/// The shell's menu commands: WebView2's own item of the held menu where it has one (copy image, save, inspect,
/// editing), else the editing command or DevTools.
pub fn context_command(page: PageId, command: &str, _argument: &str) {
    let name = match command {
        "copy_image" => "copyImage",
        "save_image" => "saveImageAs",
        "save_link" => "saveLinkAs",
        "inspect" | "devtools" => "inspectElement",
        "copy" => "copy",
        "cut" => "cut",
        "paste" => "paste",
        "paste_plain" => "pasteAndMatchStyle",
        "undo" => "undo",
        "redo" => "redo",
        "select_all" => "selectAll",
        _ => "",
    };
    let held = with_state(|state| state.menus.remove(&page));
    let mut ran = false;
    if let Some((args, deferral)) = held {
        // SAFETY: COM calls on the held request, completed once.
        unsafe {
            if let Some(command_id) = args.MenuItems().ok().and_then(|items| find_item(&items, name)) {
                ran = args.SetSelectedCommandId(command_id).is_ok();
            }
            let _ = deferral.Complete();
        }
    }
    if ran {
        return;
    }
    match command {
        "inspect" | "devtools" => show_devtools(page, None),
        "delete" => _ = send_action(page, "delete:"),
        _ => {
            let selector = match command {
                "copy" => "copy:",
                "cut" => "cut:",
                "paste" => "paste:",
                "paste_plain" => "pasteAsPlainText:",
                "undo" => "undo:",
                "redo" => "redo:",
                "select_all" => "selectAll:",
                _ => return,
            };
            send_action(page, selector);
        }
    }
}

/// The command id of the menu item named `name`, in submenus too.
fn find_item(items: &ICoreWebView2ContextMenuItemCollection, name: &str) -> Option<i32> {
    if name.is_empty() {
        return None;
    }
    // SAFETY: COM calls on the live collection.
    unsafe {
        let mut count = 0u32;
        let _ = items.Count(&mut count);
        for index in 0..count {
            let Ok(item) = items.GetValueAtIndex(index) else { continue };
            if take(|value| item.Name(value)) == name {
                let mut command_id = 0;
                let _ = item.CommandId(&mut command_id);
                return Some(command_id);
            }
            if let Some(found) = item.Children().ok().and_then(|children| find_item(&children, name)) {
                return Some(found);
            }
        }
    }
    None
}

/// `scheme://host[:port]` of an address.
fn origin_of(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else { return url.to_owned() };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    format!("{scheme}://{host}")
}

pub fn answer_permission(prompt: u64, allowed: Option<bool>) {
    let Some((_, deferral, args)) = with_state(|state| state.prompts.remove(&prompt)) else { return };
    // SAFETY: the request's own deferral, completed once.
    unsafe {
        let state = match allowed {
            Some(true) => COREWEBVIEW2_PERMISSION_STATE_ALLOW,
            Some(false) => COREWEBVIEW2_PERMISSION_STATE_DENY,
            // DEFAULT would open a second, native prompt. For media, deny just this request.
            None => {
                let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
                let _ = args.PermissionKind(&mut kind);
                if matches!(kind, COREWEBVIEW2_PERMISSION_KIND_CAMERA | COREWEBVIEW2_PERMISSION_KIND_MICROPHONE) {
                    COREWEBVIEW2_PERMISSION_STATE_DENY
                } else {
                    COREWEBVIEW2_PERMISSION_STATE_DEFAULT
                }
            }
        };
        let _ = args.SetState(state);
        let _ = deferral.Complete();
    }
}

/// Withdraws a page's open prompts unanswered.
fn withdraw_prompts(id: PageId) {
    let prompts: Vec<u64> = with_state(|state| {
        state.prompts.iter().filter(|(_, (page, ..))| *page == id).map(|(prompt, _)| *prompt).collect()
    });
    for prompt in prompts {
        crate::permissions::withdraw(id, prompt);
        answer_permission(prompt, None);
    }
}

/// A download goes into the download folder, reported to the shell, with no download bubble of WebView2's.
fn download_starting(id: PageId, args: ICoreWebView2DownloadStartingEventArgs) {
    // SAFETY: COM calls on the live download.
    unsafe {
        let Some((folder, profile_path)) = crate::downloads::source(id) else {
            let _ = args.SetCancel(true);
            return;
        };
        let Ok(operation) = args.DownloadOperation() else {
            let _ = args.SetCancel(true);
            return;
        };
        let suggested = take(|value| args.ResultFilePath(value));
        let name = std::path::Path::new(&suggested).file_name().map(|name| name.to_string_lossy().into_owned());
        // WebView2 takes Windows paths only: Settings may have written the folder with forward slashes.
        let path = std::path::PathBuf::from(
            crate::unique_download_path(&folder, name.as_deref().unwrap_or("download"))
                .to_string_lossy()
                .replace('/', "\\"),
        );
        if args.SetResultFilePath(&HSTRING::from(path.as_os_str())).is_err() || args.SetHandled(true).is_err() {
            let _ = args.SetCancel(true);
            return;
        }
        let download = with_state(|state| {
            let download = crate::DOWNLOAD_TAG | state.next_download;
            state.next_download += 1;
            state.downloads.insert(download, operation.clone());
            download
        });
        let url = take(|value| operation.Uri(value));
        let path_text = path.to_string_lossy().into_owned();
        let last = Rc::new(Cell::new((std::time::Instant::now(), 0i64)));
        let report = Rc::new(move |operation: &ICoreWebView2DownloadOperation| {
            let mut received = 0i64;
            let mut total = 0i64;
            let _ = operation.BytesReceived(&mut received);
            let _ = operation.TotalBytesToReceive(&mut total);
            let mut state = COREWEBVIEW2_DOWNLOAD_STATE::default();
            let _ = operation.State(&mut state);
            let state = match state {
                COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED => 1,
                COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED => {
                    let mut reason = COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON::default();
                    let _ = operation.InterruptReason(&mut reason);
                    if reason == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED { 2 } else { 3 }
                }
                _ => 0,
            };
            let (time, bytes) = last.get();
            let elapsed = time.elapsed().as_secs_f64();
            let speed = if elapsed > 0.2 { ((received - bytes) as f64 / elapsed) as i64 } else { 0 };
            if elapsed > 0.2 {
                last.set((std::time::Instant::now(), received));
            }
            emit(PageEvent::DownloadUpdated(Download {
                page: id,
                profile_path: profile_path.clone(),
                id: download,
                file_name: std::path::Path::new(&path_text)
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                url: url.clone(),
                path: path_text.clone(),
                received_bytes: received,
                total_bytes: total.max(0),
                bytes_per_second: speed.max(0),
                state,
            }));
            if state != 0 {
                with_state(|known| known.downloads.remove(&download));
            }
        });
        report(&operation);
        let mut token = 0i64;
        let bytes_report = report.clone();
        let _ = operation.add_BytesReceivedChanged(
            &BytesReceivedChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(sender) = sender {
                    bytes_report(&sender);
                }
                Ok(())
            })),
            &mut token,
        );
        let _ = operation.add_StateChanged(
            &StateChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(sender) = sender {
                    report(&sender);
                }
                Ok(())
            })),
            &mut token,
        );
    }
}

pub fn cancel_download(id: u32) {
    if let Some(operation) = with_state(|state| state.downloads.get(&id).cloned()) {
        // SAFETY: a live download.
        let _ = unsafe { operation.Cancel() };
    }
}

/// CEF's `cef_resource_type_t` for WebView2's resource context, as the blocker numbers kinds.
fn resource_type(context: COREWEBVIEW2_WEB_RESOURCE_CONTEXT) -> i64 {
    match context {
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT => 1,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET => 2,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT => 3,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE => 4,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT => 5,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA => 8,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST | COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH => 13,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING => 14,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_CSP_VIOLATION_REPORT => 16,
        _ => 6,
    }
}

/// A request of the page: the app's own page for openarc://, a 403 for what the blocker stops.
fn resource_requested(id: PageId, args: ICoreWebView2WebResourceRequestedEventArgs) {
    // SAFETY: COM calls on the live request.
    unsafe {
        let Ok(request) = args.Request() else { return };
        let url = take(|value| request.Uri(value));
        let Some(environment) = with_state(|state| state.environment.clone()) else { return };
        let respond = |status: i32, reason: &str, html: Option<&str>| {
            let stream = html.and_then(|html| memory_stream(html.as_bytes()));
            let headers = if html.is_some() { "Content-Type: text/html; charset=utf-8" } else { "" };
            if let Ok(response) = environment.CreateWebResourceResponse(
                stream.as_ref(),
                status,
                &HSTRING::from(reason),
                &HSTRING::from(headers),
            ) {
                let _ = args.SetResponse(&response);
            }
        };
        if url.starts_with("openarc:") {
            match crate::internal_page(&url) {
                Some(crate::InternalPage::Html(status, html)) => respond(i32::from(status), "OK", Some(&html)),
                Some(crate::InternalPage::Taken) => respond(204, "No Content", None),
                None => respond(404, "Not Found", Some("")),
            }
            return;
        }
        let mut context = COREWEBVIEW2_WEB_RESOURCE_CONTEXT::default();
        let _ = args.ResourceContext(&mut context);
        if context == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT {
            return;
        }
        let page_url = with_state(|state| state.pages.get(&id).map(|page| page.url.clone())).unwrap_or_default();
        let source = request.Headers().ok().and_then(|headers| {
            let origin = take(|value| headers.GetHeader(w!("Origin"), value));
            crate::request_source(origin, || take(|value| headers.GetHeader(w!("Referer"), value)))
        });
        let blocked = FILTER.with(|filter| {
            filter
                .borrow()
                .as_ref()
                .is_some_and(|filter| filter(id, &url, source.as_deref(), &page_url, resource_type(context)))
        });
        if blocked {
            respond(403, "Blocked", None);
        }
    }
}

/// An IStream over a copy of `data`.
fn memory_stream(data: &[u8]) -> Option<windows::Win32::System::Com::IStream> {
    // SAFETY: SHCreateMemStream copies the bytes.
    unsafe { windows::Win32::UI::Shell::SHCreateMemStream(Some(data)) }
}

pub fn set_request_filter(filter: crate::RequestFilter) {
    FILTER.with(|slot| *slot.borrow_mut() = Some(filter));
}

/// # Safety
///
/// `parent` is a live HWND of this thread.
pub unsafe fn attach_page(page: PageId, parent: *mut c_void) -> bool {
    let Some(host) = with_state(|state| {
        state.pages.get_mut(&page).map(|page| {
            page.hidden = false;
            page.host
        })
    }) else {
        return false;
    };
    // SAFETY: both windows of this thread.
    unsafe {
        let _ = SetParent(host, Some(HWND(parent)));
        let mut rect = RECT::default();
        let _ = GetClientRect(HWND(parent), &mut rect);
        let _ = SetWindowPos(
            host,
            None,
            0,
            0,
            rect.right - rect.left,
            rect.bottom - rect.top,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        let _ = ShowWindow(host, SW_SHOW);
    }
    if let Some(controller) = controller(page) {
        // SAFETY: a live controller.
        let _ = unsafe { controller.SetIsVisible(true) };
    }
    fit(page);
    true
}

fn navigate(id: PageId, webview: &ICoreWebView2, url: &str, first: bool) {
    let Some(generation) = with_state(|state| {
        let page = state.pages.get_mut(&id)?;
        if first {
            page.recovery.request(url);
        }
        Some(page.generation)
    }) else {
        return;
    };
    // SAFETY: this is the page's controller on the UI thread.
    let result = unsafe { webview.Navigate(&HSTRING::from(url)) };
    log::debug!("web view page {id} navigation request: {result:?}");
    if let Err(error) = result {
        if error.code() == ERROR_INVALID_STATE.to_hresult() {
            // ERROR_INVALID_STATE can precede ProcessFailed.
            browser_exited(id, generation);
        } else {
            with_state(|state| {
                if let Some(page) = state.pages.get_mut(&id) {
                    page.recovery = Recovery::Idle;
                }
            });
        }
    }
}

/// WebView2 reports the same browser exit to each controller. Retire its environment once, and
/// replace each controller outside the callback. Delayed notifications cannot retire a new one.
fn browser_exited(id: PageId, generation: u64) {
    later(move || {
        let retired = with_state(|state| {
            let page = state.pages.get_mut(&id)?;
            if page.generation != generation {
                return None;
            }
            let webview = page.webview.take()?;
            let environment = if state.generation == generation {
                state.generation += 1;
                state.extensions_applied.clear();
                state.environment.take()
            } else {
                None
            };
            page.navigating = false;
            page.focus_waiting = false;
            page.scripts.clear();
            page.sources.clear();
            page.find_text.clear();
            page.security.start(None, page.url.clone());
            emit(page.security.event(id));
            Some((page.recovery.lost(), page.controller.take(), webview, page.find.take(), environment))
        });
        let Some((retry, controller, webview, find, environment)) = retired else { return };
        dismiss_requests(id);
        if let Some(controller) = controller {
            // SAFETY: release the old controller, preserving the page's host, profile and private flag.
            let _ = unsafe { controller.Close() };
        }
        drop((webview, find, environment));
        emit(PageEvent::LoadingChanged { page: id, loading: false, can_go_back: false, can_go_forward: false });
        if let Some(url) = retry {
            recreate(id, url);
        } else {
            emit(PageEvent::BrowserProcessExited(id));
        }
    });
}

fn recreate(id: PageId, url: String) {
    let Some(folder) = crate::data_directory().and_then(|root| user_data_folder(&root).ok()) else {
        emit(PageEvent::BrowserProcessExited(id));
        return;
    };
    if with_state(|state| {
        let Some(page) = state.pages.get_mut(&id) else { return false };
        if !matches!(page.recovery, Recovery::Lost) {
            return false;
        }
        page.recovery = Recovery::Rebuilding;
        page.url = url.clone();
        page.pending.push(Box::new(move |webview| navigate(id, webview, &url, false)));
        true
    }) {
        request_controller(id, &folder);
    }
}

pub fn load(page: PageId, url: &str) {
    let url = url.to_owned();
    with_state(|state| {
        if let Some(page) = state.pages.get_mut(&page) {
            page.view_source = url.starts_with(VIEW_SOURCE).then(|| url.clone());
        }
    });
    later(move || {
        if with_state(|state| state.pages.get(&page).is_some_and(|entry| matches!(entry.recovery, Recovery::Lost))) {
            recreate(page, url);
        } else {
            when_ready(page, move |webview| navigate(page, webview, &url, true));
        }
    });
}

pub fn command(page: PageId, command: i32) {
    let Some(webview) = webview(page) else {
        if matches!(command, 2 | 4)
            && let Some(url) = with_state(|state| {
                let p = state.pages.get(&page)?;
                matches!(p.recovery, Recovery::Lost).then(|| p.view_source.clone().unwrap_or_else(|| p.url.clone()))
            })
        {
            // No document history survived. This is a new GET, never WebView2's replay of a POST.
            recreate(page, url);
        }
        return;
    };
    with_state(|state| {
        if let Some(page) = state.pages.get_mut(&page) {
            page.recovery = Recovery::Idle;
        }
    });
    // SAFETY: a live web view.
    unsafe {
        let _ = match command {
            0 => webview.GoBack(),
            1 => webview.GoForward(),
            2 => webview.Reload(),
            3 => webview.Stop(),
            4 => {
                devtools(page, "Page.reload", "{\"ignoreCache\":true}", Box::new(|_| {}));
                Ok(())
            }
            _ => Ok(()),
        };
    }
}

pub fn set_hidden(page: PageId, hidden: bool) {
    let host = with_state(|state| {
        state.pages.get_mut(&page).map(|page| {
            page.hidden = hidden;
            page.host
        })
    });
    let Some(host) = host else { return };
    // SAFETY: the page's own host window and controller.
    unsafe {
        let _ = ShowWindow(host, if hidden { SW_HIDE } else { SW_SHOW });
        if let Some(controller) = controller(page) {
            let _ = controller.SetIsVisible(!hidden);
        }
    }
}

pub fn set_focus(page: PageId, focus_page: bool) {
    if focus_page {
        later(move || focus(page));
    }
}

pub fn set_bounds(page: PageId, (x, y, width, height): (i32, i32, i32, i32)) {
    let Some(host) = with_state(|state| state.pages.get(&page).map(|page| page.host)) else { return };
    if width > 0 && height > 0 {
        // SAFETY: the page's own host window.
        let _ = unsafe { SetWindowPos(host, None, x, y, width, height, SWP_NOZORDER | SWP_NOACTIVATE) };
    }
}

fn dismiss_requests(page: PageId) {
    withdraw_prompts(page);
    close_dialogs(page);
    if let Some((_, deferral)) = with_state(|state| state.menus.remove(&page)) {
        // SAFETY: the held request's deferral, completed once.
        let _ = unsafe { deferral.Complete() };
    }
}

pub fn close(page: PageId) {
    dismiss_requests(page);
    let Some(closed) = with_state(|state| state.pages.remove(&page)) else { return };
    // SAFETY: the page's own controller and host window, gone after.
    unsafe {
        if let Some(controller) = &closed.controller {
            let _ = controller.Close();
        }
        let _ = DestroyWindow(closed.host);
    }
    emit(PageEvent::Closed(page));
}

/// WebView2's find (the runtime's `ICoreWebView2Find`): it counts the matches and tells the selected one.
pub fn find(page: PageId, text: &str, forward: bool) {
    let Some(webview) = webview(page) else { return };
    let same =
        with_state(|state| state.pages.get(&page).is_some_and(|known| known.find_text == text && known.find.is_some()));
    // SAFETY: COM calls on the live web view and its find.
    unsafe {
        if same {
            if let Some(find) = with_state(|state| state.pages.get(&page).and_then(|known| known.find.clone())) {
                let _ = if forward { find.FindNext() } else { find.FindPrevious() };
            }
            return;
        }
        let Ok(find) = webview.cast::<ICoreWebView2_28>().and_then(|webview| webview.Find()) else { return };
        let Some(environment) = with_state(|state| state.environment.clone()) else { return };
        let Ok(options) =
            environment.cast::<ICoreWebView2Environment15>().and_then(|environment| environment.CreateFindOptions())
        else {
            return;
        };
        let _ = options.SetFindTerm(&HSTRING::from(text));
        let _ = options.SetIsCaseSensitive(false);
        let _ = options.SetSuppressDefaultFindDialog(true);
        let _ = options.SetShouldHighlightAllMatches(true);
        let first = with_state(|state| {
            state.pages.get_mut(&page).map(|known| {
                known.find_text = text.to_owned();
                let first = known.find.is_none();
                known.find = Some(find.clone());
                first
            })
        });
        if first == Some(true) {
            let report = move |find: &ICoreWebView2Find| {
                let (mut count, mut active) = (0i32, 0i32);
                let _ = find.MatchCount(&mut count);
                let _ = find.ActiveMatchIndex(&mut active);
                emit(PageEvent::FindResult {
                    page,
                    matches: i64::from(count.max(0)),
                    active: i64::from(active.max(0)),
                });
            };
            let mut token = 0i64;
            let _ = find.add_MatchCountChanged(
                &FindMatchCountChangedEventHandler::create(Box::new(move |sender, _| {
                    if let Some(sender) = sender {
                        report(&sender);
                    }
                    Ok(())
                })),
                &mut token,
            );
            let _ = find.add_ActiveMatchIndexChanged(
                &FindActiveMatchIndexChangedEventHandler::create(Box::new(move |sender, _| {
                    if let Some(sender) = sender {
                        report(&sender);
                    }
                    Ok(())
                })),
                &mut token,
            );
        }
        if text.is_empty() {
            let _ = find.Stop();
            emit(PageEvent::FindResult { page, matches: 0, active: 0 });
            return;
        }
        let _ = find.Start(&options, &FindStartCompletedHandler::create(Box::new(|_| Ok(()))));
    }
}

pub fn stop_finding(page: PageId) {
    let find = with_state(|state| {
        state.pages.get_mut(&page).and_then(|known| {
            known.find_text.clear();
            known.find.clone()
        })
    });
    if let Some(find) = find {
        // SAFETY: the page's live find.
        let _ = unsafe { find.Stop() };
    }
}

pub fn zoom(page: PageId) -> f64 {
    let mut zoom = 1.;
    if let Some(controller) = controller(page) {
        // SAFETY: a live controller.
        let _ = unsafe { controller.ZoomFactor(&mut zoom) };
    }
    zoom
}

pub fn set_zoom(page: PageId, zoom: f64) {
    if let Some(controller) = controller(page) {
        // SAFETY: a live controller.
        let _ = unsafe { controller.SetZoomFactor(zoom) };
    }
}

pub fn evaluate(page: PageId, script: &str, done: Callback<Option<String>>) {
    let Some(webview) = webview(page) else {
        done(None);
        return;
    };
    let done = RefCell::new(Some(done));
    // SAFETY: a live web view; the handler runs once.
    let started = unsafe {
        webview.ExecuteScript(
            &HSTRING::from(script),
            &ExecuteScriptCompletedHandler::create(Box::new(move |result, json| {
                if let Some(done) = done.borrow_mut().take() {
                    done(result.ok().and_then(|_| crate::value_text(&json)));
                }
                Ok(())
            })),
        )
    };
    let _ = started;
}

/// DevTools' protocol, which WebView2 has in full: each method goes to the page as it is.
pub fn devtools(page: PageId, method: &str, params: &str, done: Callback<Option<String>>) {
    let Some(webview) = webview(page) else {
        done(None);
        return;
    };
    let done = RefCell::new(Some(done));
    let params = if params.trim().is_empty() { "{}" } else { params };
    // SAFETY: a live web view; the handler runs once.
    let _ = unsafe {
        webview.CallDevToolsProtocolMethod(
            &HSTRING::from(method),
            &HSTRING::from(params),
            &CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |result, json| {
                if let Some(done) = done.borrow_mut().take() {
                    done(result.ok().map(|_| json));
                }
                Ok(())
            })),
        )
    };
}

/// A picture of what the page shows through DevTools' `Page.captureScreenshot`: the viewport, cut to `fraction` of
/// it or scaled to `pixel_width`.
fn capture(page: PageId, pixel_width: f64, fraction: Option<[f64; 4]>, done: Callback<Option<Vec<u8>>>) {
    devtools(
        page,
        "Page.getLayoutMetrics",
        "{}",
        Box::new(move |metrics| {
            let metrics: serde_json::Value =
                metrics.and_then(|metrics| serde_json::from_str(&metrics).ok()).unwrap_or_default();
            let viewport = &metrics["cssVisualViewport"];
            let number = |name: &str| viewport[name].as_f64().unwrap_or(0.);
            let (x, y, width, height) =
                (number("pageX"), number("pageY"), number("clientWidth"), number("clientHeight"));
            if width <= 0. || height <= 0. {
                done(None);
                return;
            }
            let scale = number("scale").max(0.01) * dpi_scale(page);
            let clip = match fraction {
                Some([fx, fy, fw, fh]) => serde_json::json!({
                    "x": x + fx * width, "y": y + fy * height, "width": fw * width, "height": fh * height, "scale": 1.
                }),
                None => serde_json::json!({
                    "x": x, "y": y, "width": width, "height": height,
                    "scale": if pixel_width > 0. { (pixel_width / width).min(scale) } else { scale },
                }),
            };
            let params = serde_json::json!({ "format": "png", "clip": clip, "fromSurface": true }).to_string();
            devtools(
                page,
                "Page.captureScreenshot",
                &params,
                Box::new(move |answer| {
                    let data = answer
                        .and_then(|answer| serde_json::from_str::<serde_json::Value>(&answer).ok())
                        .and_then(|answer| answer["data"].as_str().map(str::to_owned));
                    done(data.and_then(|data| crate::base64_decode(&data)));
                }),
            );
        }),
    );
}

/// The host's pixels per point.
fn dpi_scale(page: PageId) -> f64 {
    let host = with_state(|state| state.pages.get(&page).map(|page| page.host));
    // SAFETY: the page's own host window.
    host.map_or(1., |host| f64::from(unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(host) }.max(96)) / 96.)
}

pub fn capture_preview(page: PageId, pixel_width: f64, done: Callback<Option<Vec<u8>>>) {
    capture(page, pixel_width, None, done);
}

pub fn capture_region(page: PageId, fraction: [f64; 4], done: Callback<Option<Vec<u8>>>) {
    capture(page, 0., Some(fraction), done);
}

pub fn set_muted(page: PageId, muted: bool) {
    if let Some(webview) = webview(page).and_then(|webview| webview.cast::<ICoreWebView2_8>().ok()) {
        // SAFETY: a live web view.
        let _ = unsafe { webview.SetIsMuted(muted) };
    }
}

/// Picture in Picture through the page's own video API, with the user activation a click would give, which
/// `requestPictureInPicture` needs (DevTools' `Runtime.evaluate` with `userGesture`).
pub fn set_picture_in_picture(page: PageId, active: bool) {
    let params = serde_json::json!({
        "expression": scripts::picture_in_picture(active),
        "userGesture": true,
        "awaitPromise": true,
    })
    .to_string();
    devtools(page, "Runtime.evaluate", &params, Box::new(|_| {}));
}

/// The browser's print preview, as File › Print and `window.print()` show it.
pub fn print(page: PageId) {
    if let Some(webview) = webview(page).and_then(|webview| webview.cast::<ICoreWebView2_16>().ok()) {
        // SAFETY: a live web view.
        let _ = unsafe { webview.ShowPrintUI(COREWEBVIEW2_PRINT_DIALOG_KIND_BROWSER) };
    }
}

pub fn process_id(_page: PageId) -> Option<u32> {
    None
}

/// Drain notifications for the old document before enabling a new stream. A reload can have the same URL,
/// so check the navigation id again after the asynchronous disable.
fn watch_security(id: PageId, generation: u64, navigation: u64) {
    devtools(
        id,
        "Security.disable",
        "{}",
        Box::new(move |result| {
            if !current(id, generation) {
                return;
            }
            let (Some(_), Some(sender)) = (result, webview(id)) else { return };
            // SAFETY: a live web view.
            let source = take(|value| unsafe { sender.Source(value) });
            if with_state(|state| state.pages.get_mut(&id).is_some_and(|page| page.security.watch(navigation, &source)))
            {
                devtools(id, "Security.enable", "{}", Box::new(|_| {}));
            }
        }),
    );
}

/// The page's certificate chain, leaf first, as its visible security state last gave it.
pub fn certificate_chain(page: PageId) -> Vec<Vec<u8>> {
    with_state(|state| state.pages.get(&page).map(|page| page.security.certificates.clone())).unwrap_or_default()
}

/// The profile's extensions (the core's `webkit_pages::page_extensions` as JSON): its pages run them from their next
/// page on.
pub fn set_extensions(profile_key: &str, json: &str) {
    let Ok(entries) = serde_json::from_str::<Vec<serde_json::Value>>(json) else { return };
    let Some(wanted) = entries
        .iter()
        .map(|entry| {
            Some((
                entry["id"].as_str()?.to_owned(),
                entry["directory"].as_str()?.to_owned(),
                entry["allowsPrivate"].as_bool().unwrap_or(false),
            ))
        })
        .collect::<Option<Vec<_>>>()
    else {
        return;
    };
    let profile = profile_name(Some(profile_key));
    with_state(|state| {
        if state.extensions.get(&profile) != Some(&wanted) {
            state.extensions.insert(profile.clone(), wanted);
            state.extensions_applied.remove(&profile);
            state.extensions_applied.remove(&format!("{profile} private"));
        }
    });
}

#[test]
fn private_extension_changes_invalidate_the_previous_selection() {
    let key = "extension-update-fixture";
    let profile = profile_name(Some(key));
    let update = || with_state(|state| extension_update(state, &profile, true));
    set_extensions(key, r#"[{"id":"one","directory":"folder","allowsPrivate":true}]"#);
    assert_eq!(update(), Some(vec![("one".into(), "folder".into())]));
    for broken in ["[", "[{}]"] {
        set_extensions(key, broken);
        assert_eq!(update(), None);
    }
    set_extensions(key, r#"[{"id":"one","directory":"folder","allowsPrivate":false}]"#);
    assert_eq!(update(), Some(vec![]));
    assert_eq!(update(), None);
}

/// None leaves installed extensions alone. Only an explicitly empty list removes them all.
fn extension_update(state: &mut State, profile: &str, private: bool) -> Option<Vec<(String, String)>> {
    let entries = state.extensions.get(profile)?;
    let key = if private { format!("{profile} private") } else { profile.to_owned() };
    if !state.extensions_applied.insert(key) {
        return None;
    }
    Some(
        entries
            .iter()
            .filter(|(_, _, allows_private)| !private || *allows_private)
            .map(|(id, directory, _)| (id.clone(), directory.clone()))
            .collect(),
    )
}

#[test]
fn another_page_does_not_request_removing_the_profiles_extensions() {
    let mut state = State::default();
    assert_eq!(extension_update(&mut state, "P", false), None);
    state.extensions.insert("P".into(), vec![("one".into(), "folder".into(), false)]);
    assert_eq!(extension_update(&mut state, "P", false), Some(vec![("one".into(), "folder".into())]));
    assert_eq!(extension_update(&mut state, "P", false), None);
    assert_eq!(extension_update(&mut state, "P", true), Some(vec![]));
    assert_eq!(extension_update(&mut state, "P", true), None);
    state.extensions.insert("Q".into(), vec![]);
    assert_eq!(extension_update(&mut state, "Q", false), Some(vec![]));
}

/// Apply each profile's update once. InPrivate pages run only extensions allowed in private browsing.
fn apply_extensions(id: PageId, webview: &ICoreWebView2) {
    let Some(wanted) = with_state(|state| {
        let page = state.pages.get(&id)?;
        let (profile, private) = (page.profile.clone(), page.private);
        extension_update(state, &profile, private)
    }) else {
        return;
    };
    // SAFETY: COM calls on the live web view's profile.
    unsafe {
        let Ok(profile) = webview
            .cast::<ICoreWebView2_13>()
            .and_then(|webview| webview.Profile())
            .and_then(|profile| profile.cast::<ICoreWebView2Profile7>())
        else {
            return;
        };
        let adding = profile.clone();
        let _ = profile.GetBrowserExtensions(&ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(
            move |_, list| {
                let mut installed = Vec::new();
                if let Some(list) = list {
                    let mut count = 0u32;
                    let _ = list.Count(&mut count);
                    for index in 0..count {
                        if let Ok(extension) = list.GetValueAtIndex(index) {
                            installed.push((take(|value| extension.Id(value)), extension));
                        }
                    }
                }
                for (id, extension) in &installed {
                    if !wanted.iter().any(|(wanted_id, _)| wanted_id == id) {
                        let _ = extension.Remove(&BrowserExtensionRemoveCompletedHandler::create(Box::new(|_| Ok(()))));
                    }
                }
                for (id, directory) in &wanted {
                    if installed.iter().any(|(installed_id, _)| installed_id == id) {
                        continue;
                    }
                    let _ = adding.AddBrowserExtension(
                        &HSTRING::from(directory.as_str()),
                        &ProfileAddBrowserExtensionCompletedHandler::create(Box::new(|result, _| {
                            if let Err(error) = result {
                                log::error!("WebView2 did not add an extension: {error}");
                            }
                            Ok(())
                        })),
                    );
                }
                Ok(())
            },
        )));
    }
}

/// WebView2's own DevTools, in a window of their own (which the shell docks beside the page); the command closes
/// them when they show, as Chrome's toggles. WebView2 has no call to close them, so the layer closes their window,
/// found by its title among the windows of WebView2's processes.
pub fn show_devtools(page: PageId, _panel: Option<&str>) {
    let url = with_state(|state| state.pages.get(&page).map(|page| page.url.clone())).unwrap_or_default();
    if let Some(tools) = devtools_window(&url) {
        // SAFETY: a window handle the enumeration just gave.
        let _ = unsafe { PostMessageW(Some(tools), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        return;
    }
    if let Some(webview) = webview(page) {
        // SAFETY: a live web view.
        let _ = unsafe { webview.OpenDevToolsWindow() };
    }
}

/// The DevTools window of WebView2's for the page at `url`: titled "DevTools - " and the address without its
/// scheme, in another process than this one, at the top level or docked in one of this process's windows.
fn devtools_window(url: &str) -> Option<HWND> {
    let address = url.split_once("://").map_or(url, |(_, rest)| rest).trim_end_matches('/').to_owned();
    if address.is_empty() {
        return None;
    }
    struct Search {
        address: String,
        own: u32,
        found: Option<HWND>,
    }
    /// Whether `window` is the tools' window; notes it in the search.
    fn check(window: HWND, search: &mut Search) -> bool {
        let mut process = 0u32;
        // SAFETY: a window handle an enumeration gave, and a buffer of the size passed.
        unsafe { GetWindowThreadProcessId(window, Some(&raw mut process)) };
        let mut text = [0u16; 512];
        // SAFETY: as above. The title as the system keeps it: GetWindowTextW would send WM_GETTEXT to this
        // process's windows, which GPUI would take while it is borrowed.
        let length = unsafe { InternalGetWindowText(window, &mut text) }.max(0) as usize;
        let title = String::from_utf16_lossy(&text[..length]);
        let found = process != search.own
            && title.strip_prefix("DevTools - ").is_some_and(|rest| rest.trim_end_matches('/') == search.address);
        if found {
            search.found = Some(window);
        }
        found
    }
    unsafe extern "system" fn visit_child(window: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the search the enumeration was started with, alive through it.
        let search = unsafe { &mut *(data.0 as *mut Search) };
        BOOL(i32::from(!check(window, search)))
    }
    unsafe extern "system" fn visit(window: HWND, data: LPARAM) -> BOOL {
        // SAFETY: as above.
        let search = unsafe { &mut *(data.0 as *mut Search) };
        if check(window, search) {
            return BOOL(0);
        }
        // Docked: inside one of this process's windows.
        let mut process = 0u32;
        // SAFETY: a window handle the enumeration gave.
        unsafe { GetWindowThreadProcessId(window, Some(&raw mut process)) };
        if process == search.own {
            // SAFETY: the search lives through the enumeration.
            let _ = unsafe { EnumChildWindows(Some(window), Some(visit_child), data) };
        }
        BOOL(i32::from(search.found.is_none()))
    }
    let mut search = Search { address, own: std::process::id(), found: None };
    // SAFETY: the search lives through the enumeration.
    let _ = unsafe { EnumWindows(Some(visit), LPARAM(&mut search as *mut Search as isize)) };
    search.found
}

/// AppKit's text actions as the page's own editing commands, through DevTools' key events.
pub fn send_action(page: PageId, selector: &str) -> bool {
    let command = match selector {
        "copy:" => "copy",
        "cut:" => "cut",
        "paste:" => "paste",
        "pasteAsPlainText:" => "pasteAndMatchStyle",
        "selectAll:" => "selectAll",
        "undo:" => "undo",
        "redo:" => "redo",
        "delete:" => "deleteForward",
        _ => return false,
    };
    let params = serde_json::json!({ "type": "rawKeyDown", "commands": [command] }).to_string();
    devtools(page, "Input.dispatchKeyEvent", &params, Box::new(|_| {}));
    true
}

/// Saves the page: its HTML alone, or as one MHTML file (DevTools' `Page.captureSnapshot`) for the complete page.
pub fn save_page(page: PageId, path: &str, format: i32) -> bool {
    let path = path.to_owned();
    if format == 2 {
        evaluate(
            page,
            "document.documentElement.outerHTML",
            Box::new(move |html| {
                if let Some(html) = html {
                    let _ = std::fs::write(&path, html);
                }
            }),
        );
        return true;
    }
    devtools(
        page,
        "Page.captureSnapshot",
        "{\"format\":\"mhtml\"}",
        Box::new(move |answer| {
            let data = answer
                .and_then(|answer| serde_json::from_str::<serde_json::Value>(&answer).ok())
                .and_then(|answer| answer["data"].as_str().map(str::to_owned));
            if let Some(data) = data {
                let _ = std::fs::write(&path, data);
            }
        }),
    );
    true
}

/// WebView2 has no content rules: the blocker filters its requests ([`set_request_filter`]).
pub fn set_content_rules(_: &str, _: &str, _: Option<&str>) {}

pub fn has_content_rules(_: &str, done: Callback<bool>) {
    done(true);
}

/// Adds the cookies to every running page of the profile, and keeps them for its next page.
fn set_cookies(webview: &ICoreWebView2, cookies: &[serde_json::Value]) {
    // SAFETY: COM calls on a live web view's cookie manager.
    unsafe {
        let Ok(manager) = webview.cast::<ICoreWebView2_2>().and_then(|webview| webview.CookieManager()) else { return };
        for cookie in cookies {
            let text = |name: &str| cookie.get(name).and_then(|value| value.as_str()).unwrap_or_default().to_owned();
            let flag = |name: &str| cookie.get(name).and_then(serde_json::Value::as_bool).unwrap_or(false);
            let Ok(made) = manager.CreateCookie(
                &HSTRING::from(text("name")),
                &HSTRING::from(text("value")),
                &HSTRING::from(text("domain")),
                &HSTRING::from(if text("path").is_empty() { "/".to_owned() } else { text("path") }),
            ) else {
                continue;
            };
            if !flag("session")
                && let Some(expires) =
                    cookie.get("expires").and_then(serde_json::Value::as_f64).filter(|expires| *expires > 0.)
            {
                let _ = made.SetExpires(expires);
            }
            let _ = made.SetIsSecure(flag("secure"));
            let _ = made.SetIsHttpOnly(flag("httpOnly"));
            let same_site = match cookie.get("sameSite").and_then(|value| value.as_str()) {
                Some("Strict") => COREWEBVIEW2_COOKIE_SAME_SITE_KIND_STRICT,
                Some("Lax") => COREWEBVIEW2_COOKIE_SAME_SITE_KIND_LAX,
                _ => COREWEBVIEW2_COOKIE_SAME_SITE_KIND_NONE,
            };
            let _ = made.SetSameSite(same_site);
            let _ = manager.AddOrUpdateCookie(&made);
        }
    }
}

/// The profile is reached only through a regular WebView2 controller with exactly this name.
pub fn clear_site_data(profile_key: &str, done: Callback<bool>) {
    let name = profile_name(Some(profile_key));
    let webview = with_state(|state| {
        state.pages.values().filter(|page| !page.private && page.profile == name).find_map(|page| page.webview.clone())
    });
    let key = name.clone();
    let done: Callback<bool> = Box::new(move |ok| {
        if ok {
            with_state(|state| state.cookies.remove(&key));
        }
        done(ok);
    });
    if let Some(webview) = webview {
        return clear_regular_store(&webview, done);
    }
    // No page is open. A controller on the hidden parking window never navigates or
    // joins the shell's page list. Never use a legacy controller or retry with Default.
    let parking = PARKING.with(Cell::get);
    let Some(folder) = crate::data_directory().and_then(|root| user_data_folder(&root).ok()) else {
        done(false);
        return;
    };
    if parking.0.is_null() {
        done(false);
        return;
    }
    let generation = with_state(|state| state.generation);
    request_environment(
        &folder,
        Box::new(move |environment| {
            let Some(environment) = environment else {
                done(false);
                return;
            };
            let completion = Rc::new(Cell::new(Some(done)));
            let callback = completion.clone();
            let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |result, controller| {
                let Some(done) = callback.take() else { return Ok(()) };
                let Some(controller) = controller else {
                    done(false);
                    return Ok(());
                };
                // SAFETY: this temporary controller and its view are both owned by this UI thread.
                unsafe {
                    let webview = controller
                        .CoreWebView2()
                        .ok()
                        .filter(|_| result.is_ok() && with_state(|state| state.generation == generation));
                    if let Some(webview) = webview {
                        clear_regular_store(
                            &webview,
                            Box::new(move |ok| {
                                let _ = controller.Close();
                                done(ok);
                            }),
                        );
                    } else {
                        let _ = controller.Close();
                        done(false);
                    }
                }
                Ok(())
            }));
            // SAFETY: the parking window is the hidden host owned by WebView2's message loop.
            let made = unsafe {
                environment.cast::<ICoreWebView2Environment10>().and_then(|environment| {
                    let options = environment.CreateCoreWebView2ControllerOptions()?;
                    options.SetProfileName(&HSTRING::from(name.as_str()))?;
                    options.SetIsInPrivateModeEnabled(false)?;
                    environment.CreateCoreWebView2ControllerWithOptions(parking, &options, &handler)
                })
            };
            if made.is_err()
                && let Some(done) = completion.take()
            {
                done(false);
            }
        }),
    );
}

fn clear_regular_store(webview: &ICoreWebView2, done: Callback<bool>) {
    // SAFETY: the web view and the profile belong to this UI thread.
    unsafe {
        let Ok(profile) = webview
            .cast::<ICoreWebView2_13>()
            .and_then(|view| view.Profile())
            .and_then(|profile| profile.cast::<ICoreWebView2Profile2>())
        else {
            done(false);
            return;
        };
        let completion = Rc::new(Cell::new(Some(done)));
        let callback = completion.clone();
        let handler = ClearBrowsingDataCompletedHandler::create(Box::new(move |result| {
            if let Some(done) = callback.take() {
                done(result.is_ok());
            }
            Ok(())
        }));
        let kinds = COREWEBVIEW2_BROWSING_DATA_KINDS_ALL_SITE | COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE;
        if profile.ClearBrowsingData(kinds, &handler).is_err()
            && let Some(done) = completion.take()
        {
            done(false);
        }
    }
}

/// Cookies for a profile's pages: into its running pages now, and into its next page before that page loads.
pub fn add_cookies(profile_key: Option<&str>, ephemeral: bool, cookies_json: &str, done: Box<dyn FnOnce()>) {
    let cookies: Vec<serde_json::Value> = serde_json::from_str(cookies_json).unwrap_or_default();
    let profile = profile_name(profile_key);
    let running: Vec<ICoreWebView2> = with_state(|state| {
        state
            .pages
            .values()
            .filter(|page| page.profile == profile && page.private == ephemeral)
            .filter_map(|page| page.webview.clone())
            .collect()
    });
    match running.first() {
        Some(webview) => set_cookies(webview, &cookies),
        None if !ephemeral => {
            with_state(|state| state.cookies.entry(profile).or_default().extend(cookies));
        }
        None => {}
    }
    done();
}
