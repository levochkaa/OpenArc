//! 1Password for agents' sign-ins, through its command line, `op`, which the person installs and connects to their
//! 1Password app (docs/agent-access.md). 1Password asks for Touch ID, Windows Hello or the system's password itself,
//! naming OpenArc, and decides how long that lasts: OpenArc keeps no approval, item or password of its own.
//!
//! `op` ties an approval to the program that starts it, so OpenArc runs it directly, never through a shell.
//! A service account's token (`OP_SERVICE_ACCOUNT_TOKEN`) works in place of the app, as on a machine without a display.

use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use gpui::{App, Task};
use openarc_core::agent::one_password::{self as core, OnePasswordLogin};

/// How long one `op` may take: it waits for the person to answer 1Password's question.
const LIMIT: Duration = Duration::from_secs(120);

/// A sign-in in one of the person's 1Password accounts, without its password.
#[derive(Clone, Debug)]
pub(crate) struct Login {
    /// `None` for a service account, which has just the one.
    account: Option<String>,
    pub item: OnePasswordLogin,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Failure {
    /// `op` knows no account: the app's integration is off.
    NotConnected,
    Declined,
    Failed(String),
}

impl Failure {
    /// What the agent is told.
    pub(crate) fn message(&self) -> String {
        match self {
            Self::NotConnected => "1Password is not connected. Ask the person to turn on Integrate with 1Password CLI \
                                   in the 1Password app, under Settings > Developer."
                .into(),
            Self::Declined => "The person declined 1Password's request, or did not answer it.".into(),
            Self::Failed(detail) => format!("1Password could not be read: {detail}"),
        }
    }
}

fn token_account() -> bool {
    ["OP_SERVICE_ACCOUNT_TOKEN", "OP_CONNECT_TOKEN"]
        .iter()
        .any(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty()))
}

/// Where `op` is: on the `PATH`, else where its installers put it, since an app the system starts gets a short `PATH`.
fn find(paths: Option<&std::ffi::OsStr>, further: &[PathBuf], exists: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    let name = if cfg!(windows) { "op.exe" } else { "op" };
    paths
        .map(|paths| std::env::split_paths(paths).collect::<Vec<_>>())
        .unwrap_or_default()
        .iter()
        .chain(further)
        .filter(|folder| folder.is_absolute())
        .map(|folder| folder.join(name))
        .find(|path| exists(path))
}

fn executable() -> Option<PathBuf> {
    #[cfg(windows)]
    let further: Vec<PathBuf> = [
        ("LOCALAPPDATA", r"Microsoft\WinGet\Links"),
        ("ProgramFiles", "1Password CLI"),
        ("LOCALAPPDATA", r"Programs\1Password CLI"),
    ]
    .iter()
    .filter_map(|(variable, folder)| Some(PathBuf::from(std::env::var_os(variable)?).join(folder)))
    .collect();
    #[cfg(not(windows))]
    let further = ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from);
    find(std::env::var_os("PATH").as_deref(), &further, Path::is_file)
}

/// Whether to look in 1Password at all. Without a display nobody can answer its question, so only a token will do.
pub(crate) fn available() -> bool {
    executable().is_some() && (!crate::headless::enabled() || token_account())
}

/// What `op` said when it failed, by its words: it has no exit codes of its own for these.
fn failure(error: &str) -> Failure {
    let lower = error.to_lowercase();
    if ["dismissed", "authorization timeout", "authorization denied", "cancelled", "canceled"]
        .iter()
        .any(|word| lower.contains(word))
    {
        return Failure::Declined;
    }
    if lower.contains("no accounts configured") {
        return Failure::NotConnected;
    }
    // "[ERROR] 2026/12/22 23:26:48 message"
    let line = error.lines().find(|line| !line.trim().is_empty()).unwrap_or("op gave no reason").trim();
    let line = line.strip_prefix("[ERROR] ").and_then(|rest| rest.splitn(3, ' ').nth(2)).unwrap_or(line);
    Failure::Failed(line.to_owned())
}

/// A home folder of its own for an `op` that works with a token on the Mac. `op` reads the 1Password app's settings
/// under the home folder even with a token, and macOS then asks whether OpenArc may "access data from other apps",
/// after every start of OpenArc, while `op` waits for the answer. With a token it needs nothing from the app.
/// `None` where `op` keeps the person's home: without a token it finds the app there.
fn own_home(token: bool, temporary: &Path) -> Option<PathBuf> {
    if !cfg!(target_os = "macos") || !token {
        return None;
    }
    let home = temporary.join("OpenArc 1Password CLI");
    std::fs::create_dir_all(&home).ok()?;
    Some(home)
}

fn command(program: &Path, account: Option<&str>, arguments: &[&str], home: Option<&Path>) -> Command {
    let mut command = Command::new(program);
    command.args(arguments).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    if let Some(account) = account {
        command.args(["--account", account]);
    }
    if let Some(home) = home {
        command.env("HOME", home);
    }
    command
}

/// Runs `op` and answers with what it printed. Waits for it, so call it off the main thread.
fn run(program: &Path, account: Option<&str>, arguments: &[&str], limit: Duration) -> Result<String, Failure> {
    let failed = |error: std::io::Error| Failure::Failed(error.to_string());
    let home = own_home(token_account(), &std::env::temp_dir());
    let mut command = command(program, account, arguments, home.as_deref());
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW);
    }
    let mut child = command.spawn().map_err(failed)?;
    // Read while it runs: a long list fills the pipe, and `op` would wait for a reader.
    fn reader(pipe: Option<impl Read + Send + 'static>) -> std::thread::JoinHandle<Vec<u8>> {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(mut pipe) = pipe {
                pipe.read_to_end(&mut bytes).ok();
            }
            bytes
        })
    }
    let (output, errors) = (reader(child.stdout.take()), reader(child.stderr.take()));
    let started = Instant::now();
    let status = loop {
        match child.try_wait().map_err(failed)? {
            Some(status) => break status,
            None if started.elapsed() > limit => {
                child.kill().ok();
                child.wait().ok();
                return Err(Failure::Declined);
            }
            None => std::thread::sleep(Duration::from_millis(20)),
        }
    };
    let output = output.join().unwrap_or_default();
    if status.success() {
        return String::from_utf8(output).map_err(|_| Failure::Failed("op did not answer in text".into()));
    }
    Err(failure(&String::from_utf8_lossy(&errors.join().unwrap_or_default())))
}

/// The first account with sign-ins `wanted` picks, and those. One account at a time: 1Password asks for each, so the
/// accounts it needs no question for go first.
fn search(
    program: &Path,
    token: bool,
    wanted: impl Fn(Vec<OnePasswordLogin>) -> Vec<OnePasswordLogin>,
) -> Result<Vec<Login>, Failure> {
    let run = |account: Option<&str>, arguments: &[&str]| run(program, account, arguments, LIMIT);
    let mut accounts: Vec<Option<String>> = if token {
        vec![None]
    } else {
        core::accounts(&run(None, &["account", "list", "--format", "json"])?).into_iter().map(Some).collect()
    };
    if accounts.is_empty() {
        return Err(Failure::NotConnected);
    }
    if accounts.len() > 1 {
        // `whoami` only looks: it fails, without a question, for an account not approved now.
        accounts.sort_by_cached_key(|account| run(account.as_deref(), &["whoami"]).is_err());
    }
    for account in accounts {
        let listed = run(account.as_deref(), &["item", "list", "--categories", "Login", "--format", "json"])?;
        let items = core::logins(&listed).ok_or_else(|| Failure::Failed("its list was not understood".into()))?;
        let found = wanted(items);
        if !found.is_empty() {
            return Ok(found.into_iter().map(|item| Login { account: account.clone(), item }).collect());
        }
    }
    Ok(Vec::new())
}

fn in_background<T: Send + 'static>(
    cx: &App,
    work: impl FnOnce(&Path) -> Result<T, Failure> + Send + 'static,
) -> Task<Result<T, Failure>> {
    // A thread of its own: it may wait for the person, and the shared ones have pages to serve.
    let (sender, receiver) = async_channel::bounded(1);
    std::thread::spawn(move || {
        let answer = match executable() {
            Some(program) => work(&program),
            None => Err(Failure::NotConnected),
        };
        sender.try_send(answer).ok();
    });
    cx.background_executor()
        .spawn(async move { receiver.recv().await.unwrap_or_else(|_| Err(Failure::Failed("op did not run".into()))) })
}

/// The sign-ins the page at `origin` may get (`core::matching`), without passwords.
pub(crate) fn for_page(origin: &str, wanted: Option<&str>, cx: &App) -> Task<Result<Vec<Login>, Failure>> {
    let (origin, wanted) = (origin.to_owned(), wanted.map(str::to_owned));
    in_background(cx, move |program| {
        search(program, token_account(), |items| core::matching(items, &origin, wanted.as_deref()))
    })
}

/// The sign-ins with a website whose address holds `host`, without passwords.
pub(crate) fn for_host(host: &str, cx: &App) -> Task<Result<Vec<Login>, Failure>> {
    let host = host.to_lowercase();
    in_background(cx, move |program| {
        search(program, token_account(), |items| {
            items.into_iter().filter(|item| item.sites.iter().any(|site| site.to_lowercase().contains(&host))).collect()
        })
    })
}

/// The sign-in's username and password.
pub(crate) fn secret(login: &Login, cx: &App) -> Task<Result<(String, String), Failure>> {
    let login = login.clone();
    in_background(cx, move |program| {
        let arguments = ["item", "get", &login.item.id, "--vault", &login.item.vault, "--format", "json", "--reveal"];
        let item = run(program, login.account.as_deref(), &arguments, LIMIT)?;
        core::secret(&item).ok_or_else(|| Failure::Failed("the item has no password".into()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_why_op_failed() {
        assert_eq!(
            failure("[ERROR] 2026/12/22 23:26:48 authorization prompt dismissed, please try again\n"),
            Failure::Declined
        );
        assert_eq!(failure("No accounts configured for use with 1Password CLI.\n\n - Turn on"), Failure::NotConnected);
        assert_eq!(
            failure("[ERROR] 2026/12/22 23:26:48 \"x\" isn't an item"),
            Failure::Failed("\"x\" isn't an item".into())
        );
        assert_eq!(failure(""), Failure::Failed("op gave no reason".into()));
    }

    #[cfg(unix)]
    #[test]
    fn finds_op_on_the_path_first() {
        let further = [PathBuf::from("/opt/homebrew/bin")];
        let path = std::ffi::OsStr::new("relative:/one:/two");
        assert_eq!(find(Some(path), &further, |path| path.starts_with("/two")), Some("/two/op".into()));
        assert_eq!(find(Some(path), &further, |path| path.starts_with("/opt")), Some("/opt/homebrew/bin/op".into()));
        assert_eq!(find(Some(path), &further, |path| path.is_relative()), None);
        assert_eq!(find(None, &[], |_| true), None);
    }

    #[test]
    fn only_a_token_on_the_mac_moves_op_from_the_persons_home() {
        let temporary = std::env::temp_dir().join(format!("openarc-op-home-{}", std::process::id()));
        assert_eq!(own_home(false, &temporary), None);
        let home = own_home(true, &temporary);
        assert_eq!(home.is_some(), cfg!(target_os = "macos"));
        assert!(home.as_deref().is_none_or(Path::is_dir));
        let set = |home: Option<&Path>| {
            let command = command(Path::new("op"), None, &["whoami"], home);
            command.get_envs().find(|(name, _)| *name == "HOME").and_then(|(_, value)| value.map(PathBuf::from))
        };
        assert_eq!(set(home.as_deref()), home);
        assert_eq!(set(None), None);
        std::fs::remove_dir_all(temporary).ok();
    }

    /// An `op` of the test's own: two accounts, the second one approved, and an item for each.
    #[cfg(unix)]
    fn fake(name: &str, script: &str) -> (PathBuf, PathBuf) {
        use std::os::unix::fs::PermissionsExt as _;
        let folder = std::env::temp_dir().join(format!("openarc-op-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let program = folder.join("op");
        std::fs::write(&program, format!("#!/bin/sh\necho \"$*\" >> \"$(dirname \"$0\")/calls\"\n{script}")).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        // A child another test starts meanwhile holds the file open for writing until it runs its own program.
        while let Err(error) = Command::new(&program).stdout(Stdio::null()).stderr(Stdio::null()).status() {
            assert_eq!(error.kind(), std::io::ErrorKind::ExecutableFileBusy);
            std::thread::sleep(Duration::from_millis(5));
        }
        std::fs::remove_file(folder.join("calls")).unwrap();
        (program, folder)
    }

    #[cfg(unix)]
    #[test]
    fn approved_accounts_are_searched_first_and_the_search_stops_there() {
        let (program, folder) = fake(
            "accounts",
            r#"case "$*" in
"account list"*) echo '[{"account_uuid":"A"},{"account_uuid":"B"}]';;
"whoami --account B") ;;
whoami*) exit 1;;
"item list"*"--account B") echo '[{"id":"b","vault":{"id":"v"},"additional_information":"ada","urls":[{"href":"https://example.com"}]}]';;
*) echo '[]';;
esac"#,
        );
        let page = |origin: &'static str| search(&program, false, move |items| core::matching(items, origin, None));
        let found = page("https://example.com").unwrap();
        assert_eq!((found.len(), found[0].account.as_deref(), found[0].item.id.as_str()), (1, Some("B"), "b"));
        let calls = std::fs::read_to_string(folder.join("calls")).unwrap();
        assert!(!calls.contains("--format json --account A"), "{calls}");
        assert!(page("https://other.test").unwrap().is_empty());
        std::fs::remove_dir_all(folder).ok();
    }

    #[cfg(unix)]
    #[test]
    fn a_refusal_ends_the_search_and_silence_times_out() {
        let (program, folder) = fake(
            "refusal",
            r#"case "$*" in
"account list"*) echo '[{"account_uuid":"A"}]';;
slow) exec sleep 30;;
*) echo "[ERROR] 2026/12/22 23:26:48 authorization prompt dismissed, please try again" >&2; exit 1;;
esac"#,
        );
        assert_eq!(search(&program, false, |items| items).unwrap_err(), Failure::Declined);
        assert_eq!(run(&program, None, &["slow"], Duration::from_millis(200)), Err(Failure::Declined));
        std::fs::remove_dir_all(folder).ok();
    }

    #[cfg(unix)]
    #[test]
    fn no_account_means_not_connected() {
        let (program, folder) = fake("none", "echo '[]'");
        assert_eq!(search(&program, false, |items| items).unwrap_err(), Failure::NotConnected);
        std::fs::remove_dir_all(folder).ok();
    }
}
