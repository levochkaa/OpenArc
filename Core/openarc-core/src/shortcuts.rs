//! Keyboard shortcuts for commands: the user's overrides over the defaults, a newer default giving way to a key
//! the user already gave another command, the command a key runs, conflicts with other commands and with keys
//! the system keeps, and the stored overrides as `JSONEncoder` wrote `[String: BrowserKeyboardShortcut]`. The
//! platform supplies its commands' defaults and draws key caps. Keys compare as Swift compares strings, by
//! canonical equivalence.

use std::collections::HashMap;
use std::sync::Arc;

use crate::bytes::Bytes;
use crate::import::foundation::lowercased;
use crate::sync::json::{self as wire, Format, Json, Keyed, Object};
use crate::sync::text::canonical;

/// `NSEvent.ModifierFlags.deviceIndependentFlagsMask`.
const DEVICE_INDEPENDENT_MODIFIERS: u64 = 0xFFFF_0000;

/// A key equivalent and its modifier flags' raw value.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct CoreShortcut {
    pub key_equivalent: String,
    pub modifiers: u64,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreCommandShortcut {
    pub command: String,
    pub shortcut: CoreShortcut,
}

/// What a shortcut would clash with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreShortcutConflict {
    None,
    /// The command at this position, which already has it.
    Command {
        index: u32,
    },
    /// The reserved key at this position.
    Reserved {
        index: u32,
    },
}

/// The form keys match in: the key lowercased and canonically composed, device-independent modifiers only.
fn matching_key(shortcut: &CoreShortcut) -> (String, u64) {
    (canonical(&lowercased(&shortcut.key_equivalent)).into_owned(), shortcut.modifiers & DEVICE_INDEPENDENT_MODIFIERS)
}

fn same(left: &CoreShortcut, right: &CoreShortcut) -> bool {
    left.modifiers == right.modifiers && canonical(&left.key_equivalent) == canonical(&right.key_equivalent)
}

/// The commands' shortcuts as the user sees them, built once per change of the overrides.
#[derive(uniffi::Object)]
pub struct CoreShortcutTable {
    shortcuts: Vec<CoreShortcut>,
    /// The first command with each key, in the commands' order.
    commands_by_key: HashMap<(String, u64), u32>,
    reserved: HashMap<(String, u64), u32>,
    overridden: Vec<bool>,
}

#[uniffi::export]
impl CoreShortcutTable {
    /// The table for `defaults`, one per command in the platform's order, `overrides` the user set, and the keys
    /// the system keeps.
    #[uniffi::constructor]
    pub fn new(
        defaults: Vec<CoreCommandShortcut>,
        overrides: Vec<CoreCommandShortcut>,
        reserved: Vec<CoreShortcut>,
    ) -> Arc<Self> {
        let override_for: HashMap<String, &CoreShortcut> =
            overrides.iter().map(|item| (canonical(&item.command).into_owned(), &item.shortcut)).collect();
        let shortcuts: Vec<CoreShortcut> = defaults
            .iter()
            .map(|item| {
                if let Some(shortcut) = override_for.get(canonical(&item.command).as_ref()) {
                    return (*shortcut).clone();
                }
                // A default added in a later version yields to a key the user already gave another command.
                let key = matching_key(&item.shortcut);
                let taken = !key.0.is_empty()
                    && overrides.iter().any(|other| {
                        canonical(&other.command) != canonical(&item.command) && matching_key(&other.shortcut) == key
                    });
                if taken { CoreShortcut { key_equivalent: String::new(), modifiers: 0 } } else { item.shortcut.clone() }
            })
            .collect();
        let mut commands_by_key = HashMap::new();
        for (index, shortcut) in shortcuts.iter().enumerate() {
            let key = matching_key(shortcut);
            if !key.0.is_empty() {
                commands_by_key.entry(key).or_insert(index as u32);
            }
        }
        let mut reserved_keys = HashMap::new();
        for (index, shortcut) in reserved.iter().enumerate() {
            reserved_keys.insert(matching_key(shortcut), index as u32);
        }
        let overridden =
            defaults.iter().map(|item| override_for.contains_key(canonical(&item.command).as_ref())).collect();
        Arc::new(Self { shortcuts, commands_by_key, reserved: reserved_keys, overridden })
    }

    /// Every command's shortcut, in the defaults' order; an unassigned one has an empty key.
    pub fn shortcuts(&self) -> Vec<CoreShortcut> {
        self.shortcuts.clone()
    }

    /// Whether the user changed the command's shortcut.
    pub fn is_customized(&self, index: u32) -> bool {
        self.overridden.get(index as usize).copied().unwrap_or(false)
    }

    /// The command a key runs, by position.
    pub fn command(&self, shortcut: CoreShortcut) -> Option<u32> {
        let key = matching_key(&shortcut);
        if key.0.is_empty() {
            return None;
        }
        self.commands_by_key.get(&key).copied()
    }

    /// What `shortcut` would clash with for the command at `excluding`: another command that has it, else a key
    /// the system keeps.
    pub fn conflict(&self, shortcut: CoreShortcut, excluding: Option<u32>) -> CoreShortcutConflict {
        let key = matching_key(&shortcut);
        if key.0.is_empty() {
            return CoreShortcutConflict::None;
        }
        if let Some(index) = self
            .shortcuts
            .iter()
            .enumerate()
            .position(|(index, other)| Some(index as u32) != excluding && matching_key(other) == key)
        {
            return CoreShortcutConflict::Command { index: index as u32 };
        }
        self.reserved.get(&key).map_or(CoreShortcutConflict::None, |&index| CoreShortcutConflict::Reserved { index })
    }
}

/// The override to store for a command set to `shortcut`: none when it is the default.
#[uniffi::export(name = "core_shortcut_override")]
pub fn shortcut_override(shortcut: CoreShortcut, default_shortcut: CoreShortcut) -> Option<CoreShortcut> {
    (!same(&shortcut, &default_shortcut)).then_some(shortcut)
}

/// An unsigned integer as `JSONDecoder` reads `UInt`.
fn unsigned(value: &serde_json::Value) -> wire::Decoded<u64> {
    match value {
        serde_json::Value::Number(number) => {
            if let Some(unsigned) = number.as_u64() {
                return Ok(unsigned);
            }
            match number.as_f64() {
                Some(float) if float.fract() == 0.0 && (0.0..1.844_674_407_370_955_2e19).contains(&float) => {
                    Ok(float as u64)
                }
                _ => wire::error("expected an unsigned integer"),
            }
        }
        _ => wire::error("expected an unsigned integer"),
    }
}

/// The stored overrides of the commands the app knows; none when the data does not decode.
#[uniffi::export(name = "core_shortcut_overrides_read")]
pub fn overrides_read(data: Bytes, commands: Vec<String>) -> Vec<CoreCommandShortcut> {
    let read = || -> wire::Decoded<Vec<(String, CoreShortcut)>> {
        let value = crate::foundation_json::parse(&data, true).ok_or_else(|| wire::DecodeError("not JSON".into()))?;
        let serde_json::Value::Object(map) = &value else { return wire::error("expected an object") };
        map.iter()
            .map(|(command, shortcut)| {
                let fields = Keyed::of(shortcut)?;
                Ok((
                    command.clone(),
                    CoreShortcut {
                        key_equivalent: fields.decode("keyEquivalent", wire::string)?,
                        modifiers: fields.decode("modifiersRawValue", unsigned)?,
                    },
                ))
            })
            .collect()
    };
    let Ok(stored) = read() else { return Vec::new() };
    commands
        .into_iter()
        .filter_map(|command| {
            let shortcut = stored.iter().find(|(key, _)| canonical(key) == canonical(&command))?.1.clone();
            Some(CoreCommandShortcut { command, shortcut })
        })
        .collect()
}

/// The overrides to store, or `None` to remove them when there are none.
#[uniffi::export(name = "core_shortcut_overrides_write")]
pub fn overrides_write(overrides: Vec<CoreCommandShortcut>) -> Option<Bytes> {
    if overrides.is_empty() {
        return None;
    }
    let mut object = Object::new();
    for item in &overrides {
        object.set(
            &item.command,
            Object::new()
                .put("keyEquivalent", Json::string(&item.shortcut.key_equivalent))
                .put("modifiersRawValue", Json::UInt(item.shortcut.modifiers))
                .build(),
        );
    }
    object.build().write(Format::DEFAULT).ok().map(Into::into)
}

// MARK: - Exit

/// Where a plain Escape goes when it is Exit's shortcut.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreEscapeTarget {
    /// A page has the keyboard: the website comes first.
    Page,
    /// A text field of the browser's own, which Escape leaves or clears.
    TextField,
    /// Anything else of the browser's.
    Browser,
}

/// How soon a second Escape must follow the first for Exit to run over a page.
pub const EXIT_SECOND_PRESS_SECONDS: f64 = 0.5;

/// Whether a plain Escape bound to Exit runs Exit: over a page the website takes the first press and a second one
/// within half a second runs Exit; a text field keeps its Escape; elsewhere Exit runs at once. `since_previous` is
/// the time since the last plain Escape, if any.
#[uniffi::export(name = "core_escape_runs_exit")]
pub fn escape_runs_exit(target: CoreEscapeTarget, since_previous: Option<f64>) -> bool {
    match target {
        CoreEscapeTarget::Page => since_previous.is_some_and(|seconds| seconds < EXIT_SECOND_PRESS_SECONDS),
        CoreEscapeTarget::TextField => false,
        CoreEscapeTarget::Browser => true,
    }
}

// MARK: - Open Extensions held

/// How long a held Command may wait between presses of E for the next one to go on to the next extension.
pub const EXTENSION_CYCLE_SECONDS: f64 = 1.5;

/// What a press of Open Extensions (⌘E) opens: the control center (`None`), or, with Command held since the press
/// before (`cycling`), the pinned extension after `current`, from the first, wrapping around. With no pinned
/// extension it stays on the control center.
#[uniffi::export(name = "core_extension_cycle_next")]
pub fn extension_cycle_next(pinned: Vec<String>, current: Option<String>, cycling: bool) -> Option<String> {
    if !cycling || pinned.is_empty() {
        return None;
    }
    let next = current.and_then(|current| pinned.iter().position(|id| *id == current)).map_or(0, |index| index + 1);
    pinned.get(next % pinned.len()).cloned()
}

/// Whether a press of ⌘E goes on cycling: Command was not let go since the press before, which came soon enough.
#[uniffi::export(name = "core_extension_cycle_continues")]
pub fn extension_cycle_continues(since_previous: Option<f64>, command_released_since: bool) -> bool {
    !command_released_since && since_previous.is_some_and(|seconds| seconds < EXTENSION_CYCLE_SECONDS)
}

// MARK: - Go to Space

const SPACE_COMMAND_PREFIX: &str = "goToSpace:";

/// How many Spaces, from the first, have a default shortcut: Control and their place.
pub const INDEXED_SPACES: u32 = 4;

/// The command Settings ▸ Shortcuts lists for going to a Space, stored by the Space's id.
#[uniffi::export(name = "core_space_shortcut_command")]
pub fn space_shortcut_command(space_id: String) -> String {
    format!("{SPACE_COMMAND_PREFIX}{space_id}")
}

/// The Space a command of [`space_shortcut_command`] goes to.
#[uniffi::export(name = "core_space_of_shortcut_command")]
pub fn space_of_shortcut_command(command: String) -> Option<String> {
    command.strip_prefix(SPACE_COMMAND_PREFIX).filter(|id| !id.is_empty()).map(str::to_owned)
}

/// The Spaces' commands with their default shortcuts, in the sidebar's order: Control-1 to Control-4 for the first
/// four, none after.
#[uniffi::export(name = "core_space_shortcut_defaults")]
pub fn space_shortcut_defaults(space_ids: Vec<String>) -> Vec<CoreCommandShortcut> {
    space_ids
        .into_iter()
        .enumerate()
        .map(|(index, id)| CoreCommandShortcut {
            command: space_shortcut_command(id),
            shortcut: if (index as u32) < INDEXED_SPACES {
                CoreShortcut { key_equivalent: (index + 1).to_string(), modifiers: CONTROL }
            } else {
                CoreShortcut { key_equivalent: String::new(), modifiers: 0 }
            },
        })
        .collect()
}

/// `NSEvent.ModifierFlags.control`.
const CONTROL: u64 = 1 << 18;

#[cfg(test)]
mod tests {
    use std::io::Read;

    use serde_json::{Value, json};

    use super::*;

    fn shortcut(value: &Value) -> CoreShortcut {
        CoreShortcut {
            key_equivalent: value["key"].as_str().unwrap().to_owned(),
            modifiers: value["mods"].as_u64().unwrap(),
        }
    }

    fn encoded(shortcut: &CoreShortcut) -> Value {
        json!({"key": shortcut.key_equivalent, "mods": shortcut.modifiers})
    }

    #[test]
    fn escape_runs_exit_over_a_page_on_the_second_press() {
        assert!(!escape_runs_exit(CoreEscapeTarget::Page, None));
        assert!(!escape_runs_exit(CoreEscapeTarget::Page, Some(0.8)));
        assert!(escape_runs_exit(CoreEscapeTarget::Page, Some(0.3)));
        assert!(!escape_runs_exit(CoreEscapeTarget::TextField, Some(0.1)));
        assert!(escape_runs_exit(CoreEscapeTarget::Browser, None));
    }

    #[test]
    fn held_open_extensions_steps_through_the_pinned_ones() {
        let pinned = vec!["a".to_owned(), "b".to_owned()];
        assert_eq!(extension_cycle_next(pinned.clone(), None, false), None);
        assert_eq!(extension_cycle_next(pinned.clone(), None, true).as_deref(), Some("a"));
        assert_eq!(extension_cycle_next(pinned.clone(), Some("a".into()), true).as_deref(), Some("b"));
        assert_eq!(extension_cycle_next(pinned.clone(), Some("b".into()), true).as_deref(), Some("a"));
        assert_eq!(extension_cycle_next(pinned, Some("gone".into()), true).as_deref(), Some("a"));
        assert_eq!(extension_cycle_next(Vec::new(), None, true), None);
        assert!(extension_cycle_continues(Some(0.4), false));
        assert!(!extension_cycle_continues(Some(0.4), true));
        assert!(!extension_cycle_continues(Some(3.), false));
        assert!(!extension_cycle_continues(None, false));
    }

    #[test]
    fn spaces_have_commands_of_their_own() {
        let ids: Vec<String> = (1..=5).map(|n| format!("space-{n}")).collect();
        let defaults = space_shortcut_defaults(ids);
        assert_eq!(defaults.len(), 5);
        assert_eq!(defaults[0].command, "goToSpace:space-1");
        assert_eq!(defaults[0].shortcut, CoreShortcut { key_equivalent: "1".into(), modifiers: CONTROL });
        assert_eq!(defaults[3].shortcut.key_equivalent, "4");
        assert_eq!(defaults[4].shortcut.key_equivalent, "");
        assert_eq!(space_of_shortcut_command("goToSpace:abc".into()).as_deref(), Some("abc"));
        assert_eq!(space_of_shortcut_command("goToSpace:".into()), None);
        assert_eq!(space_of_shortcut_command("newTab".into()), None);
    }

    /// `BrowserShortcutStore`'s answers (`tests/fixtures/shortcut-cases.json.gz`); `OPENARC_SHORTCUT_FIXTURE` names a
    /// larger file.
    #[test]
    fn answers_match_the_swift_store() {
        let path = std::env::var("OPENARC_SHORTCUT_FIXTURE")
            .map_or_else(|_| crate::manifest_dir().join("tests/fixtures/shortcut-cases.json.gz"), Into::into);
        let mut raw = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut raw).unwrap();
        let fixture: Value = serde_json::from_str(&raw).unwrap();
        let mut failures = Vec::new();
        for (number, (case, want)) in fixture["input"]["cases"]
            .as_array()
            .unwrap()
            .iter()
            .zip(fixture["expected"].as_array().unwrap())
            .enumerate()
        {
            let commands: Vec<String> = case["commands"]
                .as_array()
                .unwrap()
                .iter()
                .map(|command| command.as_str().unwrap().to_owned())
                .collect();
            let defaults: Vec<CoreCommandShortcut> = commands
                .iter()
                .zip(case["defaults"].as_array().unwrap())
                .map(|(command, value)| CoreCommandShortcut { command: command.clone(), shortcut: shortcut(value) })
                .collect();
            let data: Vec<u8> =
                case["data"].as_array().unwrap().iter().map(|byte| byte.as_u64().unwrap() as u8).collect();
            let loaded = overrides_read(data.into(), commands.clone());
            let reserved = case["reserved"].as_array().unwrap();
            let table = CoreShortcutTable::new(
                defaults.clone(),
                loaded.clone(),
                reserved.iter().map(|item| shortcut(&item["key"])).collect(),
            );
            let probes: Vec<CoreShortcut> = case["probes"].as_array().unwrap().iter().map(shortcut).collect();
            let excluding = case["excluding"]
                .as_str()
                .and_then(|command| commands.iter().position(|other| other == command))
                .map(|index| index as u32);
            let written = overrides_write(loaded.clone()).map(|bytes| serde_json::from_slice::<Value>(&bytes).unwrap());
            let got = json!({
                "loaded": loaded.iter().map(|item| json!([item.command, encoded(&item.shortcut)])).collect::<Vec<_>>(),
                "shortcuts": table.shortcuts().iter().map(encoded).collect::<Vec<_>>(),
                "commands": probes.iter().map(|probe| table.command(probe.clone()).map(|index| commands[index as usize].clone())).collect::<Vec<_>>(),
                "conflicts": probes.iter().map(|probe| match table.conflict(probe.clone(), excluding) {
                    CoreShortcutConflict::None => Value::Null,
                    CoreShortcutConflict::Command { index } => json!(format!("command:{}", commands[index as usize])),
                    CoreShortcutConflict::Reserved { index } => json!(format!("reserved:{}", reserved[index as usize]["title"].as_str().unwrap())),
                }).collect::<Vec<_>>(),
                "overrideDefault": probes.iter().map(|probe| shortcut_override(probe.clone(), defaults[0].shortcut.clone()).is_none()).collect::<Vec<_>>(),
            });
            let want_written = want["written"].as_str().map(|text| serde_json::from_str::<Value>(text).unwrap());
            for field in ["loaded", "shortcuts", "commands", "conflicts", "overrideDefault"] {
                if got[field] != want[field] {
                    failures
                        .push(format!("case {number} {field}: {case}\n  got  {}\n  want {}", got[field], want[field]));
                }
            }
            if written != want_written {
                failures.push(format!("case {number} written: {written:?} != {want_written:?}"));
            }
        }
        assert!(
            failures.is_empty(),
            "{} mismatches:\n{}",
            failures.len(),
            failures[..failures.len().min(5)].join("\n")
        );
    }
}
