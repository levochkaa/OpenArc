//! Linux: WebKitGTK through `shim/openarc_webview_gtk.c`, which loads it with `dlopen`.

use std::{
    cell::RefCell,
    collections::HashMap,
    ffi::{CStr, CString, c_char, c_int, c_void},
};

use crate::{PageEvent, PageId, emit, scripts};

type AddText = extern "C" fn(*mut c_void, *const c_char);
type Done = extern "C" fn(*mut c_void, *const c_char);
type DoneBytes = extern "C" fn(*mut c_void, *const u8, usize);
type CookieFound =
    extern "C" fn(*mut c_void, *const c_char, *const c_char, *const c_char, *const c_char, f64, bool, bool, c_int);

#[repr(C)]
struct Callbacks {
    context: *mut c_void,
    page_created: extern "C" fn(*mut c_void, PageId),
    address_changed: extern "C" fn(*mut c_void, PageId, *const c_char),
    security_changed: extern "C" fn(*mut c_void, PageId, *const c_char, *const c_char, bool, bool, bool, bool),
    title_changed: extern "C" fn(*mut c_void, PageId, *const c_char),
    loading_changed: extern "C" fn(*mut c_void, PageId, bool, bool, bool),
    open_requested: extern "C" fn(*mut c_void, PageId, *const c_char, bool),
    page_closed: extern "C" fn(*mut c_void, PageId),
    page_focused: extern "C" fn(*mut c_void, PageId),
    page_opened: extern "C" fn(*mut c_void, PageId, PageId, *const c_char, bool),
    find_result: extern "C" fn(*mut c_void, PageId, i64, i64),
    status_changed: extern "C" fn(*mut c_void, PageId, *const c_char),
    permission_requested: extern "C" fn(*mut c_void, PageId, u64, *const c_char, *const c_char),
    permission_withdrawn: extern "C" fn(*mut c_void, PageId, u64),
    #[allow(clippy::type_complexity)]
    download_updated: extern "C" fn(
        *mut c_void,
        PageId,
        u32,
        *const c_char,
        *const c_char,
        *const c_char,
        i64,
        i64,
        i64,
        c_int,
        *const c_char,
    ),
    navigation_started: extern "C" fn(*mut c_void, PageId, *const c_char),
    script_message: extern "C" fn(*mut c_void, PageId, *const c_char),
    internal_page: extern "C" fn(*mut c_void, *const c_char, AddText, *mut c_void) -> c_int,
    app_link: extern "C" fn(PageId, *const c_char) -> bool,
    load_finished: extern "C" fn(*mut c_void, PageId),
    reserved_key: extern "C" fn(*mut c_void, PageId, c_int, u32, bool) -> c_int,
    download_folder: extern "C" fn(*mut c_void, PageId, AddText, *mut c_void, *mut c_void),
    download_path: extern "C" fn(*mut c_void, *const c_char, *const c_char, AddText, *mut c_void),
    frame_navigation: extern "C" fn(*mut c_void, PageId, *const c_char),
    picture_in_picture_changed: extern "C" fn(*mut c_void, PageId, bool),
    source_page: extern "C" fn(*mut c_void, *const c_char, *const c_char, AddText, *mut c_void),
    dialog_requested: extern "C" fn(*mut c_void, PageId, u64, c_int, *const c_char, *const c_char, *const c_char),
    dialog_closed: extern "C" fn(*mut c_void, PageId, u64),
    #[allow(clippy::type_complexity)]
    context_menu: extern "C" fn(
        *mut c_void,
        PageId,
        c_int,
        c_int,
        *const c_char,
        *const c_char,
        *const c_char,
        *const c_char,
        bool,
        bool,
    ),
}

unsafe extern "C" {
    fn oa_wv_available() -> bool;
    fn oa_wv_loop_fd() -> c_int;
    fn oa_wv_pump();
    fn oa_wv_run_on_main(function: extern "C" fn(*mut c_void), context: *mut c_void);
    fn oa_wv_set_callbacks(callbacks: *const Callbacks);
    fn oa_wv_set_data_folder(folder: *const c_char);
    fn oa_wv_page_create(holder: u64, url: *const c_char, hidden: bool, folder: *const c_char) -> PageId;
    fn oa_wv_page_attach(page: PageId, holder: u64) -> bool;
    fn oa_wv_page_load(page: PageId, url: *const c_char);
    fn oa_wv_page_command(page: PageId, command: c_int);
    fn oa_wv_page_set_hidden(page: PageId, hidden: bool);
    fn oa_wv_page_set_focus(page: PageId, focus: bool);
    fn oa_wv_set_clipboard_sink(sink: extern "C" fn(*const c_char));
    fn oa_wv_page_set_device_scale(page: PageId, scale: f32);
    fn oa_wv_page_frame(page: PageId, width: *mut c_int, height: *mut c_int) -> *const u8;
    fn oa_wv_page_input(
        page: PageId,
        kind: c_int,
        x: f32,
        y: f32,
        dx: f32,
        dy: f32,
        button: c_int,
        clicks: c_int,
        modifiers: c_int,
        key_code: c_int,
        text: *const c_char,
    );
    fn oa_wv_page_set_bounds(page: PageId, x: c_int, y: c_int, width: c_int, height: c_int);
    fn oa_wv_page_close(page: PageId);
    fn oa_wv_page_set_scripts(
        page: PageId,
        url: *const c_char,
        sources: *const *const c_char,
        main_only: *const bool,
        count: usize,
    );
    fn oa_wv_page_set_filters(page: PageId, names: *const *const c_char, count: usize);
    fn oa_wv_page_add_frame_scripts(page: PageId, sources: *const *const c_char, count: usize);
    fn oa_wv_set_content_rules(name: *const c_char, identifier: *const c_char, json: *const c_char);
    fn oa_wv_clear_site_data(folder: *const c_char, done: extern "C" fn(*mut c_void, bool), context: *mut c_void);
    fn oa_wv_has_content_rules(identifier: *const c_char, done: extern "C" fn(*mut c_void, bool), context: *mut c_void);
    fn oa_wv_page_find(page: PageId, text: *const c_char, forward: bool);
    fn oa_wv_page_stop_finding(page: PageId);
    fn oa_wv_page_zoom(page: PageId) -> f64;
    fn oa_wv_page_set_zoom(page: PageId, zoom: f64);
    fn oa_wv_page_set_muted(page: PageId, muted: bool);
    fn oa_wv_page_set_pip(page: PageId, active: bool);
    fn oa_wv_page_print(page: PageId);
    fn oa_wv_page_show_devtools(page: PageId);
    fn oa_wv_page_editing_command(page: PageId, command: *const c_char) -> bool;
    fn oa_wv_page_evaluate(page: PageId, script: *const c_char, done: Done, context: *mut c_void);
    fn oa_wv_page_evaluate_awaited(page: PageId, expression: *const c_char, done: Done, context: *mut c_void);
    fn oa_wv_page_snapshot(page: PageId, pixel_width: f64, fraction: *const f64, done: DoneBytes, context: *mut c_void);
    fn oa_wv_page_history(
        page: PageId,
        add: extern "C" fn(*mut c_void, *const c_char, *const c_char),
        list: *mut c_void,
    ) -> c_int;
    fn oa_wv_page_go_to_history(page: PageId, offset: c_int) -> bool;
    fn oa_wv_page_certificates(page: PageId, add: DoneBytes, list: *mut c_void);
    fn oa_wv_page_save(page: PageId, path: *const c_char, format: c_int) -> bool;
    fn oa_wv_permission_answer(prompt: u64, answer: c_int);
    fn oa_wv_download_cancel(id: u32);
    fn oa_wv_cookies_begin(done: extern "C" fn(*mut c_void), context: *mut c_void) -> *mut c_void;
    #[allow(clippy::too_many_arguments)]
    fn oa_wv_cookie_add(
        batch: *mut c_void,
        folder: *const c_char,
        name: *const c_char,
        value: *const c_char,
        domain: *const c_char,
        path: *const c_char,
        expires: f64,
        secure: bool,
        http_only: bool,
        same_site: c_int,
    );
    fn oa_wv_cookies_end(batch: *mut c_void);
    fn oa_wv_dialog_answer(dialog: u64, accepted: bool, text: *const c_char);
    fn oa_wv_context_action(page: PageId, command: *const c_char) -> bool;
    fn oa_wv_page_download(page: PageId, url: *const c_char);
    fn oa_wv_page_cookies(
        page: PageId,
        url: *const c_char,
        found: CookieFound,
        done: extern "C" fn(*mut c_void),
        context: *mut c_void,
    );
}

thread_local! {
    static STARTED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The data folder of each page's profile, `None` for private pages.
    static FOLDERS: RefCell<HashMap<PageId, Option<String>>> = RefCell::default();
    /// Each page's main frame's address as its last navigation started.
    static MAIN_URLS: RefCell<HashMap<PageId, String>> = RefCell::default();
}

fn text(value: *const c_char) -> String {
    if value.is_null() {
        return String::new();
    }
    // SAFETY: the layer passes NUL-terminated UTF-8 that lives for the call.
    unsafe { CStr::from_ptr(value) }.to_string_lossy().into_owned()
}

fn c_string(value: &str) -> CString {
    CString::new(value.replace('\0', "")).unwrap_or_default()
}

fn add(add: AddText, list: *mut c_void, value: &str) {
    add(list, c_string(value).as_ptr());
}

extern "C" fn page_created(_: *mut c_void, page: PageId) {
    emit(PageEvent::Created(page));
}
extern "C" fn address_changed(_: *mut c_void, page: PageId, url: *const c_char) {
    emit(PageEvent::AddressChanged(page, text(url)));
}
extern "C" fn security_changed(
    _: *mut c_void,
    page: PageId,
    url: *const c_char,
    resource: *const c_char,
    certificate: bool,
    errors: bool,
    ran_insecure: bool,
    displayed_insecure: bool,
) {
    let url = text(url);
    let level =
        crate::security::gtk_level(&url, &text(resource), certificate, errors, ran_insecure, displayed_insecure);
    emit(crate::security::event(page, &url, level));
}
extern "C" fn title_changed(_: *mut c_void, page: PageId, title: *const c_char) {
    emit(PageEvent::TitleChanged(page, text(title)));
}
extern "C" fn loading_changed(_: *mut c_void, page: PageId, loading: bool, can_go_back: bool, can_go_forward: bool) {
    emit(PageEvent::LoadingChanged { page, loading, can_go_back, can_go_forward });
}
extern "C" fn open_requested(_: *mut c_void, opener: PageId, url: *const c_char, foreground: bool) {
    emit(PageEvent::OpenRequested { opener, url: text(url), foreground });
}
extern "C" fn page_closed(_: *mut c_void, page: PageId) {
    FOLDERS.with(|folders| folders.borrow_mut().remove(&page));
    emit(PageEvent::Closed(page));
}
extern "C" fn page_focused(_: *mut c_void, page: PageId) {
    emit(PageEvent::Focused(page));
}
extern "C" fn page_opened(_: *mut c_void, opener: PageId, page: PageId, url: *const c_char, foreground: bool) {
    let folder = FOLDERS.with(|folders| folders.borrow().get(&opener).cloned().flatten());
    FOLDERS.with(|folders| folders.borrow_mut().insert(page, folder));
    emit(PageEvent::Opened { opener, page, url: text(url), foreground });
}
extern "C" fn find_result(_: *mut c_void, page: PageId, matches: i64, active: i64) {
    emit(PageEvent::FindResult { page, matches, active });
}
extern "C" fn status_changed(_: *mut c_void, page: PageId, url: *const c_char) {
    emit(PageEvent::StatusChanged(page, text(url)));
}
extern "C" fn permission_requested(
    _: *mut c_void,
    page: PageId,
    prompt: u64,
    origin: *const c_char,
    kinds: *const c_char,
) {
    let kinds = text(kinds).split(',').filter(|kind| !kind.is_empty()).map(str::to_owned).collect();
    let profile = FOLDERS.with(|folders| folders.borrow().get(&page).cloned().flatten());
    if let Some(allowed) = crate::permissions::ask(page, prompt, profile.as_deref(), &text(origin), kinds) {
        // SAFETY: a prompt the layer just made.
        unsafe { oa_wv_permission_answer(prompt, c_int::from(allowed)) };
    }
}
extern "C" fn permission_withdrawn(_: *mut c_void, page: PageId, prompt: u64) {
    crate::permissions::withdraw(page, prompt);
}
#[allow(clippy::too_many_arguments)]
extern "C" fn download_updated(
    _: *mut c_void,
    page: PageId,
    id: u32,
    file_name: *const c_char,
    url: *const c_char,
    path: *const c_char,
    received_bytes: i64,
    total_bytes: i64,
    bytes_per_second: i64,
    state: c_int,
    profile_path: *const c_char,
) {
    emit(PageEvent::DownloadUpdated(crate::Download {
        page,
        profile_path: (!profile_path.is_null()).then(|| text(profile_path)),
        id,
        file_name: text(file_name),
        url: text(url),
        path: text(path),
        received_bytes,
        total_bytes,
        bytes_per_second,
        state,
    }));
}

/// The page's main frame starts loading `url`: its scripts (the media observer, the site's Boost and the
/// userscripts) and the blocker's lists for that address.
extern "C" fn navigation_started(_: *mut c_void, page: PageId, url: *const c_char) {
    let url = text(url);
    MAIN_URLS.with(|urls| urls.borrow_mut().insert(page, url.clone()));
    let mut sources = vec![(scripts::media_observer(), false)];
    if !url.is_empty() {
        sources.extend(crate::document_scripts(page, &url, &url, true).into_iter().map(|script| (script, true)));
    }
    let owned: Vec<CString> = sources.iter().map(|(source, _)| c_string(source)).collect();
    let pointers: Vec<*const c_char> = owned.iter().map(|source| source.as_ptr()).collect();
    let main_only: Vec<bool> = sources.iter().map(|(_, main)| *main).collect();
    let address = c_string(&url);
    // SAFETY: the string and the arrays live through the call, which copies them.
    unsafe { oa_wv_page_set_scripts(page, address.as_ptr(), pointers.as_ptr(), main_only.as_ptr(), pointers.len()) };
    let names: Vec<CString> = if url.is_empty() {
        Vec::new()
    } else {
        crate::content_rule_lists(page, &url).iter().map(|name| c_string(name)).collect()
    };
    let pointers: Vec<*const c_char> = names.iter().map(|name| name.as_ptr()).collect();
    // SAFETY: as above.
    unsafe { oa_wv_page_set_filters(page, pointers.as_ptr(), pointers.len()) };
}

/// A navigation in the page to `url` (its main frame's or a child frame's): the scripts for frames at that address,
/// guarded to a child frame there, as the Mac's WebKit pages add them (`addScriptsForFrameURLString`).
extern "C" fn frame_navigation(_: *mut c_void, page: PageId, url: *const c_char) {
    let url = text(url);
    let page_url = MAIN_URLS.with(|urls| urls.borrow().get(&page).cloned()).unwrap_or_default();
    let sources: Vec<CString> = crate::document_scripts(page, &url, &page_url, false)
        .into_iter()
        .map(|source| {
            c_string(&format!(
                "if (window.top !== window && location.href === {}) {{\n{source}\n}}",
                scripts::serde_json_string(&url)
            ))
        })
        .collect();
    if sources.is_empty() {
        return;
    }
    let pointers: Vec<*const c_char> = sources.iter().map(|source| source.as_ptr()).collect();
    // SAFETY: the array lives through the call, which copies it.
    unsafe { oa_wv_page_add_frame_scripts(page, pointers.as_ptr(), pointers.len()) };
}

extern "C" fn picture_in_picture_changed(_: *mut c_void, page: PageId, active: bool) {
    emit(PageEvent::PictureInPictureChanged { page, active });
}

/// WebKitGTK has no Picture in Picture: the page itself shows in a small window, its video alone filling it.
pub fn set_picture_in_picture(page: PageId, active: bool) {
    // SAFETY: plain values.
    unsafe { oa_wv_page_set_pip(page, active) }
}

extern "C" fn script_message(_: *mut c_void, page: PageId, json: *const c_char) {
    crate::script_message(page, &text(json), print);
}

extern "C" fn app_link(page: PageId, url: *const c_char) -> bool {
    crate::take_app_link(page, &text(url))
}

extern "C" fn internal_page(_: *mut c_void, url: *const c_char, add_text: AddText, list: *mut c_void) -> c_int {
    match crate::internal_page(&text(url)) {
        Some(crate::InternalPage::Html(status, html)) => {
            add(add_text, list, &html);
            c_int::from(status)
        }
        Some(crate::InternalPage::Taken) => 0,
        None => 404,
    }
}

extern "C" fn load_finished(_: *mut c_void, page: PageId) {
    evaluate(
        page,
        scripts::FAVICON,
        Box::new(move |url| {
            if let Some(url) = url.filter(|url| !url.is_empty()) {
                emit(PageEvent::FaviconChanged(page, url));
            }
        }),
    );
}

extern "C" fn reserved_key(_: *mut c_void, page: PageId, code: c_int, modifiers: u32, after: bool) -> c_int {
    let flags = if after { modifiers | crate::KEY_UNHANDLED } else { modifiers };
    match crate::reserved_key(code, flags) {
        Some(id) => {
            emit(PageEvent::ReservedKey(page, id));
            0
        }
        None => -1,
    }
}

extern "C" fn download_folder(_: *mut c_void, page: PageId, add_text: AddText, list: *mut c_void, owner: *mut c_void) {
    if let Some((folder, profile)) = crate::downloads::source(page)
        && let Some(path) = folder.to_str()
    {
        add(add_text, list, path);
        if let Some(profile) = profile {
            add(add_text, owner, &profile);
        }
    }
}

extern "C" fn download_path(
    _: *mut c_void,
    folder: *const c_char,
    suggested: *const c_char,
    add_text: AddText,
    list: *mut c_void,
) {
    let path = crate::unique_download_path(std::path::Path::new(&text(folder)), &text(suggested));
    add(add_text, list, &path.to_string_lossy());
}

extern "C" fn source_page(
    _: *mut c_void,
    address: *const c_char,
    source: *const c_char,
    add_text: AddText,
    list: *mut c_void,
) {
    add(add_text, list, &scripts::source_page(&text(address), &text(source)));
}

/// WebKitGTK 4.1's library in the loader's folders, without loading it.
pub fn installed() -> bool {
    const LIBRARY: &str = "libwebkit2gtk-4.1.so.0";
    let mut folders: Vec<std::path::PathBuf> =
        std::env::var_os("LD_LIBRARY_PATH").map(|paths| std::env::split_paths(&paths).collect()).unwrap_or_default();
    folders.extend(
        ["/usr/lib/x86_64-linux-gnu", "/usr/lib/aarch64-linux-gnu", "/usr/lib64", "/usr/lib", "/lib/x86_64-linux-gnu"]
            .map(std::path::PathBuf::from),
    );
    folders.iter().any(|folder| folder.join(LIBRARY).exists())
}

extern "C" fn dialog_requested(
    _: *mut c_void,
    page: PageId,
    dialog: u64,
    kind: c_int,
    message: *const c_char,
    default_text: *const c_char,
    origin: *const c_char,
) {
    emit(PageEvent::DialogRequested {
        page,
        dialog,
        kind: kind as u8,
        message: text(message),
        default_text: text(default_text),
        origin: text(origin),
    });
}

extern "C" fn dialog_closed(_: *mut c_void, page: PageId, dialog: u64) {
    emit(PageEvent::DialogClosed { page, dialog });
}

/// What the menu was asked over; the selection's text comes from the page first.
#[allow(clippy::too_many_arguments)]
extern "C" fn context_menu(
    _: *mut c_void,
    page: PageId,
    x: c_int,
    y: c_int,
    link: *const c_char,
    link_label: *const c_char,
    image: *const c_char,
    media: *const c_char,
    editable: bool,
    selection: bool,
) {
    let (link, link_label, image, media) = (text(link), text(link_label), text(image), text(media));
    let (source, media_type) = if !image.is_empty() {
        (image, "image")
    } else if !media.is_empty() {
        (media, "video")
    } else {
        (String::new(), "none")
    };
    let script = "JSON.stringify([String(getSelection()), location.href])";
    evaluate(
        page,
        script,
        Box::new(move |answer| {
            let [selected, page_url]: [String; 2] =
                answer.and_then(|answer| serde_json::from_str(&answer).ok()).unwrap_or_default();
            let selected = if selection { selected } else { String::new() };
            let json = crate::context_menu_json(
                (x, y),
                &link,
                &link_label,
                &source,
                media_type,
                &selected,
                editable,
                &page_url,
            );
            emit(PageEvent::ContextMenu(page, json));
        }),
    );
}

pub fn answer_dialog(dialog: u64, accepted: bool, answer: Option<&str>) {
    let answer = answer.map(c_string);
    // SAFETY: the string lives through the call.
    unsafe { oa_wv_dialog_answer(dialog, accepted, answer.as_ref().map_or(std::ptr::null(), |answer| answer.as_ptr())) }
}

/// The shell's menu commands: editing through WebKit's commands, the rest through the menu WebKit made for the
/// point (its stock actions), downloads through the download pipeline.
pub fn context_command(page: PageId, command: &str, argument: &str) {
    let menu_action = |name: &str| {
        let name = c_string(name);
        // SAFETY: the string lives through the call.
        unsafe { oa_wv_context_action(page, name.as_ptr()) }
    };
    match command {
        "save_image" | "save_link" if !argument.is_empty() => {
            let url = c_string(argument);
            // SAFETY: the string lives through the call.
            unsafe { oa_wv_page_download(page, url.as_ptr()) }
        }
        "copy_image" => _ = menu_action("copy_image"),
        "inspect" | "devtools" => {
            if !menu_action("inspect") {
                show_devtools(page, None);
            }
        }
        "undo" => _ = send_action(page, "undo:"),
        "redo" => _ = send_action(page, "redo:"),
        "cut" => _ = send_action(page, "cut:"),
        "copy" => _ = send_action(page, "copy:"),
        "paste" => _ = send_action(page, "paste:"),
        "paste_plain" => _ = send_action(page, "pasteAsPlainText:"),
        "delete" => _ = send_action(page, "delete:"),
        "select_all" => _ = send_action(page, "selectAll:"),
        _ => {}
    }
}

pub fn available() -> bool {
    // SAFETY: loads the libraries once; no arguments.
    unsafe { oa_wv_available() }
}

/// Connects the layer to the crate's sink, once.
fn start() -> bool {
    if STARTED.with(std::cell::Cell::get) {
        return true;
    }
    if !available() {
        return false;
    }
    let callbacks = Callbacks {
        context: std::ptr::null_mut(),
        page_created,
        address_changed,
        security_changed,
        title_changed,
        loading_changed,
        open_requested,
        page_closed,
        page_focused,
        page_opened,
        find_result,
        status_changed,
        permission_requested,
        permission_withdrawn,
        download_updated,
        navigation_started,
        script_message,
        internal_page,
        app_link,
        load_finished,
        reserved_key,
        download_folder,
        download_path,
        picture_in_picture_changed,
        frame_navigation,
        source_page,
        dialog_requested,
        dialog_closed,
        context_menu,
    };
    if let Some(folder) = crate::data_directory() {
        let folder = c_string(&folder.join("WebKitGTK").to_string_lossy());
        // SAFETY: a NUL-terminated string the call copies.
        unsafe { oa_wv_set_data_folder(folder.as_ptr()) };
    }
    // SAFETY: the layer copies the table.
    unsafe { oa_wv_set_callbacks(&callbacks) };
    STARTED.with(|started| started.set(true));
    true
}

pub fn loop_descriptor() -> Option<i32> {
    if !start() {
        return None;
    }
    // SAFETY: no arguments; starts the poll thread once.
    let descriptor = unsafe { oa_wv_loop_fd() };
    (descriptor >= 0).then_some(descriptor)
}

pub fn pump() {
    // SAFETY: on the main thread, which owns GLib's context.
    unsafe { oa_wv_pump() }
}

pub fn run_on_main(work: Box<dyn FnOnce() + Send>) {
    extern "C" fn run(context: *mut c_void) {
        // SAFETY: the box `run_on_main` leaked, handed back once.
        let work = unsafe { Box::from_raw(context.cast::<Box<dyn FnOnce() + Send>>()) };
        work();
    }
    let work: Box<Box<dyn FnOnce() + Send>> = Box::new(work);
    // SAFETY: the box comes back once through `run`; GLib's idle sources may be added from any thread.
    unsafe { oa_wv_run_on_main(run, Box::into_raw(work).cast()) }
}

/// The folder WebKitGTK keeps a profile's data in: a folder of its own per Chromium profile folder `key`, apart from
/// Chromium's data.
fn profile_folder(key: Option<&str>) -> Option<String> {
    let root = crate::data_directory()?.join("WebKitGTK").join("Profiles");
    let name = key.map_or_else(|| "Default".to_owned(), |key| format!("{:016x}", crate::digest(key)));
    Some(root.join(name).to_string_lossy().into_owned())
}

/// # Safety
///
/// `parent` is a live X11 window id, or null on Wayland.
pub unsafe fn create_page(
    parent: *mut c_void,
    url: &str,
    hidden: bool,
    profile_key: Option<&str>,
    ephemeral: bool,
) -> Option<PageId> {
    if !start() {
        return None;
    }
    let folder = if ephemeral { None } else { Some(profile_folder(profile_key)?) };
    let (url, folder_text) = (c_string(url), c_string(folder.as_deref().unwrap_or_default()));
    // SAFETY: a window id and strings that live through the call.
    let page = unsafe { oa_wv_page_create(parent as usize as u64, url.as_ptr(), hidden, folder_text.as_ptr()) };
    if page == 0 {
        return None;
    }
    FOLDERS.with(|folders| folders.borrow_mut().insert(page, folder));
    Some(page)
}

/// # Safety
///
/// `parent` is a live X11 window id, or null on Wayland.
pub unsafe fn attach_page(page: PageId, parent: *mut c_void) -> bool {
    // SAFETY: as above.
    unsafe { oa_wv_page_attach(page, parent as usize as u64) }
}

pub fn load(page: PageId, url: &str) {
    let url = c_string(url);
    // SAFETY: the string lives through the call.
    unsafe { oa_wv_page_load(page, url.as_ptr()) }
}

pub fn command(page: PageId, command: i32) {
    // SAFETY: plain values.
    unsafe { oa_wv_page_command(page, command) }
}

pub fn set_hidden(page: PageId, hidden: bool) {
    // SAFETY: plain values.
    unsafe { oa_wv_page_set_hidden(page, hidden) }
}

pub fn set_focus(page: PageId, focus: bool) {
    // SAFETY: plain values.
    unsafe { oa_wv_page_set_focus(page, focus) }
}

pub fn set_bounds(page: PageId, (x, y, width, height): (i32, i32, i32, i32)) {
    // SAFETY: plain values.
    unsafe { oa_wv_page_set_bounds(page, x, y, width, height) }
}

/// Report local WebKit copies to the GPUI window that owns the Wayland keyboard seat.
pub fn set_clipboard_sink(sink: fn(&str)) {
    thread_local! {
        static SINK: std::cell::Cell<Option<fn(&str)>> = const { std::cell::Cell::new(None) };
    }
    extern "C" fn copied(value: *const c_char) {
        if let Some(sink) = SINK.get() {
            sink(&text(value));
        }
    }
    SINK.set(Some(sink));
    // SAFETY: the callback is static and GTK invokes it on this UI thread.
    unsafe { oa_wv_set_clipboard_sink(copied) }
}

pub fn set_device_scale(page: PageId, scale: f32) {
    // SAFETY: plain values.
    unsafe { oa_wv_page_set_device_scale(page, scale) }
}

/// Take the latest repaint, in premultiplied BGRA. An unchanged page supplies no new frame.
pub fn page_frame(page: PageId) -> Option<(u32, u32, Vec<u8>)> {
    let (mut width, mut height) = (0, 0);
    // SAFETY: GTK writes the dimensions to these two live integers.
    let data = unsafe { oa_wv_page_frame(page, &mut width, &mut height) };
    if data.is_null() || width <= 0 || height <= 0 {
        return None;
    }
    let len = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
    if len > isize::MAX as usize {
        return None;
    }
    // SAFETY: the shim verifies a packed 32-bit Cairo surface. GTK retains its pixels until
    // the next GTK call on this thread, so copy them before invoking any callback.
    let bgra = unsafe { std::slice::from_raw_parts(data, len) }.to_vec();
    Some((width as u32, height as u32, bgra))
}

pub fn page_input(page: PageId, event: crate::PageInput<'_>) {
    let text = c_string(event.text);
    // SAFETY: the event is delivered synchronously and GTK copies its text.
    unsafe {
        oa_wv_page_input(
            page,
            event.kind,
            event.x,
            event.y,
            event.dx,
            event.dy,
            event.button,
            event.clicks,
            event.modifiers,
            event.key_code,
            text.as_ptr(),
        )
    }
}

pub fn close(page: PageId) {
    // SAFETY: plain values.
    unsafe { oa_wv_page_close(page) }
}

pub fn find(page: PageId, find_text: &str, forward: bool) {
    let find_text = c_string(find_text);
    // SAFETY: the string lives through the call.
    unsafe { oa_wv_page_find(page, find_text.as_ptr(), forward) }
}

pub fn stop_finding(page: PageId) {
    // SAFETY: plain values.
    unsafe { oa_wv_page_stop_finding(page) }
}

pub fn zoom(page: PageId) -> f64 {
    // SAFETY: plain values.
    unsafe { oa_wv_page_zoom(page) }
}

pub fn set_zoom(page: PageId, zoom: f64) {
    // SAFETY: plain values.
    unsafe { oa_wv_page_set_zoom(page, zoom) }
}

pub fn set_muted(page: PageId, muted: bool) {
    // SAFETY: plain values.
    unsafe { oa_wv_page_set_muted(page, muted) }
}

pub fn print(page: PageId) {
    // SAFETY: plain values.
    unsafe { oa_wv_page_print(page) }
}

pub fn show_devtools(page: PageId, _panel: Option<&str>) {
    // SAFETY: plain values.
    unsafe { oa_wv_page_show_devtools(page) }
}

/// AppKit's text actions as WebKitGTK's editing commands.
pub fn send_action(page: PageId, selector: &str) -> bool {
    let command = match selector {
        "copy:" => "Copy",
        "cut:" => "Cut",
        "paste:" => "Paste",
        "pasteAsPlainText:" => "PasteAsPlainText",
        "selectAll:" => "SelectAll",
        "undo:" => "Undo",
        "redo:" => "Redo",
        "delete:" => "Delete",
        _ => return false,
    };
    let command = c_string(command);
    // SAFETY: the string lives through the call.
    unsafe { oa_wv_page_editing_command(page, command.as_ptr()) }
}

pub fn save_page(page: PageId, path: &str, format: i32) -> bool {
    let path = c_string(path);
    // SAFETY: the string lives through the call.
    unsafe { oa_wv_page_save(page, path.as_ptr(), format) }
}

pub fn process_id(_page: PageId) -> Option<u32> {
    None
}

pub fn certificate_chain(page: PageId) -> Vec<Vec<u8>> {
    extern "C" fn collect(list: *mut c_void, data: *const u8, length: usize) {
        // SAFETY: `list` is the vector below; `data` holds `length` bytes for the call.
        unsafe { (*list.cast::<Vec<Vec<u8>>>()).push(std::slice::from_raw_parts(data, length).to_vec()) };
    }
    let mut chain: Vec<Vec<u8>> = Vec::new();
    // SAFETY: the vector outlives the call, which calls `collect` synchronously.
    unsafe { oa_wv_page_certificates(page, collect, (&mut chain as *mut Vec<Vec<u8>>).cast()) };
    chain
}

pub fn answer_permission(prompt: u64, allowed: Option<bool>) {
    // SAFETY: plain values.
    unsafe { oa_wv_permission_answer(prompt, allowed.map_or(-1, c_int::from)) }
}

pub fn cancel_download(id: u32) {
    // SAFETY: plain values.
    unsafe { oa_wv_download_cancel(id) }
}

type Callback<T> = Box<dyn FnOnce(T)>;

/// A script's raw answer: the value's JSON, or an exception's message after `\x01`, `None` without a page.
fn evaluate_raw(page: PageId, script: &str, awaited: bool, done: Callback<Option<String>>) {
    extern "C" fn finish(context: *mut c_void, value: *const c_char) {
        // SAFETY: the box leaked below, handed back once.
        let done = unsafe { Box::from_raw(context.cast::<Callback<Option<String>>>()) };
        done((!value.is_null()).then(|| text(value)));
    }
    let script = c_string(script);
    let done: Box<Callback<Option<String>>> = Box::new(done);
    let context = Box::into_raw(done).cast();
    // SAFETY: the string lives through the call; the box comes back once through `finish`.
    unsafe {
        if awaited {
            oa_wv_page_evaluate_awaited(page, script.as_ptr(), finish, context)
        } else {
            oa_wv_page_evaluate(page, script.as_ptr(), finish, context)
        }
    }
}

pub fn evaluate(page: PageId, script: &str, done: Callback<Option<String>>) {
    evaluate_raw(
        page,
        script,
        false,
        Box::new(move |raw| {
            done(raw.filter(|raw| !raw.starts_with('\u{1}')).and_then(|json| crate::value_text(&json)));
        }),
    );
}

fn snapshot(page: PageId, pixel_width: f64, fraction: Option<[f64; 4]>, done: Callback<Option<Vec<u8>>>) {
    extern "C" fn finish(context: *mut c_void, data: *const u8, length: usize) {
        // SAFETY: the box leaked below, handed back once.
        let done = unsafe { Box::from_raw(context.cast::<Callback<Option<Vec<u8>>>>()) };
        // SAFETY: `data` holds `length` bytes for the call.
        done((!data.is_null() && length > 0).then(|| unsafe { std::slice::from_raw_parts(data, length) }.to_vec()));
    }
    let done: Box<Callback<Option<Vec<u8>>>> = Box::new(done);
    let fraction_pointer = fraction.as_ref().map_or(std::ptr::null(), |fraction| fraction.as_ptr());
    // SAFETY: the fraction lives through the call, which copies it; the box comes back once through `finish`.
    unsafe { oa_wv_page_snapshot(page, pixel_width, fraction_pointer, finish, Box::into_raw(done).cast()) }
}

pub fn capture_preview(page: PageId, pixel_width: f64, done: Callback<Option<Vec<u8>>>) {
    snapshot(page, pixel_width, None, done);
}

pub fn capture_region(page: PageId, fraction: [f64; 4], done: Callback<Option<Vec<u8>>>) {
    snapshot(page, 0., Some(fraction), done);
}

pub fn set_content_rules(name: &str, identifier: &str, json: Option<&str>) {
    if !start() {
        return;
    }
    let (name, identifier) = (c_string(name), c_string(identifier));
    let json = json.map(c_string);
    // SAFETY: strings that live through the call, which copies them.
    unsafe {
        oa_wv_set_content_rules(
            name.as_ptr(),
            identifier.as_ptr(),
            json.as_ref().map_or(std::ptr::null(), |json| json.as_ptr()),
        )
    }
}

pub fn has_content_rules(identifier: &str, done: Callback<bool>) {
    extern "C" fn finish(context: *mut c_void, found: bool) {
        // SAFETY: the box leaked below, handed back once.
        let done = unsafe { Box::from_raw(context.cast::<Callback<bool>>()) };
        done(found);
    }
    if !start() {
        done(false);
        return;
    }
    let identifier = c_string(identifier);
    let done: Box<Callback<bool>> = Box::new(done);
    // SAFETY: the string lives through the call; the box comes back once through `finish`.
    unsafe { oa_wv_has_content_rules(identifier.as_ptr(), finish, Box::into_raw(done).cast()) }
}

/// WebKitGTK blocks with content rules; nothing filters requests one by one.
pub fn set_request_filter(_filter: crate::RequestFilter) {}

pub fn clear_site_data(profile_key: &str, done: Callback<bool>) {
    extern "C" fn finish(context: *mut c_void, ok: bool) {
        // SAFETY: the owned callback below returns once on the GTK thread.
        let done = unsafe { Box::from_raw(context.cast::<Callback<bool>>()) };
        done(ok);
    }
    let Some(folder) = profile_folder(Some(profile_key)).filter(|_| start()) else {
        done(false);
        return;
    };
    let folder = c_string(&folder);
    // SAFETY: the shim copies the folder synchronously and calls finish once.
    unsafe { oa_wv_clear_site_data(folder.as_ptr(), finish, Box::into_raw(Box::new(done)).cast()) }
}

pub fn add_cookies(profile_key: Option<&str>, ephemeral: bool, cookies_json: &str, done: Box<dyn FnOnce()>) {
    if !start() {
        done();
        return;
    }
    let folder = if ephemeral { None } else { profile_folder(profile_key) };
    if !ephemeral && folder.is_none() {
        done();
        return;
    }
    add_cookies_in_folder(folder, ephemeral, cookies_json, done);
}

/// The page's cookies, all of them (`url` `None`) or those `url` gets, as DevTools' `Network.Cookie`s.
fn page_cookies(page: PageId, url: Option<&str>, done: Callback<Vec<serde_json::Value>>) {
    struct Query {
        cookies: Vec<serde_json::Value>,
        done: Callback<Vec<serde_json::Value>>,
    }
    #[allow(clippy::too_many_arguments)]
    extern "C" fn found(
        context: *mut c_void,
        name: *const c_char,
        value: *const c_char,
        domain: *const c_char,
        path: *const c_char,
        expires: f64,
        secure: bool,
        http_only: bool,
        same_site: c_int,
    ) {
        // SAFETY: the query leaked below, alive until `finish`.
        let query = unsafe { &mut *context.cast::<Query>() };
        let mut cookie = serde_json::json!({
            "name": text(name),
            "value": text(value),
            "domain": text(domain),
            "path": text(path),
            "expires": expires,
            "size": text(name).len() + text(value).len(),
            "httpOnly": http_only,
            "secure": secure,
            "session": expires < 0.,
        });
        if same_site > 0 {
            cookie["sameSite"] = serde_json::Value::from(if same_site == 2 { "Strict" } else { "Lax" });
        }
        query.cookies.push(cookie);
    }
    extern "C" fn finish(context: *mut c_void) {
        // SAFETY: the box leaked below, handed back once.
        let query = unsafe { Box::from_raw(context.cast::<Query>()) };
        (query.done)(query.cookies);
    }
    let url = url.map(c_string);
    let query = Box::new(Query { cookies: Vec::new(), done });
    // SAFETY: the string lives through the call; the query comes back once through `finish`.
    unsafe {
        oa_wv_page_cookies(
            page,
            url.as_ref().map_or(std::ptr::null(), |url| url.as_ptr()),
            found,
            finish,
            Box::into_raw(query).cast(),
        )
    }
}

/// The page's back and forward list: its entries' addresses and titles, and the current one's index.
fn history(page: PageId) -> Option<(Vec<(String, String)>, usize)> {
    extern "C" fn collect(list: *mut c_void, url: *const c_char, title: *const c_char) {
        // SAFETY: `list` is the vector below, alive through the synchronous call.
        unsafe { (*list.cast::<Vec<(String, String)>>()).push((text(url), text(title))) };
    }
    let mut entries: Vec<(String, String)> = Vec::new();
    // SAFETY: the vector outlives the call, which calls `collect` synchronously.
    let current = unsafe { oa_wv_page_history(page, collect, (&mut entries as *mut Vec<(String, String)>).cast()) };
    (current >= 0).then_some((entries, current as usize))
}

/// The DevTools methods the shell and the agent CLI use, answered as Chromium answers them, as the Mac's WebKit layer
/// does (`oa_webkit_page_devtools`); others answer `None`.
pub fn devtools(page: PageId, method: &str, params: &str, done: Callback<Option<String>>) {
    let params: serde_json::Value = serde_json::from_str(params).unwrap_or(serde_json::Value::Null);
    let answer = move |value: Option<serde_json::Value>| done(value.map(|value| value.to_string()));
    match method {
        "Runtime.evaluate" => {
            let Some(expression) = params.get("expression").and_then(|value| value.as_str()) else {
                answer(None);
                return;
            };
            evaluate_raw(
                page,
                expression,
                true,
                Box::new(move |raw| {
                    answer(raw.map(|raw| match raw.strip_prefix('\u{1}') {
                        Some(message) => serde_json::json!({
                            "exceptionDetails": { "text": message, "exception": { "description": message } }
                        }),
                        None => crate::runtime_result(&raw),
                    }))
                }),
            );
        }
        "Page.captureScreenshot" => {
            let clip = params.get("clip").cloned();
            let capture = move |fraction: Option<[f64; 4]>, answer: Box<dyn FnOnce(Option<serde_json::Value>)>| {
                let done: Callback<Option<Vec<u8>>> = Box::new(move |png| {
                    answer(png.map(|png| serde_json::json!({ "data": crate::base64(&png) })));
                });
                match fraction {
                    Some(fraction) => snapshot(page, 0., Some(fraction), done),
                    None => snapshot(page, 0., None, done),
                }
            };
            let Some(clip) = clip else {
                capture(None, Box::new(answer));
                return;
            };
            // The clip in the document's CSS pixels, as a fraction of what shows.
            evaluate_raw(
                page,
                "[scrollX, scrollY, innerWidth, innerHeight]",
                false,
                Box::new(move |raw| {
                    let numbers: Vec<f64> = raw.and_then(|raw| serde_json::from_str(&raw).ok()).unwrap_or_default();
                    let [scroll_x, scroll_y, width, height] = numbers[..] else {
                        answer(None);
                        return;
                    };
                    let get = |name: &str| clip.get(name).and_then(serde_json::Value::as_f64).unwrap_or(0.);
                    let fraction = crate::clip_fraction(
                        [get("x") - scroll_x, get("y") - scroll_y, get("width"), get("height")],
                        (width, height),
                    );
                    match fraction {
                        Some(fraction) => capture(Some(fraction), Box::new(answer)),
                        None => answer(None),
                    }
                }),
            );
        }
        "Page.reload" => {
            command(
                page,
                if params.get("ignoreCache").and_then(serde_json::Value::as_bool) == Some(true) { 4 } else { 2 },
            );
            answer(Some(serde_json::json!({})));
        }
        "Page.getNavigationHistory" => {
            answer(history(page).map(|(entries, current)| crate::history_json(&entries, current)))
        }
        "Page.navigateToHistoryEntry" => {
            let Some((_, current)) = history(page) else {
                answer(None);
                return;
            };
            let entry = params.get("entryId").and_then(serde_json::Value::as_i64).unwrap_or(-1);
            // SAFETY: plain values.
            let went = unsafe { oa_wv_page_go_to_history(page, (entry - current as i64) as c_int) };
            answer(went.then(|| serde_json::json!({})));
        }
        "Page.getLayoutMetrics" => crate::layout_metrics(page, Box::new(answer)),
        "Network.getAllCookies" => {
            page_cookies(page, None, Box::new(move |cookies| answer(Some(serde_json::json!({ "cookies": cookies })))));
        }
        "Network.getCookies" => {
            let urls: Vec<String> = params
                .get("urls")
                .and_then(serde_json::Value::as_array)
                .map(|urls| urls.iter().filter_map(|url| url.as_str().map(str::to_owned)).collect())
                .unwrap_or_default();
            collect_cookies(
                page,
                urls,
                Vec::new(),
                Box::new(move |cookies| answer(Some(serde_json::json!({ "cookies": cookies })))),
            );
        }
        "Network.setCookies" => {
            let cookies = params.get("cookies").cloned().unwrap_or(serde_json::Value::Array(Vec::new()));
            let (key, ephemeral) = FOLDERS.with(|folders| match folders.borrow().get(&page) {
                Some(Some(folder)) => (Some(folder.clone()), false),
                Some(None) => (None, true),
                None => (None, false),
            });
            add_cookies_in_folder(
                key,
                ephemeral,
                &cookies.to_string(),
                Box::new(move || answer(Some(serde_json::json!({})))),
            );
        }
        "Input.insertText" | "Input.dispatchKeyEvent" | "Input.dispatchMouseEvent" => {
            crate::input_by_script(page, method, &params, Box::new(answer));
        }
        _ => answer(None),
    }
}

/// The cookies each of `urls` gets, one after another, without repeats.
fn collect_cookies(
    page: PageId,
    mut urls: Vec<String>,
    mut found: Vec<serde_json::Value>,
    done: Callback<Vec<serde_json::Value>>,
) {
    let Some(url) = urls.pop() else {
        done(found);
        return;
    };
    page_cookies(
        page,
        Some(&url),
        Box::new(move |cookies| {
            for cookie in cookies {
                if !found.contains(&cookie) {
                    found.push(cookie);
                }
            }
            collect_cookies(page, urls, found, done);
        }),
    );
}

/// [`add_cookies`] into a profile's data folder as the layer keeps it.
fn add_cookies_in_folder(folder: Option<String>, ephemeral: bool, cookies_json: &str, done: Box<dyn FnOnce()>) {
    extern "C" fn finish(context: *mut c_void) {
        // SAFETY: the box leaked below, handed back once.
        let done = unsafe { Box::from_raw(context.cast::<Box<dyn FnOnce()>>()) };
        done();
    }
    let folder = c_string(if ephemeral { "" } else { folder.as_deref().unwrap_or_default() });
    let cookies: Vec<serde_json::Value> = serde_json::from_str(cookies_json).unwrap_or_default();
    let done: Box<Box<dyn FnOnce()>> = Box::new(done);
    // SAFETY: as in `add_cookies`.
    let batch = unsafe { oa_wv_cookies_begin(finish, Box::into_raw(done).cast()) };
    for cookie in &cookies {
        let field = |name: &str| c_string(cookie.get(name).and_then(|value| value.as_str()).unwrap_or_default());
        let flag = |name: &str| cookie.get(name).and_then(serde_json::Value::as_bool).unwrap_or(false);
        let session = flag("session");
        let expires =
            if session { -1. } else { cookie.get("expires").and_then(serde_json::Value::as_f64).unwrap_or(-1.) };
        let same_site = match cookie.get("sameSite").and_then(|value| value.as_str()) {
            Some("Strict") => 2,
            Some("Lax") => 1,
            _ => 0,
        };
        let (name, value, domain, path) = (field("name"), field("value"), field("domain"), field("path"));
        // SAFETY: strings that live through the call.
        unsafe {
            oa_wv_cookie_add(
                batch,
                folder.as_ptr(),
                name.as_ptr(),
                value.as_ptr(),
                domain.as_ptr(),
                path.as_ptr(),
                expires,
                flag("secure"),
                flag("httpOnly"),
                same_site,
            )
        };
    }
    // SAFETY: the batch made above, ended once.
    unsafe { oa_wv_cookies_end(batch) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gtk_shortcuts_observe_page_priority_and_exact_modifiers_until_rebound() {
        let dispatch = |flags, after| reserved_key(std::ptr::null_mut(), 7, 0xbc, flags, after);
        crate::clear_reserved_keys();
        crate::reserve_key(0xbc, 2 | crate::KEY_UNHANDLED, 5);
        assert_eq!(dispatch(2, false), -1);
        assert_eq!(dispatch(2, true), 0);
        for flags in [0, 3, 6, 10] {
            assert_eq!(dispatch(flags, true), -1);
        }
        crate::clear_reserved_keys();
        assert_eq!(dispatch(2, true), -1);
        crate::reserve_key(0xbc, 2, 6);
        assert_eq!(dispatch(2, false), 0);
        assert_eq!(dispatch(2, true), -1);
        crate::clear_reserved_keys();
    }
}
