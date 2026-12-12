//! Which engines' embedding tables (`openarc_embed.h`) a shell takes. The tables only ever grow at their end: a new
//! version appends calls to `oa_chrome_api` and events to `oa_chrome_more_events` (whose `size` says how much of it
//! each side has), and never changes or removes a member. So a shell runs on any engine from the oldest version it
//! still reads up: on a newer engine it uses only the calls it knows, which sit where it expects them, and the engine
//! reads only the events the shell's `size` covers. A call or event a version added is used only when the engine's
//! version has it (`member_available`), so an older engine keeps working as before.

/// `OA_CHROME_EMBED_VERSION` this side speaks.
pub const VERSION: u32 = 12;

/// The oldest table this side takes: versions 8 to 11 lack only the calls after them (`page_devtools`,
/// `page_create_in_profile`, the notifications, Picture in Picture), which are read only from a table that has them.
pub const OLDEST_VERSION: u32 = 8;

/// Whether the shell runs on an engine whose table is `engine_version`: any from [`OLDEST_VERSION`] up, newer ones
/// included.
pub fn accepts(engine_version: u32) -> bool {
    engine_version >= OLDEST_VERSION
}

/// Whether a member added in `added_in` is in a table of `engine_version`.
pub fn member_available(engine_version: u32, added_in: u32) -> bool {
    engine_version >= added_in
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newer_engines_run_with_the_members_this_shell_knows() {
        // An engine one or several versions ahead: the shell starts and uses everything up to its own version.
        for engine in [VERSION, VERSION + 1, VERSION + 5] {
            assert!(accepts(engine));
            assert!(member_available(engine, VERSION));
            assert!(member_available(engine, 11));
        }
        // An older engine still runs, without the members it lacks.
        assert!(accepts(OLDEST_VERSION));
        assert!(accepts(11));
        assert!(!member_available(11, 12));
        assert!(member_available(11, 11));
        // A table older than any this shell reads is refused.
        assert!(!accepts(OLDEST_VERSION - 1));
        assert!(!accepts(0));
    }
}
