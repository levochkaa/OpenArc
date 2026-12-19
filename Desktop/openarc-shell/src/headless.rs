//! Headless mode on Linux (docs/headless.md): OpenArc on a machine without a display, with the `openarc` command line
//! as its only interface.
//!
//! `openarc serve` is a supervisor. It starts an X server of its own that draws into memory (Xvfb), reachable only
//! with a cookie it wrote for this run, then the browser on that display, and ends both when it is told to stop. The
//! browser is the whole app: the shell's windows hold the tabs the agent commands work on, so there is no second,
//! windowless code path to keep alive. What changes in the shell while the mode is on ([`enabled`]) is what a person
//! would have to answer: the welcome, the question about a new agent, the credential store's unlock prompt.
//!
//! `openarc service` installs the supervisor as a `systemd --user` unit, which the command line starts when the
//! browser is not running.

// Elsewhere only the tests use what `serve` and `service` are made of; both say there that the mode is Linux's.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

/// The switch `openarc serve` hands the browser it starts: the shell runs with nobody in front of it.
pub(crate) const SWITCH: &str = "--openarc-shell-headless";
/// With it, agents drive the browser and use its saved sign-ins without a person's approval: `serve --allow-agents`.
pub(crate) const AGENTS_SWITCH: &str = "--openarc-shell-headless-agents";

/// Whether this process is the browser of an `openarc serve`.
pub(crate) fn enabled() -> bool {
    crate::launch::args().iter().any(|argument| argument == SWITCH)
}

/// Whether the headless browser was started with `--allow-agents`. Never true outside headless mode.
pub(crate) fn agents_allowed() -> bool {
    let arguments = crate::launch::args();
    allows_agents(&arguments)
}

fn allows_agents(arguments: &[String]) -> bool {
    arguments.iter().any(|argument| argument == SWITCH) && arguments.iter().any(|argument| argument == AGENTS_SWITCH)
}

/// What a request gets while nobody can answer the question about its program.
pub(crate) const REFUSAL: &str = "This OpenArc runs headless without --allow-agents, so nobody can approve a new \
                                  program here. Start it with `openarc serve --allow-agents`, or install the service \
                                  with `openarc service install --allow-agents`.";

/// The name of the `systemd --user` unit.
pub const UNIT: &str = "openarc-headless.service";

/// The unit this run names: [`UNIT`], or `OPENARC_HEADLESS_UNIT`, which a check sets to install a service of its own
/// beside the person's. Only a plain service name counts.
fn unit_name(named: Option<String>) -> String {
    named
        .filter(|name| {
            name.strip_suffix(".service").is_some_and(|stem| {
                !stem.is_empty()
                    && stem.len() <= 64
                    && stem.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
                    && !stem.starts_with('.')
            })
        })
        .unwrap_or_else(|| UNIT.to_owned())
}

/// `openarc serve` and `openarc service` on a system that has neither.
#[cfg(not(target_os = "linux"))]
pub fn serve(_arguments: &[String]) -> i32 {
    eprintln!("Headless mode runs on Linux. Here OpenArc opens its window: start it without `serve`.");
    1
}

#[cfg(not(target_os = "linux"))]
pub fn service(_arguments: &[String]) -> i32 {
    eprintln!("The headless service runs on Linux, under systemd.");
    1
}

/// Nothing to start elsewhere.
#[cfg(not(target_os = "linux"))]
pub fn start_installed_service() -> bool {
    false
}

#[cfg(target_os = "linux")]
pub use linux::{serve, service, start_installed_service};

/// What `serve` was asked for.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ServeOptions {
    pub allow_agents: bool,
    /// An X display that already runs, instead of a private one: a person signs in to a site there by hand.
    pub display: Option<String>,
    /// The private display's size in pixels.
    pub screen: (u32, u32),
    /// Switches handed to the browser as they are.
    pub passed: Vec<String>,
}

/// The private display's size when `--screen` names none: a window of 1360 by 860 points has room on it.
const DEFAULT_SCREEN: (u32, u32) = (1600, 1000);

/// Reads `serve`'s arguments; the message for one it does not take.
pub(crate) fn serve_options(arguments: &[String]) -> Result<ServeOptions, String> {
    let mut options = ServeOptions { screen: DEFAULT_SCREEN, ..ServeOptions::default() };
    for argument in arguments {
        if argument == "--allow-agents" {
            options.allow_agents = true;
        } else if let Some(display) = argument.strip_prefix("--display=") {
            if !is_display(display) {
                return Err(format!("--display takes a local X display such as :0, not {display:?}."));
            }
            options.display = Some(display.to_owned());
        } else if let Some(size) = argument.strip_prefix("--screen=") {
            options.screen = screen_size(size).ok_or_else(|| {
                format!("--screen takes a size such as 1600x1000 (640x480 to 7680x4320), not {size:?}.")
            })?;
        } else if passes_to_browser(argument) {
            options.passed.push(argument.clone());
        } else {
            return Err(format!(
                "`openarc serve` does not take {argument:?}. It takes --allow-agents, --screen=<width>x<height> and \
                 --display=<display>."
            ));
        }
    }
    Ok(options)
}

/// A local display's name: `:N` or `:N.S`.
fn is_display(text: &str) -> bool {
    let Some(rest) = text.strip_prefix(':') else { return false };
    let (number, screen) = rest.split_once('.').unwrap_or((rest, "0"));
    let digits = |part: &str| !part.is_empty() && part.len() <= 5 && part.bytes().all(|byte| byte.is_ascii_digit());
    digits(number) && digits(screen)
}

fn screen_size(text: &str) -> Option<(u32, u32)> {
    let (width, height) = text.split_once('x')?;
    let (width, height) = (width.parse::<u32>().ok()?, height.parse::<u32>().ok()?);
    ((640..=7680).contains(&width) && (480..=4320).contains(&height)).then_some((width, height))
}

/// The shell's own switches a `serve` may carry: its log, a copy's profile and socket, the engine.
fn passes_to_browser(argument: &str) -> bool {
    argument != SWITCH
        && argument != AGENTS_SWITCH
        && (argument.starts_with("--openarc-shell-log")
            || argument.starts_with("--openarc-engine=")
            || argument.starts_with("--runtime-suffix=")
            || argument.starts_with("--agent-socket="))
}

/// The browser's arguments for these options, after the program.
pub(crate) fn browser_arguments(options: &ServeOptions) -> Vec<String> {
    // Never in front of a person's windows, on a display that has some (`--display`), and no default-browser prompt.
    let mut arguments = vec!["--no-activate".to_owned(), SWITCH.to_owned()];
    if options.allow_agents {
        arguments.push(AGENTS_SWITCH.to_owned());
    }
    arguments.extend(options.passed.iter().cloned());
    arguments
}

/// An `.Xauthority` file with one MIT-MAGIC-COOKIE-1 for display `number`: an entry for this host's local
/// connections, as `xauth add` writes it, and one for any address, which clients that compare no host name take.
pub(crate) fn xauthority(host: &str, number: u32, cookie: &[u8; 16]) -> Vec<u8> {
    const FAMILY_LOCAL: u16 = 256;
    const FAMILY_WILD: u16 = 65535;
    fn field(out: &mut Vec<u8>, bytes: &[u8]) {
        out.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
        out.extend_from_slice(bytes);
    }
    let number = number.to_string();
    let mut out = Vec::new();
    for (family, address) in [(FAMILY_LOCAL, host.as_bytes()), (FAMILY_WILD, &[][..])] {
        out.extend_from_slice(&family.to_be_bytes());
        field(&mut out, address);
        field(&mut out, number.as_bytes());
        field(&mut out, b"MIT-MAGIC-COOKIE-1");
        field(&mut out, cookie);
    }
    out
}

/// The data folder a unit's text names in `Environment=`, as [`unit_text`] writes it; none for the default one.
fn unit_data_directory(unit: &str) -> Option<String> {
    let quoted = unit.lines().find_map(|line| line.strip_prefix("Environment=\"OPENARC_DATA_DIR="))?;
    let mut data = String::new();
    let mut characters = quoted.strip_suffix('"')?.chars();
    while let Some(character) = characters.next() {
        match character {
            // What `unit_quoted` doubled or escaped.
            '\\' | '%' | '$' => data.push(characters.next()?),
            character => data.push(character),
        }
    }
    Some(data)
}

/// A path as systemd reads it in `ExecStart=` and `Environment=`: quoted, with what it would expand escaped.
fn unit_quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for character in text.chars() {
        match character {
            '"' | '\\' => {
                out.push('\\');
                out.push(character);
            }
            '%' => out.push_str("%%"),
            '$' => out.push_str("$$"),
            character => out.push(character),
        }
    }
    out.push('"');
    out
}

/// The unit that runs `program serve`: started at login (with lingering, at boot), restarted when it ends, its
/// output in the journal. `data` is a data folder other than the default one.
pub(crate) fn unit_text(program: &str, allow_agents: bool, data: Option<&str>) -> String {
    let mut command = format!("{} serve", unit_quoted(program));
    if allow_agents {
        command.push_str(" --allow-agents");
    }
    let environment = data
        .map(|data| format!("Environment={}\n", unit_quoted(&format!("OPENARC_DATA_DIR={data}"))))
        .unwrap_or_default();
    format!(
        "# Written by `openarc service install`; `openarc service uninstall` removes it.\n\
         [Unit]\n\
         Description=OpenArc, headless: agents drive it with the openarc command\n\
         StartLimitIntervalSec=300\n\
         StartLimitBurst=5\n\
         \n\
         [Service]\n\
         ExecStart={command}\n\
         {environment}\
         Restart=always\n\
         RestartSec=3\n\
         # The supervisor closes the browser and its display itself; what is left after that is killed.\n\
         KillMode=mixed\n\
         TimeoutStopSec=30\n\
         \n\
         [Install]\n\
         WantedBy=default.target\n"
    )
}

#[cfg(target_os = "linux")]
mod linux {
    use std::{
        io::Write as _,
        os::unix::{fs::OpenOptionsExt as _, net::UnixStream, process::CommandExt as _},
        path::{Path, PathBuf},
        process::{Child, Command, Stdio},
        sync::atomic::{AtomicBool, Ordering},
        time::{Duration, Instant},
    };

    use super::{
        ServeOptions, browser_arguments, serve_options, unit_data_directory, unit_name, unit_text, xauthority,
    };

    unsafe extern "C" {
        fn signal(signum: i32, handler: extern "C" fn(i32)) -> usize;
        fn kill(pid: i32, signal: i32) -> i32;
        fn prctl(option: i32, ...) -> i32;
        fn getuid() -> u32;
    }

    const SIGHUP: i32 = 1;
    const SIGINT: i32 = 2;
    const SIGKILL: i32 = 9;
    const SIGTERM: i32 = 15;
    const PR_SET_PDEATHSIG: i32 = 1;

    /// Set by the signals that ask the supervisor to stop.
    static STOP: AtomicBool = AtomicBool::new(false);

    extern "C" fn stop(_signal: i32) {
        STOP.store(true, Ordering::Relaxed);
    }

    /// The first display number tried for a private display: past the ones desktops, forwarded sessions and the
    /// checks' own displays take.
    const FIRST_DISPLAY: u32 = 120;
    const DISPLAYS: u32 = 80;
    /// How long the browser has to close its pages and save before it is killed.
    const CLOSE_TIME: Duration = Duration::from_secs(20);

    fn fail(message: &str) -> i32 {
        eprintln!("{message}");
        1
    }

    fn find_program(name: &str) -> Option<PathBuf> {
        std::env::var_os("PATH").and_then(|paths| {
            std::env::split_paths(&paths).map(|folder| folder.join(name)).find(|candidate| candidate.is_file())
        })
    }

    /// A child that gets SIGTERM when this process dies, however it dies: nothing outlives a killed supervisor.
    fn dies_with_parent(command: &mut Command) -> &mut Command {
        // SAFETY: only an async-signal-safe system call between fork and exec.
        unsafe {
            command.pre_exec(|| {
                prctl(PR_SET_PDEATHSIG, SIGTERM as u64);
                Ok(())
            })
        }
    }

    /// Whether an X server answers on display `number`: on its abstract socket or its socket file (WSL mounts the
    /// files' folder read-only, and servers there listen on the abstract one alone).
    fn display_answers(number: u32) -> bool {
        use std::os::linux::net::SocketAddrExt as _;
        let path = format!("/tmp/.X11-unix/X{number}");
        let abstract_socket = std::os::unix::net::SocketAddr::from_abstract_name(path.as_bytes())
            .and_then(|address| UnixStream::connect_addr(&address));
        abstract_socket.is_ok() || UnixStream::connect(&path).is_ok()
    }

    /// The private display: the server, its number and the folder that holds its cookie.
    struct PrivateDisplay {
        server: Child,
        number: u32,
        folder: PathBuf,
    }

    impl PrivateDisplay {
        fn authority(&self) -> PathBuf {
            self.folder.join("Xauthority")
        }

        fn close(mut self) {
            // SAFETY: a signal to this process's own child.
            unsafe { kill(self.server.id() as i32, SIGTERM) };
            let deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < deadline && matches!(self.server.try_wait(), Ok(None)) {
                std::thread::sleep(Duration::from_millis(50));
            }
            self.server.kill().ok();
            self.server.wait().ok();
            std::fs::remove_dir_all(&self.folder).ok();
        }
    }

    /// A folder only this user reads, gone with the session: the run's cookie and the X server's log.
    fn run_folder() -> std::io::Result<PathBuf> {
        let base = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|folder| folder.is_dir())
            .unwrap_or_else(|| crate::launch::data_directory().join("headless"));
        // A supervisor that was killed outright left its folder: those of processes that are gone go now.
        for entry in std::fs::read_dir(&base).into_iter().flatten().flatten() {
            let name = entry.file_name();
            let owner = name.to_str().and_then(|name| name.strip_prefix("openarc-headless-")?.parse::<u32>().ok());
            if owner.is_some_and(|owner| !Path::new(&format!("/proc/{owner}")).exists()) {
                std::fs::remove_dir_all(entry.path()).ok();
            }
        }
        let folder = base.join(format!("openarc-headless-{}", std::process::id()));
        std::fs::remove_dir_all(&folder).ok();
        std::fs::create_dir_all(&folder)?;
        std::fs::set_permissions(&folder, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
        Ok(folder)
    }

    fn start_display(xvfb: &Path, screen: (u32, u32)) -> Result<PrivateDisplay, String> {
        let folder = run_folder().map_err(|error| format!("Cannot make the run's folder: {error}"))?;
        let mut cookie = [0u8; 16];
        getrandom::fill(&mut cookie).map_err(|error| format!("No randomness for the display's cookie: {error}"))?;
        let host = std::fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default();
        let authority = folder.join("Xauthority");
        let log = folder.join("Xvfb.log");
        for number in FIRST_DISPLAY..FIRST_DISPLAY + DISPLAYS {
            if Path::new(&format!("/tmp/.X{number}-lock")).exists() || display_answers(number) {
                continue;
            }
            let written = std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(&authority)
                .and_then(|mut file| file.write_all(&xauthority(host.trim(), number, &cookie)));
            if let Err(error) = written {
                std::fs::remove_dir_all(&folder).ok();
                return Err(format!("Cannot write {}: {error}", authority.display()));
            }
            let output = std::fs::File::create(&log).map(Stdio::from).unwrap_or_else(|_| Stdio::null());
            let mut command = Command::new(xvfb);
            command
                .arg(format!(":{number}"))
                .args(["-screen", "0", &format!("{}x{}x24", screen.0, screen.1)])
                // Local sockets only, and only for whoever holds the cookie.
                .args(["-nolisten", "tcp", "-auth"])
                .arg(&authority)
                .arg("-noreset")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(output);
            let mut server = match dies_with_parent(&mut command).spawn() {
                Ok(server) => server,
                Err(error) => {
                    std::fs::remove_dir_all(&folder).ok();
                    return Err(format!("Cannot start {}: {error}", xvfb.display()));
                }
            };
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                if display_answers(number) {
                    return Ok(PrivateDisplay { server, number, folder });
                }
                // Another server took the number first: the next one.
                if !matches!(server.try_wait(), Ok(None)) || Instant::now() >= deadline {
                    server.kill().ok();
                    server.wait().ok();
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        let said = std::fs::read_to_string(&log).unwrap_or_default();
        std::fs::remove_dir_all(&folder).ok();
        Err(format!("Xvfb did not start on any display from :{FIRST_DISPLAY}.\n{}", said.trim()))
    }

    /// The agent socket the browser of these options serves.
    fn agent_socket(options: &ServeOptions) -> PathBuf {
        let mut arguments = vec!["openarc".to_owned()];
        arguments.extend(options.passed.iter().cloned());
        crate::agent::socket_path_for(arguments)
    }

    /// `openarc serve`: the browser without a display, until a signal stops it. The browser's exit code.
    pub fn serve(arguments: &[String]) -> i32 {
        if arguments.iter().any(|argument| argument == "--help" || argument == "-h") {
            println!("{}", SERVE_HELP.trim_end());
            return 0;
        }
        let options = match serve_options(arguments) {
            Ok(options) => options,
            Err(message) => return fail(&message),
        };
        let socket = agent_socket(&options);
        // A second launch on a profile hands itself to the first and ends: nothing would be left to supervise.
        if UnixStream::connect(&socket).is_ok() || crate::instance::answers() {
            return fail("OpenArc already runs on this profile. Close it first, or drive it as it is.");
        }
        let Ok(program) = std::env::current_exe() else { return fail("Cannot find the openarc program.") };
        let display = match &options.display {
            Some(_) => None,
            None => {
                let Some(xvfb) = find_program("Xvfb") else {
                    return fail(
                        "Headless mode draws on Xvfb, which is not installed. Install it and start again:\n  \
                         Debian, Ubuntu: sudo apt install xvfb\n  Fedora: sudo dnf install xorg-x11-server-Xvfb\n  \
                         Arch: sudo pacman -S xorg-server-xvfb",
                    );
                };
                match start_display(&xvfb, options.screen) {
                    Ok(display) => Some(display),
                    Err(message) => return fail(&message),
                }
            }
        };
        // SAFETY: handlers that only set a flag.
        unsafe {
            for number in [SIGTERM, SIGINT, SIGHUP] {
                signal(number, stop);
            }
        }
        // Downloads go to Downloads in the home folder until Settings names another, and a server's home may lack it.
        std::fs::create_dir_all(crate::ui::downloads::home().join("Downloads")).ok();
        let mut command = Command::new(&program);
        command.args(browser_arguments(&options)).stdin(Stdio::null());
        match (&display, &options.display) {
            (Some(display), _) => {
                command.env("DISPLAY", format!(":{}", display.number)).env("XAUTHORITY", display.authority());
            }
            (None, Some(named)) => {
                command.env("DISPLAY", named);
            }
            (None, None) => {}
        }
        let nowhere = display.as_ref().map_or_else(std::env::temp_dir, |display| display.folder.clone());
        command
            // The browser draws on X; a Wayland socket in the environment is some other session's.
            .env_remove("WAYLAND_DISPLAY")
            // No desktop here: no portal, keyring, notification server or tray to wait for. A session bus may still
            // run (systemd's), and its services would start for nobody and wait for a display.
            .env("DBUS_SESSION_BUS_ADDRESS", format!("unix:path={}", nowhere.join("no-session-bus").display()))
            .env_remove("XDG_CURRENT_DESKTOP")
            // No sound device either: pages play into a stand-in stream.
            .env("PULSE_SERVER", format!("unix:{}", nowhere.join("no-sound-server").display()))
            // Mesa's device-select layer waits on a Wayland socket while GPUI picks its device for an X display.
            .env("NODEVICE_SELECT", "1");
        let mut browser = match dies_with_parent(&mut command).spawn() {
            Ok(browser) => browser,
            Err(error) => {
                display.map(PrivateDisplay::close);
                return fail(&format!("Cannot start {}: {error}", program.display()));
            }
        };
        match &display {
            Some(display) => eprintln!("OpenArc runs headless on its own display :{}.", display.number),
            None => eprintln!("OpenArc runs on display {}.", options.display.as_deref().unwrap_or_default()),
        }
        let mut announced = false;
        let mut asked_to_close: Option<Instant> = None;
        let status = loop {
            match browser.try_wait() {
                Ok(Some(status)) => break Some(status),
                Ok(None) => {}
                Err(_) => break None,
            }
            if !announced && UnixStream::connect(&socket).is_ok() {
                announced = true;
                eprintln!("Agents reach it at {}.", socket.display());
            }
            match asked_to_close {
                None if STOP.load(Ordering::Relaxed) => {
                    eprintln!("Closing OpenArc.");
                    // SAFETY: a signal to this process's own child, which closes its pages and quits on it.
                    unsafe { kill(browser.id() as i32, SIGTERM) };
                    asked_to_close = Some(Instant::now());
                }
                Some(since) if since.elapsed() > CLOSE_TIME => {
                    eprintln!("OpenArc did not close in time.");
                    // SAFETY: as above.
                    unsafe { kill(browser.id() as i32, SIGKILL) };
                    break browser.wait().ok();
                }
                _ => {}
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        display.map(PrivateDisplay::close);
        if asked_to_close.is_some() {
            return 0;
        }
        match status.and_then(|status| status.code()) {
            Some(code) => code,
            // Ended by a signal of its own: a failure, which the service starts again after.
            None => 1,
        }
    }

    const SERVE_HELP: &str = "
openarc serve [--allow-agents] [--screen=<width>x<height>] [--display=<display>]

Runs OpenArc without a display until it is stopped (Ctrl-C, SIGTERM). It draws on an X server of its own
that keeps the picture in memory (Xvfb), and the `openarc` commands are its interface.

  --allow-agents   Programs drive the browser and use its saved sign-ins without a person's approval. Nobody
                   can answer the question here, so without it only programs approved before get in.
  --screen=WxH     The private display's size, 1600x1000 unless given.
  --display=:N     Draw on an X display that already runs instead, to sign in to a site by hand.

`openarc service install --allow-agents` keeps it running as a systemd user service.
";

    const SERVICE_HELP: &str = "
openarc service install [--allow-agents]   Write the systemd user unit, enable it and start it now
openarc service uninstall                  Stop it and remove the unit
openarc service start | stop | restart
openarc service status
openarc service logs [journalctl options]  Its output, from the journal (for example: logs -f)

The unit runs `openarc serve`. Once it is installed, an `openarc` command that finds no browser starts it.
";

    fn unit() -> String {
        unit_name(std::env::var("OPENARC_HEADLESS_UNIT").ok())
    }

    fn unit_path() -> Option<PathBuf> {
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
        Some(config.join("systemd/user").join(unit()))
    }

    /// `systemctl --user` and its like reach the user's manager through the runtime folder, which a shell started
    /// outside a login session may not name.
    fn user_command(program: &str) -> Command {
        let mut command = Command::new(program);
        if std::env::var_os("XDG_RUNTIME_DIR").is_none() {
            // SAFETY: reads this process's user id.
            let folder = PathBuf::from(format!("/run/user/{}", unsafe { getuid() }));
            if folder.is_dir() {
                command.env("XDG_RUNTIME_DIR", folder);
            }
        }
        command
    }

    fn systemctl(arguments: &[&str]) -> bool {
        user_command("systemctl").arg("--user").args(arguments).status().is_ok_and(|status| status.success())
    }

    /// The program the unit starts: the AppImage itself when this runs from one, else this executable.
    fn installed_program() -> Option<PathBuf> {
        std::env::var_os("APPIMAGE")
            .map(PathBuf::from)
            .filter(|image| image.is_absolute() && image.is_file())
            .or_else(|| std::env::current_exe().ok())
    }

    fn install(arguments: &[String]) -> i32 {
        let allow_agents = match arguments {
            [] => false,
            [only] if only == "--allow-agents" => true,
            _ => return fail("`openarc service install` takes only --allow-agents."),
        };
        if find_program("systemctl").is_none() {
            return fail(
                "No systemctl here: the service needs systemd. Run `openarc serve` under your own supervisor.",
            );
        }
        let (Some(path), Some(program)) = (unit_path(), installed_program()) else {
            return fail("Cannot tell where the unit or the program is.");
        };
        let data = std::env::var("OPENARC_DATA_DIR").ok().filter(|data| !data.is_empty());
        let text = unit_text(&program.to_string_lossy(), allow_agents, data.as_deref());
        let written =
            path.parent().map(std::fs::create_dir_all).transpose().and_then(|_| std::fs::write(&path, text.as_bytes()));
        if let Err(error) = written {
            return fail(&format!("Cannot write {}: {error}", path.display()));
        }
        println!("{}", path.display());
        if !systemctl(&["daemon-reload"]) {
            return fail(
                "systemctl --user does not answer: is the user's systemd running (a login session, or lingering)?",
            );
        }
        // A running copy takes the new unit's options.
        let unit = unit();
        if !systemctl(&["enable", &unit]) || !systemctl(&["restart", &unit]) {
            return fail("The unit did not start. See `openarc service logs`.");
        }
        // Lingering starts the user's units at boot and keeps them after the last logout.
        let user = std::env::var("USER").unwrap_or_default();
        let lingers = || {
            user_command("loginctl")
                .args(["show-user", &user, "--property=Linger", "--value"])
                .output()
                .is_ok_and(|output| String::from_utf8_lossy(&output.stdout).trim() == "yes")
        };
        if !lingers() {
            user_command("loginctl").arg("enable-linger").stderr(Stdio::null()).status().ok();
        }
        if lingers() {
            println!("Enabled and started. It starts at boot and stays after you log out (lingering is on).");
        } else {
            println!(
                "Enabled and started. It runs only while you are logged in: lingering is off and this account may \
                 not turn it on. As root: loginctl enable-linger {user}"
            );
        }
        if !allow_agents {
            println!(
                "Started without --allow-agents: programs nobody approved before are refused. To let agents in, run \
                 `openarc service install --allow-agents`."
            );
        }
        0
    }

    /// `openarc service …`: the systemd user unit of `openarc serve`.
    pub fn service(arguments: &[String]) -> i32 {
        let Some((action, rest)) = arguments.split_first() else {
            println!("{}", SERVICE_HELP.trim());
            return 0;
        };
        let unit = unit();
        let simple = |verb: &str| {
            if !rest.is_empty() {
                return fail(&format!("`openarc service {verb}` takes no arguments."));
            }
            i32::from(!systemctl(&[verb, &unit]))
        };
        match action.as_str() {
            "help" | "--help" | "-h" => {
                println!("{}", SERVICE_HELP.trim());
                0
            }
            "install" => install(rest),
            "uninstall" => {
                systemctl(&["disable", "--now", &unit]);
                if let Some(path) = unit_path() {
                    std::fs::remove_file(path).ok();
                }
                systemctl(&["daemon-reload"]);
                println!("Removed. The profile and its downloads stay where they are.");
                0
            }
            "start" | "stop" | "restart" => simple(action),
            "status" => {
                let error = user_command("systemctl").args(["--user", "status", "--no-pager", &unit]).exec();
                fail(&format!("Cannot run systemctl: {error}"))
            }
            "logs" => {
                let mut command = user_command("journalctl");
                command.args(["--user", "--unit", &unit, "--no-pager"]);
                if rest.is_empty() {
                    command.args(["--lines", "100"]);
                }
                let error = command.args(rest).exec();
                fail(&format!("Cannot run journalctl: {error}"))
            }
            other => fail(&format!("Unknown `openarc service {other}`.\n{}", SERVICE_HELP.trim())),
        }
    }

    /// Starts the installed service when the browser does not answer, and waits for its socket: true once it
    /// answers. Only for the default profile's socket, which is the one the unit serves.
    pub fn start_installed_service() -> bool {
        if std::env::var_os("OPENARC_AGENT_SOCKET").is_some_and(|path| !path.is_empty()) {
            return false;
        }
        // The unit serves one profile: the default one, or the folder it names. A command for another profile's
        // browser must not start it.
        let Some(text) = unit_path().and_then(|path| std::fs::read_to_string(path).ok()) else { return false };
        let asked = std::env::var("OPENARC_DATA_DIR").ok().filter(|data| !data.is_empty());
        if unit_data_directory(&text) != asked {
            return false;
        }
        let unit = unit();
        eprintln!("Starting OpenArc ({unit}) …");
        if !systemctl(&["start", &unit]) {
            return false;
        }
        let socket = crate::launch::data_directory().join("agent.sock");
        let deadline = Instant::now() + Duration::from_secs(60);
        while Instant::now() < deadline {
            if UnixStream::connect(&socket).is_ok() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(arguments: &[&str]) -> Vec<String> {
        arguments.iter().map(|argument| (*argument).to_owned()).collect()
    }

    #[test]
    fn serve_reads_its_options_and_refuses_the_rest() {
        assert_eq!(serve_options(&[]), Ok(ServeOptions { screen: (1600, 1000), ..ServeOptions::default() }));
        let options = serve_options(&strings(&[
            "--allow-agents",
            "--screen=1920x1200",
            "--display=:0",
            "--openarc-shell-log=debug",
            "--runtime-suffix=check",
        ]))
        .unwrap();
        assert!(options.allow_agents);
        assert_eq!(options.screen, (1920, 1200));
        assert_eq!(options.display.as_deref(), Some(":0"));
        assert_eq!(options.passed, strings(&["--openarc-shell-log=debug", "--runtime-suffix=check"]));
        for refused in ["https://example.com", "--screen=10x10", "--screen=wide", "--display=host:0", "--no-sandbox"] {
            assert!(serve_options(&strings(&[refused])).is_err(), "{refused}");
        }
    }

    #[test]
    fn nobody_grants_agents_from_the_command_line_of_a_window() {
        // The switches come only from `serve`: a caller cannot pass them through it, and the grant needs both.
        for switch in [SWITCH, AGENTS_SWITCH] {
            assert!(serve_options(&strings(&[switch])).is_err());
        }
        assert!(!allows_agents(&strings(&["openarc", AGENTS_SWITCH])));
        assert!(!allows_agents(&strings(&["openarc", SWITCH])));
        assert!(allows_agents(&strings(&["openarc", SWITCH, AGENTS_SWITCH])));
        let plain = browser_arguments(&serve_options(&[]).unwrap());
        assert_eq!(plain, strings(&["--no-activate", SWITCH]));
        let allowed = browser_arguments(&serve_options(&strings(&["--allow-agents"])).unwrap());
        assert!(allows_agents(&[strings(&["openarc"]), allowed].concat()));
    }

    #[test]
    fn displays_are_local_ones() {
        for display in [":0", ":91", ":0.0", ":12345"] {
            assert!(is_display(display), "{display}");
        }
        for display in ["", ":", "0", "host:0", ":a", ":0.b", ":123456", "unix:0"] {
            assert!(!is_display(display), "{display}");
        }
    }

    #[test]
    fn the_cookie_file_reads_as_xauth_writes_it() {
        let cookie = *b"0123456789abcdef";
        let file = xauthority("host", 120, &cookie);
        // Family, then four fields with their lengths: the address, the display, the protocol, the cookie.
        let mut local = vec![1, 0, 0, 4];
        local.extend_from_slice(b"host");
        local.extend_from_slice(&[0, 3]);
        local.extend_from_slice(b"120");
        local.extend_from_slice(&[0, 18]);
        local.extend_from_slice(b"MIT-MAGIC-COOKIE-1");
        local.extend_from_slice(&[0, 16]);
        local.extend_from_slice(&cookie);
        assert_eq!(&file[..local.len()], local.as_slice());
        // The entry for any address has none.
        assert_eq!(&file[local.len()..local.len() + 4], &[0xff, 0xff, 0, 0]);
        assert_eq!(file.len(), local.len() * 2 - 4);
    }

    #[test]
    fn the_unit_says_which_profile_it_serves() {
        assert_eq!(unit_data_directory(&unit_text("/usr/bin/openarc", true, None)), None);
        for data in ["/srv/openarc", "/srv/100% $HOME/a \"b\" \\c"] {
            assert_eq!(unit_data_directory(&unit_text("/usr/bin/openarc", true, Some(data))).as_deref(), Some(data));
        }
    }

    #[test]
    fn a_check_names_a_unit_of_its_own() {
        assert_eq!(unit_name(None), UNIT);
        assert_eq!(unit_name(Some("openarc-headless-check.service".into())), "openarc-headless-check.service");
        for refused in ["", ".service", "../x.service", "a b.service", "sshd", "x.timer", ".hidden.service"] {
            assert_eq!(unit_name(Some(refused.into())), UNIT, "{refused}");
        }
    }

    #[test]
    fn the_unit_runs_serve_and_comes_back() {
        let unit = unit_text("/opt/open arc/openarc", true, None);
        assert!(unit.contains("ExecStart=\"/opt/open arc/openarc\" serve --allow-agents\n"));
        assert!(unit.contains("Restart=always\n"));
        assert!(unit.contains("WantedBy=default.target\n"));
        assert!(!unit.contains("Environment="));
        let unit = unit_text("/usr/bin/openarc", false, Some("/srv/100% $HOME"));
        assert!(unit.contains("ExecStart=\"/usr/bin/openarc\" serve\n"));
        assert!(unit.contains("Environment=\"OPENARC_DATA_DIR=/srv/100%% $$HOME\"\n"));
    }
}
