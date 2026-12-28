//! Cookies as macOS keeps them for an app, in `<app>.binarycookies`: numbers of the file in big-endian order, those of
//! its pages in little-endian order, times in seconds since 2001.

use super::CoreImportedCookie;

const COOKIE_HEADER: usize = 56;
/// Seconds from 1970 to 2001, and from 1601, where Chromium counts from, to 1970.
const REFERENCE_DATE: f64 = 978_307_200.0;
const UNIX_EPOCH: f64 = 11_644_473_600.0;

const SECURE: u32 = 0x1;
const HTTP_ONLY: u32 = 0x4;
const SAME_SITE: u32 = 0x38;
const SAME_SITE_LAX: u32 = 0x28;
const SAME_SITE_STRICT: u32 = 0x38;
/// On every cookie written since the file tells `None` from a site that said nothing.
const TELLS_SAME_SITE: u32 = 0x200;

/// The cookies in `data` that `now` (seconds since 1970) has not outlived; none from another kind of file.
pub fn cookies(data: &[u8], now: f64) -> Vec<CoreImportedCookie> {
    read(data, now).unwrap_or_default()
}

fn read(data: &[u8], now: f64) -> Option<Vec<CoreImportedCookie>> {
    let count = usize::try_from(u32::from_be_bytes(*data.strip_prefix(b"cook")?.first_chunk()?)).ok()?;
    let sizes = data.get(8..8 + count.checked_mul(4)?)?;
    let mut pages = data.get(8 + sizes.len()..)?;
    let mut cookies = Vec::new();
    for size in sizes.as_chunks::<4>().0 {
        let (page, rest) = pages.split_at_checked(u32::from_be_bytes(*size) as usize)?;
        pages = rest;
        let count = number(page, 4)? as usize;
        cookies.extend((0..count).map_while(|index| number(page, 8 + index * 4)).filter_map(|offset| {
            let record = page.get(offset as usize..)?;
            cookie(record.get(..number(record, 0)? as usize)?, now)
        }));
    }
    Some(cookies)
}

fn number(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*data.get(at..)?.first_chunk()?))
}

fn cookie(record: &[u8], now: f64) -> Option<CoreImportedCookie> {
    let text = |at: usize| {
        let start = number(record, at)? as usize;
        let rest = record.get(start.max(COOKIE_HEADER)..)?;
        let end = rest.iter().position(|byte| *byte == 0)?;
        String::from_utf8(rest[..end].to_vec()).ok()
    };
    let expires = f64::from_le_bytes(*record.get(40..)?.first_chunk()?) + REFERENCE_DATE;
    if expires <= now {
        return None;
    }
    let flags = number(record, 8)?;
    let is_secure = flags & SECURE != 0;
    let same_site = match flags & SAME_SITE {
        SAME_SITE_LAX => 1,
        SAME_SITE_STRICT => 2,
        // Chromium refuses None without Secure.
        0 if flags & TELLS_SAME_SITE != 0 && is_secure => 0,
        _ => -1,
    };
    Some(CoreImportedCookie {
        host: text(16)?,
        name: text(20)?,
        value: text(28)?,
        path: text(24)?,
        expires: ((expires + UNIX_EPOCH) * 1_000_000.0) as i64,
        is_secure,
        is_http_only: flags & HTTP_ONLY != 0,
        same_site,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Written by macOS 26 for a program that set these cookies on 2026-12-28, each for 100 days.
    const FILE: &[u8] = include_bytes!("../../tests/fixtures/system.binarycookies");
    const THAT_DAY: f64 = 1_798_481_000.0;

    #[test]
    fn the_systems_file_gives_every_cookie_with_its_rules() {
        let mut found = cookies(FILE, THAT_DAY);
        found.sort_by(|a, b| a.value.cmp(&b.value));
        let rules: Vec<_> = found
            .iter()
            .map(|cookie| {
                let flags = (cookie.is_secure, cookie.is_http_only, cookie.same_site);
                (cookie.host.as_str(), cookie.name.as_str(), cookie.value.as_str(), cookie.path.as_str(), flags)
            })
            .collect();
        assert_eq!(
            rules,
            [
                ("host.example", "lax", "1", "/", (true, true, 1)),
                ("host.example", "strict", "2", "/in", (false, false, 2)),
                (".wide.example", "none", "3", "/", (true, false, 0)),
                ("plain.example", "plain", "4", "/", (false, false, -1)),
            ]
        );
        let days = (found[0].expires as f64 / 1_000_000.0 - UNIX_EPOCH - THAT_DAY) / 86_400.0;
        assert!((99.9..100.1).contains(&days), "{days}");
        assert!(cookies(FILE, THAT_DAY + 101.0 * 86_400.0).is_empty());
    }

    #[test]
    fn a_cut_or_foreign_file_gives_what_it_can() {
        assert!(cookies(b"SQLite format 3\0", 0.0).is_empty());
        for length in 0..FILE.len() {
            assert!(cookies(&FILE[..length], THAT_DAY).len() <= 4);
        }
    }
}
