//! Windows and Linux: one shell per profile. A second `openarc` (a link another app opens, the desktop file's actions,
//! the taskbar's jump list) hands what it was asked for to the shell already running on the profile, over a Unix
//! socket in the profile's folder (Windows has them too, through `uds_windows`), and ends, as desktop browsers do.
//! Links on the first launch's command line open once its first window is up. macOS has Launch Services and the
//! Dock's menu for both.

// On the Mac the parts only `forward` and `listen` use stay unused; both do nothing there.
#![cfg_attr(target_os = "macos", allow(dead_code))]

/// What a launch asks the shell for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Request {
    /// A link or a file from the command line, through the link rules as other apps' links go.
    Open(String),
    NewWindow,
    NewIncognitoWindow,
    /// The command bar for a new tab in the front window, or a new window.
    NewTab,
    ShowSmallWindows,
    CloseSmallWindows,
}

impl Request {
    fn line(&self) -> String {
        match self {
            Request::Open(url) => format!("open {url}"),
            Request::NewWindow => "new-window".into(),
            Request::NewIncognitoWindow => "new-incognito-window".into(),
            Request::NewTab => "new-tab".into(),
            Request::ShowSmallWindows => "show-small-windows".into(),
            Request::CloseSmallWindows => "close-small-windows".into(),
        }
    }

    fn parse(line: &str) -> Option<Request> {
        match line.trim_end() {
            "new-window" => Some(Request::NewWindow),
            "new-incognito-window" => Some(Request::NewIncognitoWindow),
            "new-tab" => Some(Request::NewTab),
            "show-small-windows" => Some(Request::ShowSmallWindows),
            "close-small-windows" => Some(Request::CloseSmallWindows),
            line => line.strip_prefix("open ").filter(|url| !url.is_empty()).map(|url| Request::Open(url.into())),
        }
    }
}

/// The requests in a command line, the program first: links and files as given (a file as its `file://` address),
/// `--openarc-shell-open=` (how the Chrome engine's process receives them), `--new-window`, `--incognito`, and the
/// jump list's and desktop file's `--new-tab`, `--show-small-windows`, `--close-small-windows`.
pub(crate) fn requests(args: &[String], current_dir: Option<&std::path::Path>) -> Vec<Request> {
    args.iter().skip(1).filter_map(|arg| launch_request(arg, current_dir)).collect()
}

/// One-shot requests must not be replayed when an engine change relaunches the browser.
pub(crate) fn launch_request(arg: &str, current_dir: Option<&std::path::Path>) -> Option<Request> {
    match arg {
        "--new-window" => Some(Request::NewWindow),
        "--incognito" => Some(Request::NewIncognitoWindow),
        "--new-tab" => Some(Request::NewTab),
        "--show-small-windows" => Some(Request::ShowSmallWindows),
        "--close-small-windows" => Some(Request::CloseSmallWindows),
        _ if !arg.starts_with('-') && !arg.is_empty() => Some(Request::Open(address(arg, current_dir))),
        _ => {
            if let Some(task) = arg.strip_prefix("--openarc-shell-task=") {
                return Request::parse(task).filter(|request| !matches!(request, Request::Open(_)));
            }
            arg.strip_prefix("--openarc-shell-open=").map(|url| Request::Open(url.into()))
        }
    }
}

/// A command line's argument as an address: an existing file's `file://` address, else the argument as it is.
fn address(arg: &str, current_dir: Option<&std::path::Path>) -> String {
    if arg.contains("://") || arg.starts_with("about:") || arg.starts_with("openarc:") {
        return arg.into();
    }
    let path = std::path::Path::new(arg);
    let path = match current_dir {
        Some(dir) if path.is_relative() => dir.join(path),
        _ => path.to_path_buf(),
    };
    if path.exists() {
        return file_url(&path.canonicalize().unwrap_or(path).to_string_lossy());
    }
    arg.into()
}

/// The address of an absolute file path, whether opened at launch or dropped onto the sidebar.
pub(crate) fn file_url(path: &str) -> String {
    #[cfg(windows)]
    return windows_file_url(path);
    #[cfg(not(windows))]
    format!("file://{}", encode_path(path))
}

/// Windows canonical paths include a verbatim prefix. A UNC share supplies the URL's host.
#[cfg(any(windows, test))]
fn windows_file_url(path: &str) -> String {
    let path = path.replace('\\', "/");
    if let Some(share) = path.strip_prefix("//?/UNC/") {
        return format!("file://{}", encode_path(share));
    }
    let path = path.strip_prefix("//?/").unwrap_or(&path);
    if let Some(share) = path.strip_prefix("//") {
        return format!("file://{}", encode_path(share));
    }
    if let Some((drive, rest)) = path.split_once(':')
        && drive.len() == 1
        && drive.as_bytes()[0].is_ascii_alphabetic()
    {
        return format!("file:///{drive}:{}", encode_path(rest));
    }
    format!("file:///{}", encode_path(path))
}

/// A path's bytes that a `file://` address cannot carry as they are, percent-encoded.
fn encode_path(path: &str) -> String {
    let mut encoded = String::with_capacity(path.len());
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"/-_.~".contains(&byte) {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// The Chrome engine's process gets the shell's switches only: the links of a first launch go along as these.
pub(crate) fn chrome_switches(args: &[String]) -> Vec<String> {
    let current_dir = std::env::current_dir().ok();
    requests(args, current_dir.as_deref())
        .into_iter()
        .map(|request| match request {
            Request::Open(url) => format!("--openarc-shell-open={url}"),
            task => format!("--openarc-shell-task={}", task.line()),
        })
        .collect()
}

#[cfg(any(target_os = "linux", windows))]
fn socket_path() -> std::path::PathBuf {
    let suffix =
        crate::session::runtime_suffix(crate::launch::args()).map(|suffix| format!("-{suffix}")).unwrap_or_default();
    crate::launch::data_directory().join(format!("instance{suffix}.sock"))
}

/// Whether a shell already runs on the profile this launch names.
#[cfg(target_os = "linux")]
pub(crate) fn answers() -> bool {
    std::os::unix::net::UnixStream::connect(socket_path()).is_ok()
}

/// The switch of the launch that follows an update, as the updater writes it (its `RELAUNCH_SWITCH`; the Mac build
/// has no updater of this kind).
#[cfg(any(target_os = "linux", windows, test))]
const AFTER_UPDATE: &str = "--after-update";

/// What a launch hands to the shell already running on the profile: its requests, or a new window when it names
/// none. The launch that follows an update names none and asks for nothing: the person started the app again
/// before the updater did, and has their window.
#[cfg(any(target_os = "linux", windows, test))]
fn handed_over(args: &[String], current_dir: Option<&std::path::Path>) -> Vec<Request> {
    let mut requests = requests(args, current_dir);
    if requests.is_empty() && !args.iter().any(|arg| arg == AFTER_UPDATE) {
        requests.push(Request::NewWindow);
    }
    requests
}

/// Hands the launch's requests to the shell running on this profile, if one is: then the launch ends. A launch with
/// nothing to open asks for a new window.
pub fn forward(args: &[String]) -> bool {
    #[cfg(any(target_os = "linux", windows))]
    {
        use std::io::Write;
        #[cfg(target_os = "linux")]
        use std::os::unix::net::UnixStream;
        #[cfg(windows)]
        use uds_windows::UnixStream;
        let Ok(mut stream) = UnixStream::connect(socket_path()) else { return false };
        let current_dir = std::env::current_dir().ok();
        let requests = handed_over(args, current_dir.as_deref());
        let text: String = requests.iter().map(|request| request.line() + "\n").collect();
        match stream.write_all(text.as_bytes()) {
            Ok(()) => {
                log::info!("handed {} request(s) to the running shell", requests.len());
                true
            }
            Err(error) => {
                log::warn!("the running shell did not take the launch's requests: {error}");
                false
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        let _ = args;
        false
    }
}

/// A window switch applies to the URLs following it in the same launch only.
/// Keep that choice even if the first window has already fulfilled the switch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Destination {
    #[default]
    External,
    Profile,
    Incognito,
}

impl Destination {
    fn with_request(&mut self, request: Request) -> (Request, Self) {
        *self = match request {
            Request::NewWindow | Request::NewTab => Self::Profile,
            Request::NewIncognitoWindow => Self::Incognito,
            Request::Open(_) => *self,
            _ => Self::External,
        };
        (request, *self)
    }
}

/// The first window already satisfies one window request on a cold start. In
/// particular, a private launch must not first expose the regular session.
pub(crate) fn initial_requests(empty: bool) -> (bool, Vec<(Request, Destination)>) {
    #[cfg(any(target_os = "linux", windows))]
    {
        let arguments = crate::launch::args();
        #[cfg(target_os = "linux")]
        openarc_update::set_arguments(arguments.clone());
        first_window(requests(&arguments, std::env::current_dir().ok().as_deref()), empty)
    }
    #[cfg(target_os = "macos")]
    {
        let _ = empty;
        (false, Vec::new())
    }
}

fn first_window(launch: Vec<Request>, empty: bool) -> (bool, Vec<(Request, Destination)>) {
    let private = launch.first() == Some(&Request::NewIncognitoWindow);
    let consumed = private || (empty && matches!(launch.first(), Some(Request::NewWindow | Request::NewTab)));
    let mut target = Destination::default();
    let mut commands = launch.into_iter().map(|request| target.with_request(request));
    if consumed {
        commands.next();
    }
    (private, commands.collect())
}

/// Once the first window is up: opens the launch's own requests and serves later launches' from now on (Windows and Linux).
pub(crate) fn listen(launch: Vec<(Request, Destination)>, cx: &mut gpui::App) {
    #[cfg(any(target_os = "linux", windows))]
    {
        let (sender, receiver) = async_channel::unbounded::<(Request, Destination)>();
        #[cfg(target_os = "linux")]
        let mut launch = launch.into_iter().peekable();
        #[cfg(target_os = "linux")]
        if let Some((Request::NewTab, _)) = launch.peek() {
            // Reserve the keyboard before the restored page's first frame can
            // queue a focus request on the renderer's separate X11 connection.
            crate::ui::window::windows::new_tab_from_elsewhere(cx);
            launch.next();
        }
        for request in launch {
            sender.try_send(request).ok();
        }
        serve(sender);
        cx.spawn(async move |cx| {
            while let Ok(request) = receiver.recv().await {
                cx.update(|cx| perform(request, cx));
            }
        })
        .detach();
    }
    #[cfg(target_os = "macos")]
    let _ = (launch, cx);
}

#[cfg(any(target_os = "linux", windows))]
fn perform((request, destination): (Request, Destination), cx: &mut gpui::App) {
    use crate::ui::window::windows;
    // Each request activates its own destination. Asking for the active window
    // here can still return the old owner and dismiss the newly opened field.
    match request {
        Request::Open(url) => crate::ui::window::page_extras::open_launch_link(url, destination, cx),
        Request::NewWindow => windows::new_window(cx),
        Request::NewIncognitoWindow => windows::new_incognito_window(cx),
        Request::NewTab => windows::new_tab_from_elsewhere(cx),
        Request::ShowSmallWindows => crate::ui::small_window::show_all(cx),
        Request::CloseSmallWindows => crate::ui::small_window::close_all(cx),
    }
}

#[cfg(any(target_os = "linux", windows))]
fn serve(sender: async_channel::Sender<(Request, Destination)>) {
    use std::io::BufRead;
    #[cfg(target_os = "linux")]
    use std::os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    };
    #[cfg(windows)]
    use uds_windows::{UnixListener, UnixStream};
    let path = socket_path();
    // A socket left by a shell that crashed answers nobody: it goes.
    if UnixStream::connect(&path).is_err() {
        std::fs::remove_file(&path).ok();
    }
    let listener = match UnixListener::bind(&path) {
        Ok(listener) => listener,
        Err(error) => {
            log::warn!("cannot listen for other launches at {}: {error}", path.display());
            return;
        }
    };
    #[cfg(target_os = "linux")]
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).ok();
    std::thread::Builder::new()
        .name("openarc-instance".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut target = Destination::default();
                for line in std::io::BufReader::new(stream).lines().map_while(Result::ok) {
                    if let Some(request) = Request::parse(&line) {
                        sender.try_send(target.with_request(request)).ok();
                    }
                }
            }
        })
        .ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(args: &[&str]) -> Vec<String> {
        args.iter().map(|arg| (*arg).to_owned()).collect()
    }

    #[test]
    fn a_command_line_asks_for_its_links_and_windows() {
        let args = strings(&[
            "openarc",
            "--no-activate",
            "https://example.com/a b",
            "--new-window",
            "--incognito",
            "--openarc-shell-open=https://example.org",
            "not-a-file-here",
        ]);
        assert_eq!(
            requests(&args, Some(std::path::Path::new("/nonexistent"))),
            vec![
                Request::Open("https://example.com/a b".into()),
                Request::NewWindow,
                Request::NewIncognitoWindow,
                Request::Open("https://example.org".into()),
                Request::Open("not-a-file-here".into()),
            ]
        );
    }

    #[test]
    fn email_links_survive_the_chrome_launch() {
        let url = "MailTo:a@example.org?subject=a%20b";
        let mut args = vec!["chrome".to_owned()];
        args.extend(chrome_switches(&strings(&["openarc", url])));
        assert_eq!(requests(&args, None), vec![Request::Open(url.to_owned())]);
        args.push("file:///C:/example.pdf".into());
        args.push("mailto:b@example.org".into());
        assert_eq!(
            requests(&args, None),
            [url, "file:///C:/example.pdf", "mailto:b@example.org"].map(|url| Request::Open(url.to_owned()))
        );
    }

    #[test]
    fn a_file_opens_by_its_address() {
        let dir = std::env::temp_dir().join(format!("openarc-instance-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a page.html"), "<p>").unwrap();
        let found = requests(&strings(&["openarc", "a page.html"]), Some(&dir));
        let canonical = dir.canonicalize().unwrap().join("a page.html");
        #[cfg(windows)]
        let expected = windows_file_url(&canonical.to_string_lossy());
        #[cfg(not(windows))]
        let expected = format!("file://{}", canonical.to_string_lossy().replace(' ', "%20"));
        assert_eq!(found, vec![Request::Open(expected)]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn windows_file_arguments_survive_the_chrome_handoff() {
        for (path, expected) in [
            (r"\\?\C:\Reports\A #1.pdf", "file:///C:/Reports/A%20%231.pdf"),
            (r"C:\é\100%.html", "file:///C:/%C3%A9/100%25.html"),
            (r"\\?\UNC\server\docs\a.xhtml", "file://server/docs/a.xhtml"),
            (r"\\server\docs\a.xhtml", "file://server/docs/a.xhtml"),
        ] {
            let url = windows_file_url(path);
            assert_eq!(url, expected);
            let mut args = strings(&["chrome.exe"]);
            args.extend(chrome_switches(&strings(&["openarc.exe", &url])));
            args.extend(strings(&["--openarc-shell-open=https://example.org", "--no-activate"]));
            assert_eq!(
                requests(&args, None),
                [Request::Open(expected.into()), Request::Open("https://example.org".into())]
            );
        }
    }

    #[test]
    fn only_the_cold_launch_uses_the_initial_empty_window() {
        for task in ["--new-tab", "--new-window", "--incognito"] {
            let args = strings(&["openarc", task]);
            let mut chrome = strings(&["chrome"]);
            chrome.extend(chrome_switches(&args));
            for argv in [args, chrome] {
                let requested = requests(&argv, None);
                let private = task == "--incognito";
                assert_eq!(first_window(requested.clone(), true), (private, vec![]));
                let restored = if private { vec![] } else { vec![(requested[0].clone(), Destination::Profile)] };
                assert_eq!(first_window(requested.clone(), false), (private, restored));
                assert_eq!(handed_over(&argv, None), requested);
            }
        }
    }

    #[test]
    fn a_cold_launch_keeps_later_requests_in_order() {
        let later = vec![Request::Open("https://example.org".into()), Request::NewWindow];
        for first in [Request::NewWindow, Request::NewIncognitoWindow] {
            let private = first == Request::NewIncognitoWindow;
            let mut all = vec![first];
            all.extend(later.clone());
            let where_to = if private { Destination::Incognito } else { Destination::Profile };
            assert_eq!(
                first_window(all, true),
                (private, vec![(later[0].clone(), where_to), (Request::NewWindow, Destination::Profile)])
            );
        }
        assert_eq!(
            first_window(later.clone(), true),
            (false, vec![(later[0].clone(), Destination::External), (Request::NewWindow, Destination::Profile)])
        );
    }

    #[test]
    fn explicit_destinations_apply_to_one_launch_including_chrome_handoffs() {
        let url = "https://example.org/";
        for switch in ["--new-tab", "--new-window", "--incognito"] {
            let expected = if switch == "--incognito" { Destination::Incognito } else { Destination::Profile };
            let args = strings(&["openarc", switch, url, url]);
            let mut chrome = strings(&["chrome"]);
            chrome.extend(chrome_switches(&args));
            for launch in [args, chrome] {
                let requests = handed_over(&launch, None);
                let mut target = Destination::default();
                let forwarded: Vec<_> =
                    requests.iter().map(|r| target.with_request(Request::parse(&r.line()).unwrap())).collect();
                assert_eq!(forwarded.len(), 3);
                assert_eq!(
                    forwarded[1..],
                    [(Request::Open(url.into()), expected), (Request::Open(url.into()), expected)]
                );
                assert_eq!(first_window(requests, true).1, forwarded[1..]);
            }
        }
        assert_eq!(Destination::default().with_request(Request::Open(url.into())).1, Destination::External);
    }

    #[test]
    fn desktop_tasks_reach_a_cold_chrome_launch() {
        for task in ["--new-tab", "--new-window", "--incognito", "--show-small-windows", "--close-small-windows"] {
            let args = strings(&["openarc", task]);
            let mut forwarded = strings(&["chrome"]);
            forwarded.extend(chrome_switches(&args));
            assert_eq!(requests(&forwarded, None), requests(&args, None));
        }
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn the_switch_is_the_updaters() {
        assert_eq!(AFTER_UPDATE, openarc_update::RELAUNCH_SWITCH);
    }

    #[test]
    fn a_launch_with_nothing_to_open_asks_for_a_window_unless_it_follows_an_update() {
        assert_eq!(handed_over(&strings(&["openarc"]), None), vec![Request::NewWindow]);
        assert_eq!(handed_over(&strings(&["openarc", "--no-activate"]), None), vec![Request::NewWindow]);
        let after_update = strings(&["openarc", AFTER_UPDATE, "--no-activate"]);
        assert_eq!(handed_over(&after_update, None), Vec::<Request>::new());
        // A first launch after an update opens its window as any other: the switch is not a request.
        assert_eq!(requests(&after_update, None), Vec::<Request>::new());
        assert_eq!(chrome_switches(&after_update), Vec::<String>::new());
        let link = strings(&["openarc", AFTER_UPDATE, "https://example.com"]);
        assert_eq!(handed_over(&link, None), vec![Request::Open("https://example.com".into())]);
    }

    #[test]
    fn requests_survive_their_line() {
        for request in [
            Request::Open("https://example.com/?q=1".into()),
            Request::NewWindow,
            Request::NewIncognitoWindow,
            Request::NewTab,
            Request::ShowSmallWindows,
            Request::CloseSmallWindows,
        ] {
            assert_eq!(Request::parse(&request.line()), Some(request));
        }
        assert_eq!(Request::parse("open "), None);
        assert_eq!(Request::parse("something else"), None);
    }
}
