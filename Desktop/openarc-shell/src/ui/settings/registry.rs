//! Settings by key, for `openarc settings`. The panes themselves are the list: while [`collect`] renders them,
//! unseen, every switch and pop-up button notes its id, title, value and what it does when pressed, so a setting
//! Settings shows has a key and one it does not show has none. A key is the control's id without its
//! `browser.settings.`, the same in every language.

use std::{cell::RefCell, rc::Rc};

use gpui::{App, AppContext as _, SharedString, Window, WindowHandle};
use openarc_core::agent::ui::is_person_only;
use serde_json::{Value, json};

use super::{Colors, Pane, SettingsWindow};
use crate::ui::window::BrowserWindow;

pub(super) type Toggle = Rc<dyn Fn(bool, &mut Window, &mut App)>;
pub(super) type Choose = Rc<dyn Fn(usize, &mut Window, &mut App)>;

const ID_PREFIX: &str = "browser.settings.";
/// Pop-ups that pick what a pane shows, not a setting, and the link routes' rows, which share one id.
const NOT_SETTINGS: [&str; 5] = [
    "browser.settings.profile-settings.profile",
    "browser.settings.passwords.profile",
    "browser.settings.site-search.import",
    "browser.settings.link-routes.match",
    "browser.settings.link-routes.destination",
];
/// Settings that may ask before they apply, so Settings opens for the question.
const ASKS: [&str; 1] = ["engine"];

enum Control {
    Switch { on: bool, toggle: Toggle },
    Choice { titles: Vec<String>, values: Vec<String>, selected: Option<usize>, choose: Choose },
}

pub(crate) struct Setting {
    pub key: String,
    title: String,
    pane: Pane,
    enabled: bool,
    pub person_only: bool,
    control: Control,
}

thread_local! {
    /// The pane being read and what it holds so far.
    static COLLECTING: RefCell<Option<(Pane, Vec<Setting>)>> = const { RefCell::new(None) };
}

/// Whether the panes are being read, not shown: they then leave the keychain alone.
pub(super) fn collecting() -> bool {
    COLLECTING.with_borrow(Option::is_some)
}

fn note(id: &SharedString, title: &SharedString, enabled: bool, control: impl FnOnce() -> Control) {
    COLLECTING.with_borrow_mut(|collecting| {
        let Some((pane, settings)) = collecting else { return };
        let Some(key) = id.strip_prefix(ID_PREFIX).filter(|_| !NOT_SETTINGS.contains(&id.as_ref())) else { return };
        settings.push(Setting {
            key: key.to_owned(),
            title: title.to_string(),
            pane: *pane,
            enabled,
            person_only: is_person_only(id),
            control: control(),
        });
    });
}

pub(super) fn note_switch(id: &SharedString, title: &SharedString, on: bool, enabled: bool, toggle: &Toggle) {
    note(id, title, enabled, || Control::Switch { on, toggle: toggle.clone() });
}

pub(super) fn note_choice(
    id: &SharedString,
    title: &SharedString,
    titles: &[String],
    selected: Option<usize>,
    enabled: bool,
    choose: &Choose,
) {
    note(id, title, enabled, || Control::Choice {
        titles: titles.to_vec(),
        values: Vec::new(),
        selected,
        choose: choose.clone(),
    });
}

/// The stored values of the pop-up noted last, which read the same in every language.
pub(super) fn note_values(id: &str, stored: &[String]) {
    COLLECTING.with_borrow_mut(|collecting| {
        let Some(setting) = collecting.as_mut().and_then(|(_, settings)| settings.last_mut()) else { return };
        if let Control::Choice { values, .. } = &mut setting.control
            && setting.key == id
        {
            *values = stored.to_vec();
        }
    });
}

impl Control {
    /// What `settings set` takes for a choice: its stored value, or its title where it has none.
    fn choices(&self) -> Vec<&str> {
        match self {
            Self::Switch { .. } => vec!["on", "off"],
            Self::Choice { titles, values, .. } => titles
                .iter()
                .enumerate()
                .map(|(index, title)| values.get(index).filter(|value| !value.is_empty()).unwrap_or(title).as_str())
                .collect(),
        }
    }

    fn value(&self) -> Option<&str> {
        match self {
            Self::Switch { on, .. } => Some(if *on { "on" } else { "off" }),
            Self::Choice { selected, .. } => self.choices().get((*selected)?).copied(),
        }
    }

    /// The place among [`Self::choices`] of what the person or agent wrote.
    fn position(&self, wanted: &str) -> Option<usize> {
        let same = |text: &str| text.to_lowercase() == wanted.to_lowercase();
        match self {
            Self::Switch { .. } => match wanted.to_lowercase().as_str() {
                "on" | "true" | "yes" | "1" => Some(0),
                "off" | "false" | "no" | "0" => Some(1),
                _ => None,
            },
            Self::Choice { titles, .. } => {
                self.choices().into_iter().position(same).or_else(|| titles.iter().position(|title| same(title)))
            }
        }
    }
}

impl Setting {
    pub fn describe(&self) -> Value {
        json!({
            "key": self.key,
            "value": self.control.value(),
            "type": match self.control { Control::Switch { .. } => "switch", Control::Choice { .. } => "choice" },
            "choices": self.control.choices(),
            "title": self.title,
            "pane": self.pane.id(),
            "personOnly": self.person_only,
            "enabled": self.enabled,
        })
    }

    fn holds(&self, words: &str) -> bool {
        let words = words.to_lowercase();
        [self.key.as_str(), &self.title, &self.pane.title()].iter().any(|text| text.to_lowercase().contains(&words))
    }
}

/// Every setting the panes show now, as the front window's Settings would. The view they belong to has to outlive
/// them: some of what they do goes to it.
fn collect(owner: WindowHandle<BrowserWindow>, cx: &mut App) -> Option<(gpui::Entity<SettingsWindow>, Vec<Setting>)> {
    let (window_profile, active_profile) =
        (super::super::window::windows::front_profile(cx), super::super::window::windows::front_page_profile(cx));
    gpui::AnyWindowHandle::from(owner)
        .update(cx, |_, window, cx| {
            let view =
                cx.new(|cx| SettingsWindow::unshown(Pane::General, window_profile, Some(owner), active_profile, cx));
            let colors = Colors::new(window);
            let mut settings = Vec::new();
            for pane in Pane::available() {
                COLLECTING.set(Some((pane, Vec::new())));
                view.update(cx, |view, cx| drop(view.sections(pane, &colors, window, cx)));
                settings.extend(COLLECTING.take().map(|(_, settings)| settings).unwrap_or_default());
            }
            (view, settings)
        })
        .ok()
}

fn read(
    owner: WindowHandle<BrowserWindow>,
    cx: &mut App,
) -> Result<(gpui::Entity<SettingsWindow>, Vec<Setting>), String> {
    collect(owner, cx).ok_or_else(|| "The window closed.".to_owned())
}

/// The settings whose key, title or pane holds `words`, or all.
pub(crate) fn list(owner: WindowHandle<BrowserWindow>, words: Option<&str>, cx: &mut App) -> Result<Value, String> {
    let (_view, settings) = read(owner, cx)?;
    let shown: Vec<Value> = settings
        .iter()
        .filter(|setting| words.is_none_or(|words| setting.holds(words)))
        .map(Setting::describe)
        .collect();
    Ok(json!({"settings": shown}))
}

fn named<'a>(settings: &'a [Setting], key: &str) -> Result<&'a Setting, String> {
    let bare = key.strip_prefix(ID_PREFIX).unwrap_or(key);
    if let Some(setting) = settings.iter().find(|setting| setting.key == bare) {
        return Ok(setting);
    }
    let near: Vec<&str> =
        settings.iter().filter(|setting| setting.holds(bare)).map(|setting| setting.key.as_str()).take(6).collect();
    Err(if near.is_empty() {
        format!("No setting {key}. `openarc settings list` shows them; what has no key is in Settings: openarc ui.")
    } else {
        format!("No setting {key}. Did you mean {}?", near.join(", "))
    })
}

pub(crate) fn get(owner: WindowHandle<BrowserWindow>, key: &str, cx: &mut App) -> Result<Value, String> {
    let (_view, settings) = read(owner, cx)?;
    named(&settings, key).map(Setting::describe)
}

/// Does what the setting's control does when a person changes it, and answers with what it shows then and `was`.
/// `protects` is off only in a check's own copy.
pub(crate) fn set(
    owner: WindowHandle<BrowserWindow>,
    key: &str,
    value: &str,
    protects: bool,
    cx: &mut App,
) -> Result<Value, String> {
    let (view, settings) = read(owner, cx)?;
    let setting = named(&settings, key)?;
    if setting.person_only && protects {
        return Err(openarc_core::agent::ui::person_only_refusal(&format!("\"{}\"", setting.title)));
    }
    if !setting.enabled {
        return Err(format!("\"{}\" can't be changed here.", setting.title));
    }
    let position = setting
        .control
        .position(value)
        .ok_or_else(|| format!("{} takes {}, not {value}.", setting.key, setting.control.choices().join(", ")))?;
    let was = setting.control.value().map(str::to_owned);
    if setting.control.choices().get(position).copied() != was.as_deref() {
        let window = if ASKS.contains(&setting.key.as_str()) {
            super::open(Some(setting.pane), cx);
            super::window(cx).map(gpui::AnyWindowHandle::from)
        } else {
            Some(owner.into())
        };
        let window = window.ok_or("Settings could not open.")?;
        window
            .update(cx, |_, window, cx| match &setting.control {
                Control::Switch { toggle, .. } => toggle(position == 0, window, cx),
                Control::Choice { choose, .. } => choose(position, window, cx),
            })
            .map_err(|_| "The window closed.".to_owned())?;
    }
    drop(view);
    let mut now = get(owner, key, cx)?;
    now["was"] = was.into();
    Ok(now)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choice(values: &[&str]) -> Control {
        Control::Choice {
            titles: vec!["Слева".into(), "Справа".into()],
            values: values.iter().map(|value| (*value).to_owned()).collect(),
            selected: Some(1),
            choose: Rc::new(|_, _, _| {}),
        }
    }

    #[test]
    fn choices_go_by_their_stored_values_and_by_title_too() {
        let stored = choice(&["left", "right"]);
        assert_eq!(stored.choices(), ["left", "right"]);
        assert_eq!(stored.value(), Some("right"));
        assert_eq!(stored.position("LEFT"), Some(0));
        assert_eq!(stored.position("слева"), Some(0));
        assert_eq!(stored.position("top"), None);
        // One without stored values, and one whose first is the empty default.
        assert_eq!(choice(&[]).value(), Some("Справа"));
        assert_eq!(choice(&["", "right"]).choices(), ["Слева", "right"]);
    }

    #[test]
    fn a_switch_takes_on_and_off() {
        let switch = Control::Switch { on: true, toggle: Rc::new(|_, _, _| {}) };
        assert_eq!(switch.value(), Some("on"));
        assert_eq!(switch.position("off"), Some(1));
        assert_eq!(switch.position("maybe"), None);
    }

    #[test]
    fn only_settings_are_noted_and_what_agents_may_do_is_for_the_person() {
        let toggle: Toggle = Rc::new(|_, _, _| {});
        let note = |id: &'static str| note_switch(&id.into(), &"Title".into(), true, true, &toggle);
        note("browser.settings.unseen");
        COLLECTING.set(Some((Pane::Advanced, Vec::new())));
        for id in
            ["browser.settings.agent-access", "browser.settings.agent-auto-approve", "browser.settings.sounds", "x"]
        {
            note(id);
        }
        let (_, settings) = COLLECTING.take().unwrap();
        let noted: Vec<(&str, bool)> =
            settings.iter().map(|setting| (setting.key.as_str(), setting.person_only)).collect();
        assert_eq!(noted, [("agent-access", true), ("agent-auto-approve", true), ("sounds", false)]);
    }
}
