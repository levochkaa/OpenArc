//! An ad blocker per profile: the built-in blocker, or one of the ad-blocking extensions installed in the profile.
//! Several blockers in one profile slow pages down, so the person keeps one there: choosing the built-in blocker
//! turns the profile's ad-blocking extensions off, and choosing an extension turns the others and the built-in blocker
//! off for that profile's pages. Desktop engines pass the requesting profile to the blocker.
//! Legacy callers without a profile use [`exempt_hosts`].

use std::collections::BTreeSet;

use crate::import::foundation::lowercased;

use super::engine::url_host;

/// Extensions that block ads, by their Chrome Web Store id: uBlock Origin and its Lite, AdBlock, Adblock Plus,
/// AdGuard, Ghostery, Privacy Badger and Total Adblock.
const AD_BLOCKING_EXTENSIONS: [&str; 8] = [
    "cjpalhdlnbpafiamejdnhcphjbkeiagm",
    "ddkjiahejlhfcafbddmgiahcphecmpfh",
    "gighmmpiobklfepjocnamgkkbiglidom",
    "cfhdojbkjhnklbpkdaibdccddilifddb",
    "bgnkhhnnamicmpeenaelnjfhikgbkllg",
    "mlomiejdfkolichcflejclcbmpeaniij",
    "pkehgijcmpdhfbdbbnkijodmdjhbjlgp",
    "gekdekpbfehejjiecgonmgmepbdnaggp",
];

/// Whether the extension with this id blocks ads.
#[uniffi::export(name = "core_is_ad_blocking_extension")]
pub fn is_ad_blocking_extension(id: String) -> bool {
    AD_BLOCKING_EXTENSIONS.contains(&id.as_str())
}

/// An extension installed in a profile: its id and whether it is on.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreProfileExtension {
    pub id: String,
    pub enabled: bool,
}

/// The ad blocker a profile keeps: the built-in one (`None`) or an extension, by id; `none` keeps no blocker.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreProfileAdBlocker {
    pub extension_id: Option<String>,
    pub none: bool,
}

/// How many ad blockers run in a profile: the built-in one where it is on, and its enabled ad-blocking extensions.
#[uniffi::export(name = "core_profile_ad_blocker_count")]
pub fn ad_blocker_count(builtin_on: bool, extensions: Vec<CoreProfileExtension>) -> u32 {
    u32::from(builtin_on)
        + extensions
            .iter()
            .filter(|extension| extension.enabled && is_ad_blocking_extension(extension.id.clone()))
            .count() as u32
}

/// The blocker a profile runs now, for its choice's check mark: the built-in one while it is on there and no
/// ad-blocking extension is, the one enabled ad-blocking extension while the built-in one is off, else none of them
/// alone (`None`, several or none run).
#[uniffi::export(name = "core_profile_ad_blocker_current")]
pub fn current_ad_blocker(builtin_on: bool, extensions: Vec<CoreProfileExtension>) -> Option<CoreProfileAdBlocker> {
    let enabled: Vec<&CoreProfileExtension> = extensions
        .iter()
        .filter(|extension| extension.enabled && is_ad_blocking_extension(extension.id.clone()))
        .collect();
    match (builtin_on, enabled.as_slice()) {
        (true, []) => Some(CoreProfileAdBlocker { extension_id: None, none: false }),
        (false, [only]) => Some(CoreProfileAdBlocker { extension_id: Some(only.id.clone()), none: false }),
        (false, []) => Some(CoreProfileAdBlocker { extension_id: None, none: true }),
        _ => None,
    }
}

/// What choosing a profile's blocker changes there: whether the built-in blocker runs on its pages, and the
/// ad-blocking extensions to turn on and off.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreAdBlockerChange {
    pub builtin_on: bool,
    pub enable: Vec<String>,
    pub disable: Vec<String>,
}

/// The change choosing `choice` makes in a profile with these extensions.
#[uniffi::export(name = "core_profile_ad_blocker_choose")]
pub fn choose_ad_blocker(choice: CoreProfileAdBlocker, extensions: Vec<CoreProfileExtension>) -> CoreAdBlockerChange {
    let chosen = if choice.none { None } else { choice.extension_id.as_deref() };
    let mut change = CoreAdBlockerChange {
        builtin_on: !choice.none && choice.extension_id.is_none(),
        enable: Vec::new(),
        disable: Vec::new(),
    };
    for extension in extensions.iter().filter(|extension| is_ad_blocking_extension(extension.id.clone())) {
        let keep = chosen == Some(extension.id.as_str());
        if keep && !extension.enabled {
            change.enable.push(extension.id.clone());
        } else if !keep && extension.enabled {
            change.disable.push(extension.id.clone());
        }
    }
    change
}

impl CoreAdBlockerChange {
    /// The Ads list is shared. Enabling it for a single profile must leave the others as they were.
    pub fn builtin_settings(
        &self,
        profile: &str,
        enabled: bool,
        mut off: Vec<String>,
        profiles: impl IntoIterator<Item = String>,
    ) -> (bool, Vec<String>) {
        if self.builtin_on && !enabled {
            for other in profiles {
                if other != profile && !off.contains(&other) {
                    off.push(other);
                }
            }
        }
        off.retain(|other| other != profile);
        if !self.builtin_on {
            off.push(profile.to_owned());
        }
        (enabled || self.builtin_on, off)
    }

    /// Enable the replacement before disabling the old blockers. On refusal, undo only
    /// changes made by this choice and leave the built-in preference untouched.
    pub fn apply_extensions(&self, mut set: impl FnMut(&str, bool) -> bool) -> bool {
        let steps = self.enable.iter().map(|id| (id, true)).chain(self.disable.iter().map(|id| (id, false)));
        let mut changed: Vec<(&str, bool)> = Vec::new();
        for (id, enabled) in steps {
            if !set(id, enabled) {
                for (id, enabled) in changed.into_iter().rev() {
                    set(id, !enabled);
                }
                return false;
            }
            changed.push((id.as_str(), enabled));
        }
        true
    }
}

/// A page open in a profile: the profile's folder and the page's address.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreProfilePage {
    pub profile: String,
    pub url: String,
}

/// The sites where the built-in Ads list stays off: those of pages open in profiles where it is off (`off_profiles`)
/// that no page of another profile shows, so a site open in a profile that keeps the blocker stays blocked there.
#[uniffi::export(name = "core_profile_ad_blocker_exempt_hosts")]
pub fn exempt_hosts(pages: Vec<CoreProfilePage>, off_profiles: Vec<String>) -> Vec<String> {
    let host = |page: &CoreProfilePage| {
        page.url.starts_with("http").then(|| url_host(&page.url)).flatten().map(|host| lowercased(&host))
    };
    let (off, on): (Vec<&CoreProfilePage>, Vec<&CoreProfilePage>) =
        pages.iter().partition(|page| off_profiles.contains(&page.profile));
    let kept: BTreeSet<String> = on.into_iter().filter_map(host).collect();
    off.into_iter().filter_map(host).filter(|site| !kept.contains(site)).collect::<BTreeSet<_>>().into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn extension(id: &str, enabled: bool) -> CoreProfileExtension {
        CoreProfileExtension { id: id.to_owned(), enabled }
    }

    const UBLOCK: &str = "cjpalhdlnbpafiamejdnhcphjbkeiagm";
    const ADBLOCK: &str = "gighmmpiobklfepjocnamgkkbiglidom";

    #[test]
    fn counts_the_blockers_a_profile_runs() {
        let installed = vec![extension(UBLOCK, true), extension(ADBLOCK, false), extension("other", true)];
        assert_eq!(ad_blocker_count(true, installed.clone()), 2);
        assert_eq!(ad_blocker_count(false, installed.clone()), 1);
        assert_eq!(current_ad_blocker(true, installed.clone()), None);
        assert_eq!(
            current_ad_blocker(false, installed.clone()),
            Some(CoreProfileAdBlocker { extension_id: Some(UBLOCK.into()), none: false })
        );
        assert_eq!(
            current_ad_blocker(true, vec![extension(UBLOCK, false)]),
            Some(CoreProfileAdBlocker { extension_id: None, none: false })
        );
    }

    #[test]
    fn a_refused_change_restores_the_previous_blockers() {
        let change = CoreAdBlockerChange {
            builtin_on: false,
            enable: vec!["new".into()],
            disable: vec!["first".into(), "managed".into()],
        };
        let mut attempts = Vec::new();
        assert!(!change.apply_extensions(|id, on| {
            attempts.push((id.to_owned(), on));
            id != "managed"
        }));
        assert_eq!(
            attempts,
            [("new", true), ("first", false), ("managed", false), ("first", true), ("new", false)]
                .map(|(id, on)| (id.to_owned(), on))
        );
        assert!(change.apply_extensions(|_, _| true));
        assert!(!CoreAdBlockerChange { enable: vec![], ..change }.apply_extensions(|_, _| false));
    }

    #[test]
    fn picking_builtin_after_turning_ads_off_only_enables_the_selected_profile() {
        let profiles = || ["Default", "Work", "Other"].map(str::to_owned);
        let builtin =
            choose_ad_blocker(CoreProfileAdBlocker { extension_id: None, none: false }, vec![extension(UBLOCK, true)]);
        let (ads, off) = builtin.builtin_settings("Work", false, vec!["Work".into(), "Default".into()], profiles());
        assert!(ads);
        assert_eq!(off, ["Default", "Other"]);
        let (ads, off) = builtin.builtin_settings("Other", ads, off, profiles());
        assert_eq!(off, ["Default"]);
        assert!(ads);
        let none = choose_ad_blocker(CoreProfileAdBlocker { extension_id: None, none: true }, vec![]);
        assert_eq!(none.builtin_settings("Work", false, vec![], profiles()), (false, vec!["Work".into()]));
        assert_eq!(none.builtin_settings("Work", ads, off, profiles()), (true, vec!["Default".into(), "Work".into()]));
    }

    #[test]
    fn choosing_one_turns_the_others_off() {
        let installed = vec![extension(UBLOCK, true), extension(ADBLOCK, false), extension("other", true)];
        let builtin = choose_ad_blocker(CoreProfileAdBlocker { extension_id: None, none: false }, installed.clone());
        assert_eq!(builtin, CoreAdBlockerChange { builtin_on: true, enable: vec![], disable: vec![UBLOCK.into()] });
        let adblock =
            choose_ad_blocker(CoreProfileAdBlocker { extension_id: Some(ADBLOCK.into()), none: false }, installed);
        assert_eq!(
            adblock,
            CoreAdBlockerChange { builtin_on: false, enable: vec![ADBLOCK.into()], disable: vec![UBLOCK.into()] }
        );
    }

    #[test]
    fn the_blocker_skips_ads_on_exempt_sites() {
        use crate::content_blocking::{
            CoreFilterEngine,
            blocker::{CoreContentBlocker, CoreFilterListKind},
        };
        let blocker = CoreContentBlocker::new();
        blocker.install(CoreFilterListKind::Ads, Some(CoreFilterEngine::from_text("||ads.example.net^".into())));
        let blocks = |page: &str| blocker.should_block("https://ads.example.net/x.js".into(), None, page.into(), 4);
        assert!(blocks("https://news.example.com/"));
        blocker.set_exempt_hosts(vec!["news.example.com".into()]);
        assert!(!blocks("https://news.example.com/"));
        assert!(blocks("https://other.example.com/"));
    }

    #[test]
    fn same_document_in_two_profiles_and_private_browsing_keeps_separate_rules() {
        use crate::content_blocking::{
            CoreFilterEngine,
            blocker::{CoreContentBlocker, CoreFilterListKind as List},
        };
        let blocker = CoreContentBlocker::new();
        let page = "https://news.example.com/";
        for (kind, rules) in [
            (List::Ads, "||ads.example.net^\n##.advert"),
            (List::Trackers, "||tracker.example.net^"),
            (List::CookieBanners, "##.consent"),
        ] {
            blocker.install(kind, Some(CoreFilterEngine::from_text(rules.into())));
        }
        let check = |profile: Option<&str>, ads: bool| {
            let blocks = |host: &str| {
                blocker.should_block_in_profile(
                    format!("https://{host}.example.net/a.js"),
                    None,
                    page.into(),
                    4,
                    profile,
                )
            };
            assert_eq!(blocks("ads"), ads);
            assert!(blocks("tracker"));
            assert_eq!(blocker.kinds_in_profile(page, profile).contains(&List::Ads), ads);
            let script = blocker.hiding_script_in_profile(page.into(), page.into(), true, profile).unwrap();
            assert!(script.contains(".consent"));
            assert_eq!(script.contains(".advert"), ads);
        };
        blocker.set_ads_off_profiles(vec!["Work".into()]);
        check(Some("Work"), false);
        check(Some("Default"), true);
        check(None, true);
        check(Some("Work"), false);
        blocker.set_ads_off_profiles(vec!["Default".into()]);
        check(Some("Work"), true);
        check(Some("Default"), false);
        check(None, true);
        let mut settings = blocker.settings();
        settings.set_kind_allowed(true, List::Ads, page);
        blocker.update(settings);
        check(Some("Work"), false);
    }

    #[test]
    fn a_profile_ad_exception_keeps_tracker_and_cookie_banner_rules() {
        use crate::content_blocking::{
            CoreFilterEngine,
            blocker::{CoreContentBlocker, CoreFilterListKind},
        };
        let blocker = CoreContentBlocker::new();
        let page = "https://news.example.com/";
        for (kind, rules) in [
            (CoreFilterListKind::Ads, "##.advert"),
            (CoreFilterListKind::Trackers, "||tracker.example.net^"),
            (CoreFilterListKind::CookieBanners, "##.consent"),
        ] {
            blocker.install(kind, Some(CoreFilterEngine::from_text(rules.into())));
        }
        let script = || blocker.hiding_script(page.into(), page.into(), true).unwrap();
        assert!(script().contains(".advert"));
        blocker.set_exempt_hosts(vec!["news.example.com".into()]);
        assert!(blocker.should_block("https://tracker.example.net/x.js".into(), None, page.into(), 4));
        assert!(script().contains(".consent"));
        assert!(!script().contains(".advert"));
        blocker.set_exempt_hosts(Vec::new());
        assert!(script().contains(".advert"));
    }

    #[test]
    fn leaves_out_the_sites_only_profiles_without_it_show() {
        let page = |profile: &str, url: &str| CoreProfilePage { profile: profile.into(), url: url.into() };
        let pages = vec![
            page("Work", "https://news.example.com/a"),
            page("Work", "https://shared.example.org/"),
            page("Default", "https://shared.example.org/b"),
            page("Work", "openarc://settings"),
        ];
        assert_eq!(exempt_hosts(pages.clone(), vec!["Work".into()]), vec!["news.example.com".to_owned()]);
        assert!(exempt_hosts(pages, Vec::new()).is_empty());
    }
}
