//! Constants of OpenArc's sync protocol. The server (`Backend`) and every client read them from here, so both
//! sides agree on versions and limits. `docs/sync-protocol.md` describes the protocol. `easel` holds what both
//! sides draw alike: an Easel's look and its web page, which the apps export and the server serves for a shared link.

pub mod easel;

/// Push protocol versions the server accepts and every client may send.
pub const SUPPORTED_PUSH_VERSIONS: [u8; 6] = [2, 3, 4, 5, 6, 7];

/// A pull's answer names this among its `capabilities` when the server takes and carries whether a folder is
/// open (`isExpanded` in folder creates, patches and events). A client sends the field to no other server.
pub const FOLDER_STATE_CAPABILITY: &str = "folderState";
/// What the server carries beyond its push versions, listed in every pull's answer.
pub const CAPABILITIES: [&str; 1] = [FOLDER_STATE_CAPABILITY];

/// The message of the 409 a push gets when its `mutationID` already has a receipt for other content.
pub const MUTATION_ID_REUSED: &str = "Mutation ID was already used for different content";

/// Where a tab lives: a Space's unpinned list, its pinned list, or a web app.
pub const PLACEMENTS: [&str; 3] = ["temporary", "spacePinned", "app"];

/// Changes or operations one push carries at most (v1–v4, v6), and items one move carries at most.
pub const BATCH_LIMIT: usize = 1000;
/// Expiry operations one v5 push carries at most.
pub const EXPIRY_BATCH_LIMIT: usize = 100;
/// Inflated JSON request bodies are bounded, so gzip keeps uploads small without bypassing the limit.
pub const JSON_BODY_LIMIT: usize = 8 * 1024 * 1024;
/// v5 acknowledgements are bounded more tightly than other responses.
pub const EXPIRY_RESPONSE_LIMIT: usize = 4 * 1024 * 1024;
/// Pull pages carry at most this many events; a pull without a limit gets `DEFAULT_PULL_LIMIT`.
pub const PULL_LIMIT: usize = 1000;
pub const DEFAULT_PULL_LIMIT: usize = 500;

/// Inactivity intervals automatic expiry may use: 12 hours, a day, three days, a week, 30 days.
pub const EXPIRY_INTERVALS: [u64; 5] = [43_200, 86_400, 259_200, 604_800, 2_592_000];

/// Boost limits, in UTF-16 code units as JavaScript counts string length.
pub const BOOST_HOST_LIMIT: usize = 253;
pub const BOOST_CODE_LIMIT: usize = 262_144;
pub const BOOST_SELECTOR_LIMIT: usize = 4096;
pub const BOOST_SELECTOR_COUNT_LIMIT: usize = 1000;
pub const BOOST_TITLE_LIMIT: usize = 1024;
pub const BOOST_FONT_FAMILY_LIMIT: usize = 256;
pub const BOOST_TEXT_CASES: [&str; 3] = ["capitalize", "uppercase", "lowercase"];

/// Whether automatic expiry may use `seconds` as its inactivity interval.
pub fn is_expiry_interval(seconds: u64) -> bool {
    EXPIRY_INTERVALS.contains(&seconds)
}

/// The longest email address the server takes, in bytes.
pub const EMAIL_LIMIT: usize = 254;

/// Whether the server takes `email` as an address: Zod's practical check.
pub fn is_email(email: &str) -> bool {
    let Some((local, domain)) = email.split_once('@') else {
        return false;
    };
    let labels: Vec<&str> = domain.split('.').collect();
    let (Some((top, names)), false) = (labels.split_last(), local.ends_with(['.', '\''])) else {
        return false;
    };
    !local.is_empty()
        && !local.starts_with('.')
        && !local.contains("..")
        && local.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_'+-.".contains(&byte))
        && !names.is_empty()
        && names.iter().all(|name| {
            name.starts_with(|first: char| first.is_ascii_alphanumeric())
                && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
        && top.len() >= 2
        && top.bytes().all(|byte| byte.is_ascii_alphabetic())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_only_practical_email_addresses() {
        for email in ["local@example.test", "a.b+c@sub.example.com", "o'neil_-@ex-ample.io", "A@B.CO", "a@b-.co"] {
            assert!(is_email(email), "{email}");
        }
        for email in [
            "",
            "@",
            "a",
            "a@",
            "@example.com",
            ".a@example.com",
            "a..b@example.com",
            "a.@example.com",
            "a'@example.com",
            "a@example",
            "a@example.c",
            "a@example.c0m",
            "a@example.com.",
            "a@.com",
            "a@-b.com",
            "a@b..com",
            "a@b@example.com",
            "a b@example.com",
            "a@exa mple.com",
            "a@example.com\r\nBcc: b@example.com",
            "имя@example.com",
            "a@пример.рф",
        ] {
            assert!(!is_email(email), "{email}");
        }
    }

    #[test]
    fn knows_only_the_listed_expiry_intervals() {
        assert!(EXPIRY_INTERVALS.iter().all(|&seconds| is_expiry_interval(seconds)));
        assert!(!is_expiry_interval(3600));
    }
}
