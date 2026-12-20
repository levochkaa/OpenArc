//! What's new after an update: which version the sidebar's "See what's new" card offers, the version stored as the
//! last one run, how versions compare, and the release notes page each version links to. Every interface (AppKit,
//! and the GPUI shell on macOS, Windows and Linux) stores the two values in its preferences and asks here at launch.

use std::cmp::Ordering;

/// The release notes page on the website: every published version, newest first, each under its own anchor.
pub const RELEASE_NOTES_URL: &str = "https://openarcbrowser.app/releases";

/// What a launch leaves stored.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreWhatsNewLaunch {
    /// The version to store as the last one run: this launch's, as `0.5.12 (29)`.
    pub last_run_version: String,
    /// The version the card offers, as `0.5.12`, or none.
    pub hint_version: Option<String>,
}

/// What to store after a launch of `version` (build `build`), given the last version run (`last_run`, none before
/// the first launch of a build that stores it), the version a card still offers (`hint`) and whether the profile was
/// used before (`returning`: the welcome was finished).
///
/// A newer version than the last one run offers its own card, which replaces an older card still shown. A fresh
/// install offers none. A profile used before this was stored is an update from a build that did not store it, so it
/// offers the card too. A downgrade takes a card for a newer version away; the same version keeps the card until it is
/// clicked or closed.
#[uniffi::export(name = "core_whats_new_after_launch")]
pub fn after_launch(
    version: String,
    build: String,
    last_run: Option<String>,
    hint: Option<String>,
    returning: bool,
) -> CoreWhatsNewLaunch {
    let version = version.trim().to_owned();
    let build = build.trim();
    let current = if build.is_empty() { version.clone() } else { format!("{version} ({build})") };
    let last_run = last_run.map(|value| value.trim().to_owned()).filter(|value| !value.is_empty());
    let hint = hint.map(|value| value.trim().to_owned()).filter(|value| !value.is_empty());
    let updated = match &last_run {
        Some(last) => compare(&current, last) == Ordering::Greater,
        None => returning,
    };
    let hint_version = if updated {
        Some(version)
    } else {
        // A card for a version newer than this one, after a downgrade, goes.
        hint.filter(|offered| compare(offered, &version) != Ordering::Greater)
    };
    CoreWhatsNewLaunch { last_run_version: current, hint_version: hint_version.filter(|value| !value.is_empty()) }
}

/// How two versions compare, by their runs of digits as numbers: `0.5.10` is newer than `0.5.9`, `0.5.12 (29)` than
/// `0.5.12 (28)` and `0.5.12`. Missing parts count as 0. Returns -1, 0 or 1.
#[uniffi::export(name = "core_compare_app_versions")]
pub fn compare_app_versions(left: String, right: String) -> i32 {
    match compare(&left, &right) {
        Ordering::Less => -1,
        Ordering::Equal => 0,
        Ordering::Greater => 1,
    }
}

fn compare(left: &str, right: &str) -> Ordering {
    let (left, right) = (numbers(left), numbers(right));
    let length = left.len().max(right.len());
    (0..length)
        .map(|index| left.get(index).copied().unwrap_or(0).cmp(&right.get(index).copied().unwrap_or(0)))
        .find(|ordering| ordering.is_ne())
        .unwrap_or(Ordering::Equal)
}

fn numbers(version: &str) -> Vec<u64> {
    version
        .split(|character: char| !character.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .map(|part| part.parse().unwrap_or(u64::MAX))
        .collect()
}

/// The release notes page, at `version`'s anchor (`#0.5.12`) when one is given: digits and dots only, so a stored
/// value never adds more to the address.
#[uniffi::export(name = "core_release_notes_url")]
pub fn release_notes_url(version: Option<String>) -> String {
    let anchor = version
        .as_deref()
        .map(str::trim)
        .filter(|version| {
            !version.is_empty()
                && version.chars().all(|character| character.is_ascii_digit() || character == '.')
                && version.chars().next().is_some_and(|character| character.is_ascii_digit())
        })
        .map(|version| format!("#{version}"))
        .unwrap_or_default();
    format!("{RELEASE_NOTES_URL}{anchor}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn launch(
        version: &str,
        build: &str,
        last: Option<&str>,
        hint: Option<&str>,
        returning: bool,
    ) -> CoreWhatsNewLaunch {
        after_launch(version.into(), build.into(), last.map(Into::into), hint.map(Into::into), returning)
    }

    #[test]
    fn an_update_offers_the_new_version() {
        let state = launch("0.5.12", "29", Some("0.5.11 (28)"), None, true);
        assert_eq!(state.last_run_version, "0.5.12 (29)");
        assert_eq!(state.hint_version.as_deref(), Some("0.5.12"));
        // A stored version without its build, as a seeded one.
        assert_eq!(launch("0.5.12", "29", Some("0.5.11"), None, true).hint_version.as_deref(), Some("0.5.12"));
    }

    #[test]
    fn a_fresh_install_offers_nothing() {
        let state = launch("0.5.12", "29", None, None, false);
        assert_eq!(state.last_run_version, "0.5.12 (29)");
        assert_eq!(state.hint_version, None);
    }

    #[test]
    fn a_profile_from_before_the_stored_version_counts_as_an_update() {
        assert_eq!(launch("0.5.12", "29", None, None, true).hint_version.as_deref(), Some("0.5.12"));
    }

    #[test]
    fn the_same_version_keeps_the_card_until_it_is_dismissed() {
        assert_eq!(
            launch("0.5.12", "29", Some("0.5.12 (29)"), Some("0.5.12"), true).hint_version.as_deref(),
            Some("0.5.12")
        );
        assert_eq!(launch("0.5.12", "29", Some("0.5.12 (29)"), None, true).hint_version, None);
    }

    #[test]
    fn the_next_update_replaces_the_card() {
        let state = launch("0.5.13", "30", Some("0.5.12 (29)"), Some("0.5.12"), true);
        assert_eq!(state.hint_version.as_deref(), Some("0.5.13"));
    }

    #[test]
    fn a_new_build_of_the_same_version_is_an_update() {
        assert_eq!(launch("0.5.10", "26", Some("0.5.10 (25)"), None, true).hint_version.as_deref(), Some("0.5.10"));
    }

    #[test]
    fn a_downgrade_takes_a_newer_card_away() {
        assert_eq!(launch("0.5.11", "28", Some("0.5.12 (29)"), Some("0.5.12"), true).hint_version, None);
        assert_eq!(
            launch("0.5.11", "28", Some("0.5.12 (29)"), Some("0.5.11"), true).hint_version.as_deref(),
            Some("0.5.11")
        );
    }

    #[test]
    fn versions_compare_by_their_numbers() {
        assert_eq!(compare_app_versions("0.5.10".into(), "0.5.9".into()), 1);
        assert_eq!(compare_app_versions("0.5.9".into(), "0.5.10".into()), -1);
        assert_eq!(compare_app_versions("0.5.12".into(), "0.5.12.0".into()), 0);
        assert_eq!(compare_app_versions("0.5.12 (29)".into(), "0.5.12 (28)".into()), 1);
        assert_eq!(compare_app_versions("1.0".into(), "0.99.99".into()), 1);
    }

    #[test]
    fn links_point_at_the_version() {
        assert_eq!(release_notes_url(Some("0.5.12".into())), "https://openarcbrowser.app/releases#0.5.12");
        assert_eq!(release_notes_url(None), "https://openarcbrowser.app/releases");
        assert_eq!(release_notes_url(Some("0.5.12\"><x".into())), "https://openarcbrowser.app/releases");
        assert_eq!(release_notes_url(Some(" ".into())), "https://openarcbrowser.app/releases");
    }
}
