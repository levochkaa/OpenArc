//! The simulator or emulator a checkout's app runs on: starts it with a check server on a port of its own, and does
//! what only the device can.

use std::{
    collections::HashMap,
    fs,
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant, SystemTime},
};

use serde_json::{Value, json};

use crate::{act::App, command::Params};

const IOS_APP: &str = "com.levochkaa.OpenArc";
const ANDROID_APP: &str = "com.levochkaa.openarc.webview";
const ANDROID_ACTIVITY: &str = "com.levochkaa.openarc.MainActivity";
const ANSWER_LIMIT: Duration = Duration::from_secs(60);
/// A cold start with a fresh install stays well under it.
const START_LIMIT: Duration = Duration::from_secs(40);
/// What the shell hands on. The rest, keys among it, stays out of the app and its logs.
const PASSED: [&str; 7] = ["PATH", "HOME", "TMPDIR", "USER", "LANG", "DEVELOPER_DIR", "ANDROID_HOME"];
/// The limits of script/build_slot.py, for it alone.
const LIMITS: [&str; 3] = ["MAC_SLOT_SIMS", "MAC_SLOT_SIM_WAIT", "MAC_SLOT_SIM_IDLE"];

/// A running app, kept in a file between commands.
#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    pub name: String,
    pub platform: String,
    /// The simulator's UDID, `apksim:<instance>` or `adb:<serial>`.
    pub device: String,
    pub title: String,
    pub port: u16,
    pub token: String,
    pub shown: HashMap<String, (String, String)>,
    pub root: PathBuf,
    /// How the app was started, to start it again alike.
    pub start: Launch,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Launch {
    pub platform: String,
    pub name: Option<String>,
    pub device: Option<String>,
    pub os: Option<String>,
    pub language: Option<String>,
    pub url: Option<String>,
    pub build: bool,
    pub fresh: bool,
    pub onboarding: bool,
    pub arguments: Vec<String>,
}

impl Launch {
    pub fn parse(words: &[String]) -> Result<Self, String> {
        let mut launch = Self::default();
        let mut words = words.iter();
        while let Some(word) = words.next() {
            let mut value = || words.next().cloned().ok_or_else(|| format!("{word} needs a value."));
            match word.as_str() {
                "ios" | "android" if launch.platform.is_empty() => launch.platform.clone_from(word),
                "--as" => launch.name = Some(value()?),
                "--device" => launch.device = Some(value()?),
                "--os" => launch.os = Some(value()?),
                "--lang" => launch.language = Some(value()?),
                "--url" => launch.url = Some(value()?),
                "--build" => launch.build = true,
                "--fresh" => launch.fresh = true,
                "--onboarding" => launch.onboarding = true,
                "--" => launch.arguments.extend(words.by_ref().cloned()),
                other => return Err(format!("launch does not know {other}.")),
            }
        }
        if launch.platform.is_empty() {
            return Err("launch needs ios or android.".into());
        }
        if launch.platform == "android" && launch.language.is_some() {
            return Err("--lang is for iOS: the Android app takes its language from its own settings.".into());
        }
        Ok(launch)
    }
}

// MARK: - Sessions

fn folder(root: &Path) -> PathBuf {
    root.join(".build/mobile-ui")
}

pub fn sessions(root: &Path) -> Vec<Session> {
    let mut sessions: Vec<Session> = fs::read_dir(folder(root))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().extension().is_some_and(|extension| extension == "json"))
        .filter_map(|entry| Session::read(root, &fs::read_to_string(entry.path()).ok()?))
        .collect();
    sessions.sort_by(|one, other| one.name.cmp(&other.name));
    sessions
}

/// The session a command means: the one named, or the only one.
pub fn session(root: &Path, name: Option<&str>) -> Result<Session, String> {
    let mut sessions = sessions(root);
    if let Some(name) = name {
        sessions.retain(|session| session.name == name);
    }
    match sessions.len() {
        1 => {
            let session = sessions.remove(0);
            session.note_use();
            Ok(session)
        }
        0 => Err(match name {
            Some(name) => format!("No app runs as {name}. Start one: mobile_ui.sh launch ios --as {name}"),
            None => "No app runs. Start one: mobile_ui.sh launch ios, or launch android.".into(),
        }),
        _ => {
            let names: Vec<&str> = sessions.iter().map(|session| session.name.as_str()).collect();
            Err(format!("Several apps run: {}. Name one: --on {}", names.join(", "), names[0]))
        }
    }
}

impl Session {
    fn read(root: &Path, text: &str) -> Option<Self> {
        let value: Value = serde_json::from_str(text).ok()?;
        let field = |key: &str| value[key].as_str().map(str::to_owned);
        let shown = value["shown"].as_object()?.iter().filter_map(|(reference, control)| {
            Some((reference.clone(), (control[0].as_str()?.to_owned(), control[1].as_str()?.to_owned())))
        });
        Some(Self {
            name: field("name")?,
            platform: field("platform")?,
            device: field("device")?,
            title: field("title")?,
            port: u16::try_from(value["port"].as_u64()?).ok()?,
            token: field("token")?,
            shown: shown.collect(),
            root: root.to_owned(),
            start: Launch {
                platform: field("platform")?,
                device: value["start"]["device"].as_str().map(str::to_owned),
                language: value["start"]["language"].as_str().map(str::to_owned),
                onboarding: value["start"]["onboarding"] == true,
                arguments: value["start"]["arguments"]
                    .as_array()?
                    .iter()
                    .filter_map(|argument| argument.as_str().map(str::to_owned))
                    .collect(),
                ..Launch::default()
            },
        })
    }

    fn file(&self, extension: &str) -> PathBuf {
        folder(&self.root).join(format!("{}.{extension}", self.name))
    }

    /// Tells script/build_slot.py that somebody uses the simulator, and whose it is: it shuts down idle ones for those
    /// who wait, and deletes those whose checkout is gone.
    fn note_use(&self) {
        if let Some(file) = self.use_note() {
            // Without the note the simulator only stays longer.
            let _ = fs::create_dir_all(file.parent().unwrap_or(&file))
                .and_then(|()| fs::write(file, self.root.to_string_lossy().as_bytes()));
        }
    }

    /// The file `used` in script/build_slot.py names.
    fn use_note(&self) -> Option<PathBuf> {
        let home = std::env::var_os("HOME").filter(|_| self.platform == "ios")?;
        Some(PathBuf::from(home).join("Library/Caches/mac-slot-sims").join(&self.device))
    }

    pub fn save(&self) -> Result<(), String> {
        self.note_use();
        let shown: serde_json::Map<String, Value> =
            self.shown.iter().map(|(reference, (role, name))| (reference.clone(), json!([role, name]))).collect();
        let text = json!({
            "name": self.name, "platform": self.platform, "device": self.device, "title": self.title,
            "port": self.port, "token": self.token, "shown": shown,
            "start": {
                "device": self.start.device, "language": self.start.language, "onboarding": self.start.onboarding,
                "arguments": self.start.arguments,
            },
        });
        let file = self.file("json");
        fs::create_dir_all(folder(&self.root)).map_err(|error| error.to_string())?;
        fs::write(&file, text.to_string()).map_err(|error| format!("{}: {error}", file.display()))
    }

    fn apksim(&self) -> Option<&str> {
        self.device.strip_prefix("apksim:")
    }

    fn adb(&self, arguments: &[&str]) -> Result<String, String> {
        let serial = self.device.trim_start_matches("adb:");
        run(clean(adb_path()).args(["-s", serial]).args(arguments))
    }

    fn android(&self, arguments: &[&str]) -> Result<String, String> {
        run(Command::new(self.root.join("script/android.sh")).arg("sim").args(arguments))
    }

    pub fn is_running(&self) -> bool {
        self.ask("tabs", json!({})).is_ok()
    }

    /// Ends the app, and shuts a simulator down. With `delete` the simulator goes, and the app's data with it.
    pub fn stop(&self, delete: bool) -> Result<(), String> {
        if self.platform == "ios" {
            // The simulator may be gone or off already.
            let _ = simctl(&["shutdown", &self.device]);
            let _ = self.use_note().map(fs::remove_file);
            if delete {
                simctl(&["delete", &self.device])?;
            }
        } else if let Some(instance) = self.apksim() {
            let _ = self.android(&["ctl", instance, "quit"]);
            if delete {
                self.android(&["reset", instance])?;
            }
        } else {
            self.adb(&["shell", "am", "force-stop", ANDROID_APP])?;
            let _ = self.adb(&["forward", "--remove", &format!("tcp:{}", self.port)]);
        }
        fs::remove_file(self.file("json")).map_err(|error| error.to_string())
    }

    fn wait_until_ready(&self) -> Result<(), String> {
        let start = Instant::now();
        loop {
            // The browser's window comes a moment after the server.
            let answer = self.ask("tree", json!({})).and_then(|_| self.ask("tabs", json!({})));
            match answer {
                Ok(_) => return Ok(()),
                Err(error) if start.elapsed() > START_LIMIT => {
                    return Err(format!("{error}\n{}", self.logs(20).unwrap_or_default()));
                }
                Err(_) => std::thread::sleep(Duration::from_millis(100)),
            }
        }
    }

    fn open_ios(&self) -> Result<(), String> {
        let language = self.start.language.as_deref().unwrap_or("en");
        let log = self.file("log");
        let mut start = clean("xcrun");
        start
            .env("SIMCTL_CHILD_OPENARC_CHECK_PORT", self.port.to_string())
            .env("SIMCTL_CHILD_OPENARC_CHECK_TOKEN", &self.token)
            .args(["simctl", "launch", "--terminate-running-process"])
            .arg(format!("--stdout={}", log.display()))
            .arg(format!("--stderr={}", log.display()))
            .args([&self.device, IOS_APP, "-AppleLanguages", &format!("({language})")])
            .args(["-AppleLocale", &language.replace('-', "_")]);
        if !self.start.onboarding {
            start.args(["-browser.mobile.onboardingDone", "YES", "-BrowserMobileTips.shown", "99"]);
        }
        run(start.args(&self.start.arguments)).map(drop)
    }

    fn open_android(&self, fresh: bool) -> Result<(), String> {
        let port = self.port.to_string();
        let onboarding = if self.start.onboarding { "true" } else { "false" };
        let extras = [
            "--ei",
            "openarc.check.port",
            &port,
            "--es",
            "openarc.check.token",
            &self.token,
            "--ez",
            "openarc.check.onboarding",
            onboarding,
            "--ez",
            "openarc.check.silent",
            // apksim's notifications end the app.
            if self.apksim().is_some() { "true" } else { "false" },
        ];
        let Some(instance) = self.apksim() else {
            let activity = format!("{ANDROID_APP}/{ANDROID_ACTIVITY}");
            let mut arguments = vec!["shell", "am", "start", "-S", "-n", &activity];
            arguments.extend(extras);
            return self.adb(&arguments).map(drop);
        };
        // The one from before holds the instance.
        if self.android(&["ctl", instance, "quit"]).is_ok() {
            let start = Instant::now();
            // It answers no more before it has let go of its port, which the next one takes.
            while self.android(&["ctl", instance, "ping"]).is_ok()
                || TcpStream::connect(("127.0.0.1", self.port)).is_ok()
            {
                if start.elapsed() > START_LIMIT {
                    return Err(format!("The app before this one does not end ({instance})."));
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        let log = fs::OpenOptions::new().create(true).append(true).open(self.file("log"));
        let log = log.map_err(|error| error.to_string())?;
        let errors = log.try_clone().map_err(|error| error.to_string())?;
        let mut start = Command::new(self.root.join("script/android.sh"));
        start.args(["run", instance, "--profile", self.start.device.as_deref().unwrap_or("phone")]);
        if fresh {
            start.arg("--fresh");
        }
        start.args(&self.start.arguments).arg("--").args(extras).stdin(Stdio::null()).stdout(log).stderr(errors);
        // It outlives this command.
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut start, 0);
        start.spawn().map(drop).map_err(|error| error.to_string())
    }

    /// Leaves the app, ends it and starts it again on the same data.
    fn relaunch(&self) -> Result<(), String> {
        if self.platform == "ios" {
            simctl(&["launch", &self.device, "com.apple.Preferences"])?;
            std::thread::sleep(Duration::from_millis(500));
            self.open_ios()?;
        } else {
            if self.apksim().is_none() {
                self.adb(&["shell", "input", "keyevent", "HOME"])?;
                std::thread::sleep(Duration::from_millis(500));
            }
            self.open_android(false)?;
        }
        self.wait_until_ready()
    }

    /// The last lines the app wrote.
    pub fn logs(&self, lines: usize) -> Result<String, String> {
        let text = if self.platform == "ios" {
            let predicate = "process == \"OpenArc\" AND (subsystem == \"\" OR subsystem BEGINSWITH \"com.levochkaa\" \
                             OR messageType >= 16)";
            let system = simctl(&[
                "spawn",
                &self.device,
                "log",
                "show",
                "--last",
                "10m",
                "--style",
                "compact",
                "--predicate",
                predicate,
            ])?;
            system + &fs::read_to_string(self.file("log")).unwrap_or_default()
        } else if self.apksim().is_some() {
            fs::read_to_string(self.file("log")).map_err(|error| error.to_string())?
        } else {
            self.adb(&["logcat", "-d", "-t", "2000"])?
        };
        let all: Vec<&str> = text.lines().collect();
        Ok(all[all.len().saturating_sub(lines)..].join("\n") + "\n")
    }

    fn picture(&self, params: &Params) -> Result<Value, String> {
        let path = match params.get("path").and_then(Value::as_str) {
            Some(path) => std::path::absolute(path).map_err(|error| error.to_string())?,
            None => {
                let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
                folder(&self.root).join(format!("{}-{}.png", self.name, now.as_millis()))
            }
        };
        let file = path.to_string_lossy().into_owned();
        if self.platform == "ios" {
            simctl(&["io", &self.device, "screenshot", "--type=png", &file])?;
        } else if let Some(instance) = self.apksim() {
            self.android(&["screenshot", instance, &file])?;
        } else {
            let serial = self.device.trim_start_matches("adb:");
            let taken = clean(adb_path()).args(["-s", serial, "exec-out", "screencap", "-p"]).output();
            fs::write(&path, taken.map_err(|error| error.to_string())?.stdout).map_err(|error| error.to_string())?;
        }
        if let Some(area) = params.get("area") {
            let width = run(clean("sips").args(["-g", "pixelWidth", &file]))?;
            let width: f64 = width.split_whitespace().last().and_then(|word| word.parse().ok()).unwrap_or_default();
            let scale = width / params["screen"].as_f64().unwrap_or(width);
            let side = |index: usize| ((area[index].as_f64().unwrap_or_default() * scale).round() as i64).to_string();
            run(clean("sips").args(["--cropOffset", &side(1), &side(0), "-c", &side(3), &side(2), &file]))?;
        }
        Ok(json!({"path": file}))
    }

    /// The color at a point of the screen, from a picture of it: sips cuts the pixel out as a bitmap, whose bytes are
    /// the color's.
    fn pixel(&self, params: &Params) -> Result<Value, String> {
        let file = self.file("pixel.png");
        let one = self.file("pixel.bmp");
        let mut asked = Params::new();
        asked.insert("path".into(), file.to_string_lossy().into());
        self.picture(&asked)?;
        let size = run(clean("sips").args(["-g", "pixelWidth", "-g", "pixelHeight"]).arg(&file))?;
        let mut sizes = size.split_whitespace().filter_map(|word| word.parse::<f64>().ok());
        let mut place = |index: usize| {
            let share = params["point"][index].as_f64()? / params["screen"][index].as_f64()?;
            let size = sizes.next()?;
            Some(((share * size) as i64).clamp(0, size as i64 - 1).to_string())
        };
        let (x, y) = place(0).zip(place(1)).ok_or("The picture has no size.")?;
        run(clean("sips")
            .args(["--cropOffset", &y, &x, "-c", "1", "1", "-s", "format", "bmp"])
            .arg(&file)
            .arg("--out")
            .arg(&one))?;
        let color = bitmap_color(&fs::read(&one).map_err(|error| error.to_string())?);
        let _ = fs::remove_file(&file);
        let _ = fs::remove_file(&one);
        Ok(json!({"color": color.ok_or("The picture could not be read.")?}))
    }
}

/// The first pixel of a bitmap file, which keeps blue first.
fn bitmap_color(bytes: &[u8]) -> Option<String> {
    let start = u32::from_le_bytes(bytes.get(10..14)?.try_into().ok()?) as usize;
    let pixel = bytes.get(start..start + 3)?;
    Some(format!("#{:02x}{:02x}{:02x}", pixel[2], pixel[1], pixel[0]))
}

impl App for Session {
    fn platform(&self) -> &str {
        &self.platform
    }

    fn ask(&self, method: &str, params: Value) -> Result<Value, String> {
        let gone = |_| {
            format!(
                "The app ({}) does not answer. It may have crashed: `logs` shows its last lines. A simulator nobody \
                     used for a while is shut down when others wait for one: `launch` starts it again.",
                self.name
            )
        };
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).map_err(gone)?;
        stream.set_read_timeout(Some(ANSWER_LIMIT)).map_err(gone)?;
        let request = json!({"token": self.token, "method": method, "params": params});
        stream.write_all(format!("{request}\n").as_bytes()).map_err(gone)?;
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).map_err(gone)?;
        let mut answer: Value = serde_json::from_str(&line)
            .map_err(|_| format!("The app ({}) broke off its answer. `logs` shows its last lines.", self.name))?;
        match answer["error"].as_str() {
            Some(message) => Err(message.to_owned()),
            None => Ok(answer["result"].take()),
        }
    }

    fn device(&self, method: &str, params: &Params) -> Result<Value, String> {
        let to = params.get("to").and_then(Value::as_str).unwrap_or_default();
        match (method, self.apksim()) {
            ("screenshot", _) => return self.picture(params),
            ("pixel", _) => return self.pixel(params),
            ("appearance", _) if self.platform == "ios" => drop(simctl(&["ui", &self.device, "appearance", to])?),
            ("appearance", Some(instance)) => {
                self.android(&["ctl", instance, "night", if to == "dark" { "yes" } else { "no" }])?;
            }
            ("appearance", None) => {
                self.adb(&["shell", "cmd", "uimode", "night", if to == "dark" { "yes" } else { "no" }])?;
            }
            ("rotate", Some(instance)) => {
                // A tablet lies on its side when it is not turned.
                let is_tablet = self.start.device.as_deref() == Some("tablet");
                let turn = match to {
                    "portrait" => {
                        if is_tablet {
                            "90"
                        } else {
                            "0"
                        }
                    }
                    "landscape" | "landscape-left" => {
                        if is_tablet {
                            "0"
                        } else {
                            "90"
                        }
                    }
                    "landscape-right" => {
                        if is_tablet {
                            "180"
                        } else {
                            "270"
                        }
                    }
                    _ => return Err("rotate takes portrait, landscape, landscape-left or landscape-right.".into()),
                };
                self.android(&["rotate", instance, turn])?;
            }
            ("rotate", None) => {
                let turn = match to {
                    "portrait" => "0",
                    "landscape" | "landscape-left" => "1",
                    _ => "3",
                };
                self.adb(&["shell", "settings", "put", "system", "accelerometer_rotation", "0"])?;
                self.adb(&["shell", "settings", "put", "system", "user_rotation", turn])?;
            }
            ("relaunch", _) => self.relaunch()?,
            ("leave", Some(_)) => return Err("apksim runs one app alone, so there is nowhere to leave to.".into()),
            ("leave", None) => {
                let wait = Duration::from_secs_f64(params["seconds"].as_f64().unwrap_or(1.).clamp(0., 600.));
                if self.platform == "ios" {
                    simctl(&["launch", &self.device, "com.apple.Preferences"])?;
                    std::thread::sleep(wait);
                    simctl(&["launch", &self.device, IOS_APP])?;
                } else {
                    self.adb(&["shell", "input", "keyevent", "HOME"])?;
                    std::thread::sleep(wait);
                    self.adb(&["shell", "am", "start", "-n", &format!("{ANDROID_APP}/{ANDROID_ACTIVITY}")])?;
                }
            }
            _ => return Err(format!("Unknown command {method}.")),
        }
        Ok(json!({}))
    }
}

// MARK: - Starting

/// Starts the app and waits until it answers.
pub fn launch(root: &Path, launch: &Launch) -> Result<Session, String> {
    let name = launch.name.clone().unwrap_or_else(|| launch.platform.clone());
    if !name.chars().all(|character| character.is_ascii_alphanumeric() || character == '-') {
        return Err("A name takes letters, digits and dashes.".into());
    }
    fs::create_dir_all(folder(root)).map_err(|error| error.to_string())?;
    let mut session = Session {
        platform: launch.platform.clone(),
        device: String::new(),
        title: String::new(),
        port: free_port()?,
        token: token()?,
        shown: HashMap::new(),
        root: root.to_owned(),
        name,
        start: launch.clone(),
    };
    if launch.platform == "ios" {
        start_ios(root, launch, &mut session)?;
    } else {
        start_android(root, launch, &mut session)?;
    }
    session.wait_until_ready()?;
    session.save()?;
    if let Some(url) = &launch.url {
        session.ask("open", json!({"url": url}))?;
    }
    Ok(session)
}

fn start_ios(root: &Path, launch: &Launch, session: &mut Session) -> Result<(), String> {
    let app = root.join(".build/xcode-ios/Build/Products/Debug-iphonesimulator/OpenArc.app");
    build_if_needed(launch, &app.join("OpenArc"), &["Sources", "Core/openarc-core/src"], || {
        Command::new(root.join("build.sh"))
            .arg("ios-build")
            .current_dir(root)
            .stdout(Stdio::from(std::io::stderr()))
            .status()
    })?;
    let list: Value = serde_json::from_str(&simctl(&["list", "-j"])?).map_err(|error| error.to_string())?;
    let kind = launch.device.as_deref().unwrap_or("iPhone 17 Pro");
    let (title, found) = simulator(&list, &mark_of(root, &session.name, "ios"), kind, launch.os.as_deref())?;
    session.device = match found {
        Simulator::Made(udid) => udid,
        Simulator::Make { runtime } => simctl(&["create", &title, kind, &runtime])?.trim().to_owned(),
    };
    session.title = title;
    let udid = session.device.clone();
    // One this tool started before has all of it, and every start of the app would wait for it again.
    let ready = session.file("ready");
    if !is_booted(&list, &udid) || fs::read_to_string(&ready).ok().as_deref() != Some(&*udid) {
        // It waits while too many simulators run on this Mac, and says so.
        let mut slot = clean("python3");
        slot.envs(LIMITS.iter().filter_map(|name| Some((name, std::env::var_os(name)?))));
        let started = slot.arg(root.join("script/build_slot.py")).args(["--sim", &udid]).status();
        if !started.is_ok_and(|status| status.success()) {
            return Err(format!("The simulator {} did not start.", session.title));
        }
        for (domain, key, value) in [
            // The on-screen keyboard stays although the Mac has one, and does not explain itself first.
            ("com.apple.keyboard.preferences", "AutomaticMinimizationEnabled", "NO"),
            ("com.apple.keyboard.preferences", "DidShowContinuousPathIntroduction", "YES"),
        ] {
            simctl(&["spawn", &udid, "defaults", "write", domain, key, "-bool", value])?;
        }
        fs::write(&ready, &udid).map_err(|error| error.to_string())?;
    }
    if launch.fresh {
        // Nothing to remove the first time.
        let _ = simctl(&["uninstall", &udid, IOS_APP]);
        // The account and the settings outlive the app there.
        simctl(&["keychain", &udid, "reset"])?;
    }
    simctl(&["install", &udid, &app.to_string_lossy()])?;
    // The system's question stands in a process no check reaches.
    simctl(&["privacy", &udid, "grant", "photos-add", IOS_APP])?;
    let _ = fs::remove_file(session.file("log"));
    session.open_ios()
}

/// Whether `simctl list -j` says the simulator runs.
fn is_booted(list: &Value, udid: &str) -> bool {
    let devices = list["devices"].as_object().into_iter().flat_map(|runtimes| runtimes.values());
    devices.filter_map(Value::as_array).flatten().any(|device| device["udid"] == udid && device["state"] == "Booted")
}

enum Simulator {
    Made(String),
    Make { runtime: String },
}

/// The session's own simulator of a kind, so that nobody else's is ever touched: its title, and it or what to make
/// it with. The newest iOS wins unless one is named.
fn simulator(list: &Value, mark: &str, kind: &str, os: Option<&str>) -> Result<(String, Simulator), String> {
    let mut runtimes: Vec<(&Value, Vec<u32>)> = list["runtimes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|runtime| runtime["platform"] == "iOS" && runtime["isAvailable"] == true)
        .filter(|runtime| {
            runtime["supportedDeviceTypes"].as_array().into_iter().flatten().any(|device| device["name"] == kind)
        })
        .map(|runtime| {
            let version = runtime["version"].as_str().unwrap_or_default();
            (runtime, version.split('.').filter_map(|part| part.parse().ok()).collect())
        })
        .collect();
    if let Some(os) = os {
        runtimes.retain(|(runtime, _)| {
            let version = runtime["version"].as_str().unwrap_or_default();
            version == os || version.starts_with(&format!("{os}."))
        });
    }
    let (runtime, _) = runtimes.into_iter().max_by(|one, other| one.1.cmp(&other.1)).ok_or_else(|| {
        format!("No simulator runtime has {kind}{}.", os.map(|os| format!(" on iOS {os}")).unwrap_or_default())
    })?;
    let title = format!("OpenArc UI {mark} / {kind} {}", runtime["version"].as_str().unwrap_or_default());
    let identifier = runtime["identifier"].as_str().unwrap_or_default();
    let made = list["devices"][identifier].as_array().into_iter().flatten().find(|device| device["name"] == *title);
    Ok(match made.and_then(|device| device["udid"].as_str()) {
        Some(udid) => (title, Simulator::Made(udid.to_owned())),
        None => (title, Simulator::Make { runtime: identifier.to_owned() }),
    })
}

fn start_android(root: &Path, launch: &Launch, session: &mut Session) -> Result<(), String> {
    let app = root.join("Android/app/build/outputs/apk/debug/app-debug.apk");
    build_if_needed(launch, &app, &["Android", "Core/openarc-core/src"], || {
        let script = root.join("script/android.sh");
        let made = Command::new(&script).arg("core").stdout(Stdio::from(std::io::stderr())).status()?;
        if made.success() {
            Command::new(&script).arg("build").stdout(Stdio::from(std::io::stderr())).status()
        } else {
            Ok(made)
        }
    })?;
    let device = launch.device.as_deref().unwrap_or("phone");
    if let Some(serial) = device.strip_prefix("adb:") {
        session.device = device.to_owned();
        session.title = serial.to_owned();
        session.adb(&["install", "-r", &app.to_string_lossy()])?;
        if launch.fresh {
            session.adb(&["shell", "pm", "clear", ANDROID_APP])?;
        }
        let port = format!("tcp:{}", session.port);
        session.adb(&["forward", &port, &port])?;
    } else {
        let instance = format!("openarc-ui-{}-{}", mark(root), session.name);
        session.title = format!("apksim {device}, {instance}");
        session.device = format!("apksim:{instance}");
        let _ = fs::remove_file(session.file("log"));
    }
    session.open_android(launch.fresh)
}

/// Builds when asked or when there is nothing to run, and says when what runs is older than the sources.
fn build_if_needed(
    launch: &Launch,
    product: &Path,
    sources: &[&str],
    build: impl Fn() -> std::io::Result<std::process::ExitStatus>,
) -> Result<(), String> {
    if !launch.build
        && let Ok(built) = fs::metadata(product).and_then(|data| data.modified())
    {
        if let Some(newer) = sources.iter().find_map(|folder| newer_than(Path::new(folder), built)) {
            eprintln!("note: {} changed after this build; add --build to run it.", newer.display());
        }
        return Ok(());
    }
    match build() {
        Ok(status) if status.success() => Ok(()),
        Ok(_) => Err("The build failed.".into()),
        Err(error) => Err(format!("The build did not start: {error}.")),
    }
}

fn newer_than(folder: &Path, time: SystemTime) -> Option<PathBuf> {
    for entry in fs::read_dir(folder).ok()?.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        if ["build", ".gradle", ".kotlin", "Generated"].iter().any(|skipped| name == *skipped) {
            continue;
        }
        if path.is_dir() {
            if let Some(newer) = newer_than(&path, time) {
                return Some(newer);
            }
        } else if path
            .extension()
            .is_some_and(|kind| ["swift", "kt", "rs", "h", "m", "mm"].iter().any(|one| kind == *one))
            && entry.metadata().and_then(|data| data.modified()).is_ok_and(|changed| changed > time)
        {
            return Some(path);
        }
    }
    None
}

// MARK: - Tools

/// A session's mark in the name of its simulator: the checkout's, with the session's own name where it has one.
fn mark_of(root: &Path, name: &str, platform: &str) -> String {
    if name == platform { mark(root) } else { format!("{} {name}", mark(root)) }
}

/// A checkout's mark in the names of its devices.
fn mark(root: &Path) -> String {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in root.to_string_lossy().bytes() {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
    }
    format!("{:06x}", hash & 0xff_ffff)
}

fn free_port() -> Result<u16, String> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|error| error.to_string())?;
    listener.local_addr().map(|address| address.port()).map_err(|error| error.to_string())
}

/// Any program on this machine can reach the port; only one that knows the token is answered.
fn token() -> Result<String, String> {
    let mut bytes = [0_u8; 16];
    let mut random = fs::File::open("/dev/urandom").map_err(|error| error.to_string())?;
    std::io::Read::read_exact(&mut random, &mut bytes).map_err(|error| error.to_string())?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn adb_path() -> PathBuf {
    let home = std::env::var("ANDROID_HOME").map_or_else(
        |_| PathBuf::from(std::env::var("HOME").unwrap_or_default()).join("Library/Android/sdk"),
        PathBuf::from,
    );
    home.join("platform-tools/adb")
}

fn clean(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut command = Command::new(program);
    command.env_clear();
    for name in PASSED {
        if let Ok(value) = std::env::var(name) {
            command.env(name, value);
        }
    }
    command
}

fn simctl(arguments: &[&str]) -> Result<String, String> {
    run(clean("xcrun").arg("simctl").args(arguments))
}

/// What the program printed; its complaint when it failed.
fn run(command: &mut Command) -> Result<String, String> {
    let name = command.get_program().to_string_lossy().into_owned();
    let done = command.stdin(Stdio::null()).output().map_err(|error| format!("{name} did not start: {error}."))?;
    let printed = String::from_utf8_lossy(&done.stdout).into_owned();
    if done.status.success() {
        return Ok(printed);
    }
    let complaint = String::from_utf8_lossy(&done.stderr).trim().to_owned();
    Err(if complaint.is_empty() { format!("{name} failed: {}", printed.trim()) } else { complaint })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        line.split(' ').map(str::to_owned).collect()
    }

    #[test]
    fn launch_reads_its_options() {
        let launch = Launch::parse(&words("ios --as pad --os 26.5 --fresh -- -flag YES")).unwrap();
        assert_eq!((launch.platform.as_str(), launch.name.as_deref()), ("ios", Some("pad")));
        assert!(launch.fresh && !launch.build);
        assert_eq!(launch.arguments, ["-flag", "YES"]);
        assert_eq!(Launch::parse(&words("--fresh")).unwrap_err(), "launch needs ios or android.");
        assert!(Launch::parse(&words("android --lang de")).is_err());
    }

    #[test]
    fn a_bitmap_keeps_blue_first() {
        let mut bytes = vec![0; 54];
        bytes[10] = 54;
        bytes.extend([0xff, 0x90, 0x1e, 0]);
        assert_eq!(bitmap_color(&bytes).as_deref(), Some("#1e90ff"));
        assert_eq!(bitmap_color(&bytes[..55]), None);
    }

    #[test]
    fn a_checkout_takes_only_its_own_simulator_on_the_newest_system() {
        let phone = json!([{"name": "iPhone 17 Pro"}]);
        let root = Path::new("/checkout");
        let mark = mark_of(root, "ios", "ios");
        let title = format!("OpenArc UI {mark} / iPhone 17 Pro 27.10");
        assert_eq!(mark_of(root, "pad", "ios"), format!("{mark} pad"));
        let list = json!({
            "runtimes": [
                {"platform": "iOS", "isAvailable": true, "version": "27.9", "identifier": "a", "supportedDeviceTypes": phone},
                {"platform": "iOS", "isAvailable": true, "version": "27.10", "identifier": "b", "supportedDeviceTypes": phone},
                {"platform": "iOS", "isAvailable": false, "version": "28.0", "identifier": "c", "supportedDeviceTypes": phone},
                {"platform": "watchOS", "isAvailable": true, "version": "29.0", "identifier": "d"},
            ],
            "devices": {"b": [{"name": "iPhone 17 Pro", "udid": "theirs"}, {"name": title, "udid": "ours", "state": "Booted"}]},
        });
        let (name, found) = simulator(&list, &mark, "iPhone 17 Pro", None).unwrap();
        assert_eq!(name, title);
        assert!(matches!(found, Simulator::Made(udid) if udid == "ours"));
        assert!(is_booted(&list, "ours") && !is_booted(&list, "theirs"));
        let (_, found) = simulator(&list, &mark, "iPhone 17 Pro", Some("27.9")).unwrap();
        assert!(matches!(found, Simulator::Make { runtime } if runtime == "a"));
        assert!(simulator(&list, &mark, "iPad", None).is_err());
    }

    #[test]
    fn a_session_survives_its_file() {
        let root = std::env::temp_dir().join(format!("openarc-mobile-ui-{}", std::process::id()));
        assert!(session(&root, None).unwrap_err().starts_with("No app runs."));
        let mut one = Session {
            name: "android".into(),
            platform: "android".into(),
            device: "udid".into(),
            title: "iPhone".into(),
            port: 4000,
            token: "secret".into(),
            shown: HashMap::from([("u1".into(), ("button".into(), "New Tab".into()))]),
            root: root.clone(),
            start: Launch {
                platform: "android".into(),
                device: Some("tablet".into()),
                arguments: vec!["-flag".into()],
                ..Launch::default()
            },
        };
        one.save().unwrap();
        assert_eq!(session(&root, None), Ok(one.clone()));
        one.name = "pad".into();
        one.save().unwrap();
        assert_eq!(session(&root, None).unwrap_err(), "Several apps run: android, pad. Name one: --on android");
        assert_eq!(session(&root, Some("pad")), Ok(one));
        fs::remove_dir_all(root).unwrap();
    }
}
