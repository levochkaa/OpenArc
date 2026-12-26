//! OpenArc's own interface as an agent reads and names it (`openarc ui`): an outline of each window's controls in
//! the form a page's outline has, so `report` cuts it and tells what changed the same way; the controls a command
//! names; and what only a person may press. The shell reads its windows and gives the input.

use super::report;

/// Roles that can be acted on: a control of one has a ref.
const INTERACTIVE: [&str; 16] = [
    "button",
    "checkbox",
    "combobox",
    "link",
    "menuitem",
    "option",
    "radio",
    "row",
    "searchbox",
    "slider",
    "spinbutton",
    "splitter",
    "switch",
    "tab",
    "textbox",
    "treeitem",
];
/// Roles that say nothing by themselves: without a name, a ref or a value they are left out and what is in them
/// moves up.
const SILENT: [&str; 4] = ["group", "generic", "label", "scrollview"];
/// The roles a target may start with, as in `button "New Tab"`.
const OTHER_NAMED: [&str; 14] = [
    "cell",
    "dialog",
    "group",
    "heading",
    "image",
    "label",
    "menu",
    "scrollview",
    "status",
    "table",
    "tablist",
    "toolbar",
    "tooltip",
    "window",
];

/// Ids of controls that take only a person's own click or key, by the start of the id. The components mark
/// themselves too (GPUI's `person_only`); this list holds when a component forgets to.
const PERSON_ONLY: [&str; 14] = [
    // The questions the chat's agent asks before it acts.
    "browser.chat.answer",
    "browser.chat.question",
    // Which programs may control the browser.
    "browser.settings.agent-",
    // Passwords, cards and keys.
    "browser.password-prompt",
    "browser.form.",
    "browser.settings.password.",
    "browser.settings.cards",
    "browser.settings.addresses",
    "browser.settings.dictation-key",
    // What a site may use.
    "browser.site-permission",
    // Accounts.
    "browser.settings.account.",
    "browser.settings.max.sign-in",
    "browser.settings.chat.sign",
    "browser.chat.sign-in",
];

/// Whether only a person may act on the control with this id.
pub fn is_person_only(id: &str) -> bool {
    PERSON_ONLY.iter().any(|prefix| id.starts_with(prefix))
}

/// Why a command stopped at a control kept for the person.
pub fn person_only_refusal(control: &str) -> String {
    format!("{control} is for the person only: it approves, signs in or changes what agents may do. Ask them to do it.")
}

/// Accessibility's role as the outline writes it.
pub fn role_name(role: &str) -> String {
    match role {
        "TextInput" | "MultilineTextInput" | "TextRun" => "textbox".to_owned(),
        "SearchInput" => "searchbox".to_owned(),
        "RadioButton" => "radio".to_owned(),
        "GenericContainer" | "Unknown" => "generic".to_owned(),
        "ListBoxOption" => "option".to_owned(),
        "MenuItemCheckBox" | "MenuItemRadio" => "menuitem".to_owned(),
        "ToggleButton" | "DefaultButton" => "button".to_owned(),
        "SpinButton" => "spinbutton".to_owned(),
        "EditableComboBox" => "combobox".to_owned(),
        other => other.to_lowercase(),
    }
}

/// A control, or something that frames controls, in a window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UiControl {
    /// How deep it is in its window; what it holds follows it, one deeper.
    pub depth: usize,
    pub role: String,
    pub name: String,
    /// The constant id the shell gives it, the same in every language and on every platform.
    pub id: String,
    /// `u3`, for what can be acted on.
    pub reference: String,
    pub value: Option<String>,
    /// `checked`, `selected`, `expanded`, `collapsed`, `disabled`, `focused`.
    pub states: Vec<&'static str>,
    /// Whether it takes only the person's own input.
    pub person_only: bool,
    /// Whether its containers scroll or clip it away.
    pub offscreen: bool,
}

impl UiControl {
    pub fn is_interactive_role(role: &str) -> bool {
        INTERACTIVE.contains(&role)
    }

    /// The control as messages name it: `button "New Tab" (u3)`.
    pub fn title(&self) -> String {
        let mut title = self.role.clone();
        if !self.name.is_empty() {
            title += &format!(" \"{}\"", one_line(&self.name));
        } else if !self.id.is_empty() {
            title += &format!(" {}", self.id);
        }
        if !self.reference.is_empty() {
            title += &format!(" (@{})", self.reference);
        }
        title
    }

    fn line(&self, depth: usize, ids: bool) -> String {
        let mut line = format!("{}- {}", "  ".repeat(depth), self.role);
        if !self.name.is_empty() {
            line += &format!(" \"{}\"", one_line(&self.name));
        }
        if !self.reference.is_empty() {
            line += &format!(" [ref={}]", self.reference);
        }
        if ids && !self.id.is_empty() {
            line += &format!(" [id={}]", self.id);
        }
        if let Some(value) = &self.value {
            line += &format!(" value=\"{}\"", one_line(value));
        }
        for state in &self.states {
            line += &format!(" [{state}]");
        }
        if self.person_only {
            line += " [person only]";
        }
        if self.offscreen {
            line += " [offscreen]";
        }
        line
    }
}

/// A name or value on one line, cut where it stops telling anything.
fn one_line(text: &str) -> String {
    const LIMIT: usize = 160;
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(LIMIT) {
        Some((end, _)) => format!("{}…", &line[..end]),
        None => line,
    }
}

/// A window and its controls, in the order the window draws them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UiWindow {
    /// `w1`.
    pub reference: String,
    pub title: String,
    pub front: bool,
    pub controls: Vec<UiControl>,
}

/// The windows as an outline, front first. `interactive` leaves out what can't be acted on, `ids` adds the constant
/// ids.
pub fn outline(windows: &[UiWindow], interactive: bool, ids: bool) -> String {
    let mut lines = Vec::new();
    for window in windows {
        let front = if window.front { " [front]" } else { "" };
        lines.push(format!("- window \"{}\" [ref={}]{front}", one_line(&window.title), window.reference));
        // The depths of the controls that left a line, to indent by what is shown.
        let mut shown: Vec<usize> = Vec::new();
        for (index, control) in window.controls.iter().enumerate() {
            while shown.last().is_some_and(|depth| *depth >= control.depth) {
                shown.pop();
            }
            let frames = ["dialog", "heading", "menu"].contains(&control.role.as_str());
            let says = !control.name.is_empty() || control.value.is_some();
            let keep = if !control.reference.is_empty() {
                true
            } else if interactive {
                frames && says
            } else {
                says && !repeats(control, window.controls.get(index + 1)) || !SILENT.contains(&control.role.as_str())
            };
            if keep {
                lines.push(control.line(shown.len() + 1, ids));
                shown.push(control.depth);
            }
        }
    }
    lines.join("\n")
}

/// Whether a silent container only repeats the name of the control in it.
fn repeats(control: &UiControl, next: Option<&UiControl>) -> bool {
    SILENT.contains(&control.role.as_str())
        && control.value.is_none()
        && next.is_some_and(|next| next.depth == control.depth + 1 && next.name == control.name)
}

/// The controls whose line, id or value holds `query`, under their windows.
pub fn found(windows: &[UiWindow], query: &str) -> String {
    let query = query.to_lowercase();
    let windows: Vec<UiWindow> = windows
        .iter()
        .filter_map(|window| {
            let controls: Vec<UiControl> = window
                .controls
                .iter()
                .filter(|control| control.line(0, true).to_lowercase().contains(&query))
                .map(|control| UiControl { depth: 0, ..control.clone() })
                .collect();
            (!controls.is_empty()).then(|| UiWindow { controls, ..window.clone() })
        })
        .collect();
    outline(&windows, false, true)
}

/// What a command names.
#[derive(Clone, Debug, PartialEq)]
pub enum UiTarget {
    /// `@u3`
    Reference(String),
    /// `browser.sidebar.new-tab`, or how it starts: `browser.sidebar.close-tab.*`
    Id(String),
    /// `browser.sidebar.select-space.* "Work"`, `browser.folder-preview.row "Work"`: the one of that name among those.
    IdNamed { id: String, name: String },
    /// `button "New Tab"`, or a name alone.
    Named { role: Option<String>, name: String },
}

impl UiTarget {
    pub fn parse(text: &str) -> Result<Self, String> {
        let text = text.trim();
        if text.is_empty() {
            return Err("Name a control: @u3 from `openarc ui snapshot`, its id, or a role and a name.".into());
        }
        if let Some(reference) = text.strip_prefix('@') {
            return Ok(Self::Reference(reference.to_owned()));
        }
        let unquoted = |text: &str| -> String {
            let text = text.trim();
            text.strip_prefix('"').and_then(|text| text.strip_suffix('"')).unwrap_or(text).to_owned()
        };
        if let Some((role, name)) = text.split_once(char::is_whitespace)
            && is_role(role)
        {
            return Ok(Self::Named { role: Some(role.to_owned()), name: unquoted(name) });
        }
        if is_role(text) {
            return Ok(Self::Named { role: Some(text.to_owned()), name: String::new() });
        }
        if let Some((id, name)) = text.split_once(' ')
            && (id.ends_with(".*") || id.contains('.') && name.starts_with('"') && !id.starts_with('"'))
        {
            return Ok(Self::IdNamed { id: id.to_owned(), name: unquoted(name) });
        }
        if !text.starts_with('"') && !text.contains(char::is_whitespace) && text.contains(['.', '-']) {
            return Ok(Self::Id(text.to_owned()));
        }
        Ok(Self::Named { role: None, name: unquoted(text) })
    }

    fn matches(&self, control: &UiControl) -> bool {
        match self {
            Self::Reference(reference) => control.reference == *reference,
            // A name can look like an id: a site's host.
            Self::Id(id) => match id.strip_suffix('*') {
                Some(start) => control.id.starts_with(start),
                None => control.id == *id || control.name == *id,
            },
            Self::IdNamed { id, name } => {
                control.name == *name
                    && match id.strip_suffix('*') {
                        Some(start) => control.id.starts_with(start),
                        None => control.id == *id,
                    }
            }
            Self::Named { role, name } => {
                role.as_ref().is_none_or(|role| control.role == *role) && (name.is_empty() || control.name == *name)
            }
        }
    }

    /// As `matches`, for a name whose case or end differs from what was typed.
    fn nearly_matches(&self, control: &UiControl) -> bool {
        match self {
            Self::Named { role, name } => {
                role.as_ref().is_none_or(|role| control.role == *role)
                    && control.name.to_lowercase().starts_with(&name.to_lowercase())
            }
            Self::Reference(_) | Self::Id(_) | Self::IdNamed { .. } => false,
        }
    }
}

fn is_role(text: &str) -> bool {
    INTERACTIVE.contains(&text) || OTHER_NAMED.contains(&text)
}

/// Where the control a target names is: its window's index and its own. The front window with a match wins; several
/// matches in it are refused with their refs, as a guess could press the wrong one, unless one alone is in view.
pub fn locate(windows: &[UiWindow], target: &UiTarget) -> Result<(usize, usize), String> {
    for exact in [true, false] {
        for (window_index, window) in windows.iter().enumerate() {
            let matched: Vec<usize> = window
                .controls
                .iter()
                .enumerate()
                .filter(|(_, control)| if exact { target.matches(control) } else { target.nearly_matches(control) })
                .map(|(index, _)| index)
                .collect();
            // A label around a control of the same name is not a second match.
            let acting: Vec<usize> =
                matched.iter().copied().filter(|&index| !window.controls[index].reference.is_empty()).collect();
            let matched = if acting.is_empty() { matched } else { acting };
            // The neighboring Spaces hold controls of the same names, scrolled out of view: the one shown is meant.
            let shown: Vec<usize> =
                matched.iter().copied().filter(|&index| !window.controls[index].offscreen).collect();
            let matched = if shown.len() == 1 { shown } else { matched };
            match matched.as_slice() {
                [] => {}
                [index] => return Ok((window_index, *index)),
                several => {
                    let titles: Vec<String> =
                        several.iter().take(8).map(|&index| window.controls[index].title()).collect();
                    let more = if several.len() > titles.len() { ", …" } else { "" };
                    return Err(format!(
                        "{} controls match: {}{more}. Name one by its ref.",
                        several.len(),
                        titles.join(", ")
                    ));
                }
            }
        }
    }
    Err(missing(windows, target))
}

fn missing(windows: &[UiWindow], target: &UiTarget) -> String {
    match target {
        UiTarget::Reference(reference) => {
            format!("@{reference} is gone from the interface. `openarc ui snapshot -i` lists what shows now.")
        }
        UiTarget::Id(id) => {
            let group = id.rsplit_once('.').map_or(id.as_str(), |(group, _)| group);
            let near: Vec<&str> = windows
                .iter()
                .flat_map(|window| &window.controls)
                .map(|control| control.id.as_str())
                .filter(|other| !other.is_empty() && other.starts_with(group))
                .take(6)
                .collect();
            if near.is_empty() {
                format!("No control has the id {id}.")
            } else {
                format!("No control has the id {id}. Near it: {}.", near.join(", "))
            }
        }
        UiTarget::IdNamed { id, name } => format!("No control with an id like {id} is called \"{name}\"."),
        UiTarget::Named { role, name } => {
            let lower = name.to_lowercase();
            let near: Vec<String> = windows
                .iter()
                .flat_map(|window| &window.controls)
                .filter(|control| !control.reference.is_empty() && !lower.is_empty())
                .filter(|control| control.name.to_lowercase().contains(&lower))
                .take(6)
                .map(UiControl::title)
                .collect();
            let what = role.as_deref().unwrap_or("control");
            if near.is_empty() {
                format!("No {what} is called \"{name}\". `openarc ui snapshot -i` lists what shows now.")
            } else {
                format!("No {what} is called \"{name}\". Near it: {}.", near.join(", "))
            }
        }
    }
}

/// Whether the control a ref was handed out for is another one now.
pub fn is_another(then: (&str, &str), now: &UiControl) -> bool {
    report::ref_drifted(then.0.to_owned(), then.1.to_owned(), now.role.clone(), now.name.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn control(depth: usize, role: &str, name: &str, id: &str, reference: &str) -> UiControl {
        UiControl {
            depth,
            role: role.into(),
            name: name.into(),
            id: id.into(),
            reference: reference.into(),
            ..UiControl::default()
        }
    }

    fn windows() -> Vec<UiWindow> {
        vec![
            UiWindow {
                reference: "w2".into(),
                title: "Settings".into(),
                front: true,
                controls: vec![
                    control(0, "group", "", "settings", ""),
                    control(1, "heading", "General", "", ""),
                    control(1, "button", "Close", "settings.close", "u1"),
                    UiControl {
                        person_only: true,
                        ..control(1, "switch", "Agents", "browser.settings.agent-access", "u2")
                    },
                ],
            },
            UiWindow {
                reference: "w1".into(),
                title: "Work".into(),
                front: false,
                controls: vec![
                    control(0, "label", "New Tab", "", ""),
                    control(1, "button", "New Tab", "browser.new-tab", "u3"),
                    control(0, "button", "Close", "browser.tab.close", "u4"),
                    control(0, "button", "Close", "browser.tab.close", "u5"),
                ],
            },
        ]
    }

    #[test]
    fn an_outline_shows_windows_front_first_with_refs() {
        assert_eq!(
            outline(&windows(), false, false),
            "- window \"Settings\" [ref=w2] [front]\n  - heading \"General\"\n  - button \"Close\" [ref=u1]\n  - \
             switch \"Agents\" [ref=u2] [person only]\n- window \"Work\" [ref=w1]\n  - button \"New Tab\" [ref=u3]\n  \
             - button \"Close\" [ref=u4]\n  - button \"Close\" [ref=u5]"
        );
        assert!(outline(&windows(), true, true).contains("- button \"New Tab\" [ref=u3] [id=browser.new-tab]"));
    }

    #[test]
    fn a_report_reads_the_outline() {
        let before = windows();
        let mut after = windows();
        after[1].controls[1].states.push("disabled");
        after[1].controls.pop();
        let report = report::changes(outline(&before, true, false), outline(&after, true, false), 4_000);
        assert_eq!(report, "~ button \"New Tab\" [ref=u3] [disabled]\n- button \"Close\" [ref=u5]");
    }

    #[test]
    fn targets_are_refs_ids_or_names() {
        let named =
            |role: Option<&str>, name: &str| UiTarget::Named { role: role.map(str::to_owned), name: name.to_owned() };
        assert_eq!(UiTarget::parse("@u3"), Ok(UiTarget::Reference("u3".into())));
        assert_eq!(UiTarget::parse("browser.new-tab"), Ok(UiTarget::Id("browser.new-tab".into())));
        assert_eq!(UiTarget::parse("button \"New Tab\""), Ok(named(Some("button"), "New Tab")));
        assert_eq!(UiTarget::parse("button New Tab"), Ok(named(Some("button"), "New Tab")));
        assert_eq!(UiTarget::parse("New Tab"), Ok(named(None, "New Tab")));
        assert_eq!(UiTarget::parse("\"a.b\""), Ok(named(None, "a.b")));
        assert!(UiTarget::parse(" ").is_err());
    }

    #[test]
    fn a_target_is_found_in_the_front_window_first_and_never_guessed() {
        let windows = windows();
        let find = |text: &str| locate(&windows, &UiTarget::parse(text).unwrap());
        assert_eq!(find("Close"), Ok((0, 2)));
        assert_eq!(find("new tab"), Ok((1, 1)));
        assert_eq!(find("New Tab"), Ok((1, 1)));
        let several = find("browser.tab.close").unwrap_err();
        assert!(several.starts_with("2 controls match: button \"Close\" (@u4), button \"Close\" (@u5)."), "{several}");
        let mut spaces = windows.clone();
        spaces[1].controls[2].offscreen = true;
        assert_eq!(locate(&spaces, &UiTarget::parse("browser.tab.close").unwrap()), Ok((1, 3)));
        assert_eq!(locate(&spaces, &UiTarget::parse("browser.tab.clo*").unwrap()), Ok((1, 3)));
        assert!(locate(&spaces, &UiTarget::parse("browser.tabs.*").unwrap()).is_err());
        let name = spaces[1].controls[3].name.clone();
        let named = |name: &str| locate(&spaces, &UiTarget::parse(&format!("browser.tab.* \"{name}\"")).unwrap());
        assert_eq!(named(&name), Ok((1, 3)));
        assert!(named("Another").is_err());
        assert!(find("@u9").unwrap_err().contains("gone"));
        assert!(find("browser.new-window").unwrap_err().contains("browser.new-tab"));
        assert!(find("link Tab").unwrap_err().contains("button \"New Tab\" (@u3)"));
    }

    #[test]
    fn approvals_and_secrets_stay_with_the_person() {
        for id in [
            "browser.chat.answer.0",
            "browser.site-permission.allow",
            "browser.password-prompt",
            "browser.form.save",
            "browser.settings.password.copy",
            "browser.settings.account.sign-out",
            "browser.settings.agent-access",
            "browser.settings.agent-auto-approve",
        ] {
            assert!(is_person_only(id), "{id}");
        }
        for id in ["browser.chat.send", "browser.new-tab", "browser.settings.passwords.profile", "browser.site-control"]
        {
            assert!(!is_person_only(id), "{id}");
        }
    }
}
