//! Who is driving the browser: the agent and the app it runs in, named from the programs between the socket's
//! client and the app, so the person sees "Claude Code in Terminal is using OpenArc".

/// Coding agents by the name of their program.
const AGENTS: [(&str, &str); 12] = [
    ("claude", "Claude Code"),
    ("codex", "Codex"),
    ("cursor-agent", "Cursor"),
    ("gemini", "Gemini CLI"),
    ("opencode", "opencode"),
    ("aider", "Aider"),
    ("goose", "Goose"),
    ("amp", "Amp"),
    ("droid", "Factory Droid"),
    ("kimi", "Kimi"),
    ("qwen", "Qwen Code"),
    ("copilot", "GitHub Copilot"),
];

/// Programs that run other programs, never the agent itself (Windows' shells and consoles among them).
const RUNNERS: [&str; 18] = [
    "openarc",
    "zsh",
    "bash",
    "sh",
    "fish",
    "login",
    "node",
    "bun",
    "python3",
    "python",
    "env",
    "tmux",
    "cmd",
    "powershell",
    "pwsh",
    "conhost",
    "openconsole",
    "explorer",
];

/// A program's name from its path, Unix or Windows: the last part, without Windows' `.exe`.
pub(crate) fn program_name(path: &str) -> &str {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    match name.len().checked_sub(4) {
        Some(end) if name.is_char_boundary(end) && name[end..].eq_ignore_ascii_case(".exe") => &name[..end],
        _ => name,
    }
}

fn is_runner(name: &str) -> bool {
    RUNNERS.iter().any(|runner| runner.eq_ignore_ascii_case(name))
}

/// What the person reads: the agent, the app it runs in, or both.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreAgentCaller {
    /// "Claude Code", or `None` when no known agent is among the programs.
    pub agent: Option<String>,
    /// The path of the outermost app bundle among the programs, for its name and icon.
    pub app_path: Option<String>,
    /// The first program that is not the `openarc` tool or a shell, which names a caller with neither.
    pub program: Option<String>,
}

/// The caller from the executable paths from the socket's client outward to the first process without a parent;
/// a program inside an app bundle stops the walk at that app.
#[uniffi::export(name = "core_agent_caller")]
pub fn caller(executables: Vec<String>) -> CoreAgentCaller {
    let mut agent = None;
    let mut app_path = None;
    let mut program = None;
    for path in &executables {
        // The `openarc` tool itself sits in the browser's own bundle, so it never names the app.
        let name = program_name(path);
        if name.eq_ignore_ascii_case("openarc") {
            continue;
        }
        if program.is_none() && !is_runner(name) {
            program = Some(path.clone());
        }
        if let Some(bundle) = app_bundle(path) {
            // An agent's own app (the Codex app, Cursor) names it when no program did.
            app_path = Some(bundle.to_owned());
            break;
        }
        if agent.is_none() {
            agent = agent_name(path);
        }
    }
    CoreAgentCaller { agent, app_path, program }
}

/// The agent a program is: by its name, or for a program kept by version (`…/claude/versions/2.1.3`), by the
/// folder that holds the versions.
fn agent_name(path: &str) -> Option<String> {
    let mut parts = path.rsplit(['/', '\\']);
    parts.next();
    let name = program_name(path).to_lowercase();
    if is_runner(&name) {
        return None;
    }
    let named = |name: &str| {
        AGENTS
            .iter()
            .find(|(program, _)| name == *program || name.starts_with(&format!("{program}-")))
            .map(|(_, title)| (*title).to_owned())
    };
    named(&name).or_else(|| {
        (parts.next() == Some("versions"))
            .then(|| parts.next().map(str::to_lowercase))
            .flatten()
            .and_then(|n| named(&n))
    })
}

/// The outermost `.app` in a path: `/Applications/T3 Code.app/Contents/Frameworks/…` gives `/Applications/T3 Code.app`.
fn app_bundle(path: &str) -> Option<&str> {
    let end = path.find(".app/")?;
    Some(&path[..end + 4])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(paths: &[&str]) -> CoreAgentCaller {
        caller(paths.iter().map(|path| (*path).to_owned()).collect())
    }

    #[test]
    fn an_agent_in_a_terminal() {
        let found = call(&[
            "/Users/me/.local/bin/openarc",
            "/bin/zsh",
            "/Users/me/.local/share/claude/versions/2.3.1",
            "/Users/me/.local/bin/claude",
            "/bin/zsh",
            "/usr/bin/login",
            "/System/Applications/Utilities/Terminal.app/Contents/MacOS/Terminal",
            "/sbin/launchd",
        ]);
        assert_eq!(found.agent.as_deref(), Some("Claude Code"));
        assert_eq!(found.app_path.as_deref(), Some("/System/Applications/Utilities/Terminal.app"));
    }

    #[test]
    fn an_agent_app_names_only_itself() {
        let found =
            call(&["/Applications/Codex.app/Contents/Resources/codex", "/Applications/Codex.app/Contents/MacOS/Codex"]);
        assert_eq!(found.agent, None);
        assert_eq!(found.app_path.as_deref(), Some("/Applications/Codex.app"));
    }

    #[test]
    fn an_agent_in_t3_code() {
        let found = call(&[
            "/Users/me/.local/bin/openarc",
            "/bin/zsh",
            "/Users/me/.local/share/claude/versions/2.1.337",
            "/Applications/T3 Code (Beta).app/Contents/MacOS/T3 Code (Beta)",
        ]);
        assert_eq!(found.agent.as_deref(), Some("Claude Code"));
        assert_eq!(found.app_path.as_deref(), Some("/Applications/T3 Code (Beta).app"));
    }

    #[test]
    fn the_tool_in_the_browser_bundle_is_skipped() {
        let found = call(&[
            "/Applications/OpenArc.app/Contents/Resources/bin/openarc",
            "/Users/me/.local/share/claude/versions/2.1.337",
            "/System/Applications/Utilities/Terminal.app/Contents/MacOS/Terminal",
        ]);
        assert_eq!(found.agent.as_deref(), Some("Claude Code"));
        assert_eq!(found.app_path.as_deref(), Some("/System/Applications/Utilities/Terminal.app"));
    }

    #[test]
    fn an_agent_in_a_windows_terminal() {
        let found = call(&[
            "C:\\Users\\me\\AppData\\Local\\OpenArc\\openarc.exe",
            "C:\\Program Files\\PowerShell\\7\\pwsh.exe",
            "C:\\Users\\me\\.local\\share\\claude\\versions\\2.3.1",
            "C:\\Users\\me\\.local\\bin\\claude.exe",
            "C:\\Windows\\System32\\cmd.exe",
            "C:\\Windows\\explorer.exe",
        ]);
        assert_eq!(found.agent.as_deref(), Some("Claude Code"));
        assert_eq!(found.app_path, None);
        assert_eq!(found.program.as_deref(), Some("C:\\Users\\me\\.local\\share\\claude\\versions\\2.3.1"));
    }

    #[test]
    fn an_agent_on_linux() {
        let found =
            call(&["/opt/openarc/openarc", "/usr/bin/bash", "/home/me/.local/bin/codex", "/usr/bin/gnome-terminal"]);
        assert_eq!(found.agent.as_deref(), Some("Codex"));
        assert_eq!(found.program.as_deref(), Some("/home/me/.local/bin/codex"));
    }

    #[test]
    fn a_plain_shell() {
        assert_eq!(
            call(&["/bin/zsh", "/sbin/launchd"]),
            CoreAgentCaller { agent: None, app_path: None, program: Some("/sbin/launchd".to_owned()) }
        );
    }
}
