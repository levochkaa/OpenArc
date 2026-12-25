//! The lists a person can add to the blocker's own on the desktop, each off until turned on. None comes with the app:
//! a list downloads when it is turned on.

use super::blocker::CoreFilterListKind;

/// OpenArc's own rules after the annoyances list's. The list hides a banner by its class alone; where the site dims the
/// page behind it with an element of its own, that stays and takes every tap.
pub const ANNOYANCES_FIXES: &str = r#"
! iSpace stores (ispace.ge, .az, .kz, .ua, .md, .am). Their catalog menu's backdrop has another z-index.
##body:has(.cookies-popup) > .ui-backdrop[style*="z-index: 20"]
"#;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ExtraFilterList {
    Annoyances,
    Tracking,
    Badware,
    Scams,
    Gambling,
}

impl ExtraFilterList {
    pub const ALL: [Self; 5] = [Self::Annoyances, Self::Tracking, Self::Badware, Self::Scams, Self::Gambling];

    /// The name settings and downloaded files keep it under.
    pub fn name(self) -> &'static str {
        match self {
            Self::Annoyances => "annoyances",
            Self::Tracking => "tracking",
            Self::Badware => "badware",
            Self::Scams => "scams",
            Self::Gambling => "gambling",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|list| list.name() == name)
    }

    /// The project that keeps the list.
    pub fn author(self) -> &'static str {
        match self {
            Self::Annoyances => "AdGuard",
            Self::Tracking | Self::Badware => "uAssets",
            Self::Scams => "HaGeZi",
            Self::Gambling => "Steven Black",
        }
    }

    pub fn url(self) -> &'static str {
        match self {
            Self::Annoyances => "https://filters.adtidy.org/extension/ublock/filters/14_optimized.txt",
            Self::Tracking => "https://raw.githubusercontent.com/uBlockOrigin/uAssets/master/filters/privacy.txt",
            Self::Badware => "https://raw.githubusercontent.com/uBlockOrigin/uAssets/master/filters/badware.txt",
            Self::Scams => "https://raw.githubusercontent.com/hagezi/dns-blocklists/main/adblock/fake.txt",
            Self::Gambling => {
                "https://raw.githubusercontent.com/StevenBlack/hosts/master/alternates/gambling-only/hosts"
            }
        }
    }

    /// The setting it goes with, where an engine or a profile takes no list by itself.
    pub fn kind(self) -> CoreFilterListKind {
        match self {
            Self::Tracking => CoreFilterListKind::Trackers,
            _ => CoreFilterListKind::Ads,
        }
    }

    /// The name of the exceptions it follows: its own for the annoyances list, which has a switch on each site, else
    /// its kind's.
    pub fn exceptions_name(self) -> &'static str {
        match self {
            Self::Annoyances => self.name(),
            _ => self.kind().raw_value(),
        }
    }

    /// A download as filter rules, or `None` when it is not the list, such as an error page.
    pub fn rules(self, download: &str) -> Option<String> {
        if self == Self::Gambling {
            let rules: Vec<String> = hosts(download).map(|host| format!("||{host}^")).collect();
            return (!rules.is_empty()).then(|| rules.join("\n"));
        }
        let header = download.trim_start_matches('\u{feff}');
        ((header.starts_with('!') || header.starts_with("[Adblock")) && download.len() > 1024).then(|| match self {
            Self::Annoyances => format!("{download}{ANNOYANCES_FIXES}"),
            _ => download.to_owned(),
        })
    }
}

/// The names a hosts file sends to `0.0.0.0`.
fn hosts(file: &str) -> impl Iterator<Item = String> + '_ {
    file.lines().filter_map(|line| {
        let mut parts = line.split_whitespace();
        let host = (parts.next()? == "0.0.0.0").then(|| parts.next())??;
        (host.contains('.') && host != "0.0.0.0").then(|| host.to_ascii_lowercase())
    })
}

/// A list the blocker uses: one of its own, or one added to them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FilterList {
    Kind(CoreFilterListKind),
    Extra(ExtraFilterList),
}

impl FilterList {
    pub fn name(self) -> &'static str {
        match self {
            Self::Kind(kind) => kind.raw_value(),
            Self::Extra(list) => list.name(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hosts_file_turns_into_rules_and_an_error_page_is_no_list() {
        let hosts = "# Title\n127.0.0.1 localhost\n0.0.0.0 0.0.0.0\n0.0.0.0 Casino.example # note\n0.0.0.0 bets.test\n";
        assert_eq!(ExtraFilterList::Gambling.rules(hosts).as_deref(), Some("||casino.example^\n||bets.test^"));
        assert_eq!(ExtraFilterList::Gambling.rules("<html>Not found</html>"), None);
        let list = format!("! Title: Test\n{}", "||ads.example^\n".repeat(100));
        assert_eq!(ExtraFilterList::Badware.rules(&list), Some(list.clone()));
        assert_eq!(ExtraFilterList::Badware.rules(&"<html>".repeat(1000)), None);
        assert_eq!(ExtraFilterList::Badware.rules("! short"), None);
    }

    #[test]
    fn the_backdrop_of_a_hidden_banner_goes_with_the_annoyances_list() {
        let list = format!("! Title: Test\n{}", "##.cookies-popup:not(#style_important)\n".repeat(50));
        let rules = ExtraFilterList::Annoyances.rules(&list).unwrap();
        let css = crate::content_blocking::CoreFilterEngine::from_text(rules)
            .hiding_style_sheet("https://ispace.ge/en/".into(), true);
        assert!(css.contains(r#"body:has(.cookies-popup) > .ui-backdrop[style*="z-index: 20"]"#), "{css}");
        assert!(ExtraFilterList::Annoyances.rules("<html>").is_none());
    }

    #[test]
    fn names_are_unique_and_read_back() {
        for list in ExtraFilterList::ALL {
            assert_eq!(ExtraFilterList::from_name(list.name()), Some(list));
            assert!(CoreFilterListKind::ALL.iter().all(|kind| kind.raw_value() != list.name()));
        }
        assert_eq!(ExtraFilterList::from_name("adult"), None);
    }
}
