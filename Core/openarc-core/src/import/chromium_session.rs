//! The windows a Chromium browser had open, from its session files: which tabs are pinned, their groups, and the extra
//! data forks add (Vivaldi's and Opera's workspaces).
//!
//! `Sessions/Session_<time>` starts with `SNSS` and a version, then holds records: a 16-bit length, a command, its
//! payload. `Sessions_Encrypted` holds the same with a 32-bit length and each record sealed as saved passwords are;
//! Chromium writes both while it moves to the second. Replaying the commands gives the windows as they were last.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use super::CoreImportSource;
use super::foundation as f;
use super::sealed::ChromiumKeys;

const SIGNATURE: &[u8] = b"SNSS";
const PLAIN_VERSIONS: [i32; 2] = [1, 3];
const SEALED_VERSION: i32 = 5;
/// The most of one session file that is read.
const MAXIMUM_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionTab {
    pub pinned: bool,
    pub url: String,
    pub title: String,
    pub group: Option<Token>,
    pub extra: HashMap<String, String>,
}

pub type Token = (u64, u64);

/// The name Vivaldi's extra data of a tab goes by in [`SessionTab::extra`].
pub const VIVALDI_EXTRA: &str = "viv_ext_data";

/// Forks number some commands their own way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialect {
    Chromium,
    /// Two commands of its own, 21 and 22, move Chromium's up.
    Vivaldi,
    /// Its own numbers for the mark of a full write and for extra data.
    Opera,
}

impl Dialect {
    pub fn of(source: CoreImportSource) -> Self {
        match source {
            CoreImportSource::Vivaldi => Self::Vivaldi,
            CoreImportSource::Opera | CoreImportSource::OperaGx => Self::Opera,
            _ => Self::Chromium,
        }
    }

    /// Chromium's number for the command.
    fn command(self, number: u8) -> Command {
        match (self, number) {
            (Self::Vivaldi, 21) => Command::VivaldiExtra,
            (Self::Vivaldi, 22) => Command::Other,
            (Self::Vivaldi, 23..=250) => Command::of(number - 2),
            (Self::Opera, 252) => Command::Complete,
            (Self::Opera, 255) => Command::Extra,
            _ => Command::of(number),
        }
    }
}

enum Command {
    Window,
    Position,
    PagesAfterGone,
    Page,
    Selected,
    PagesBeforeGone,
    PagesGone,
    Pinned,
    TabClosed,
    WindowClosed,
    Group,
    GroupLook,
    Extra,
    VivaldiExtra,
    /// Everything before this mark is the whole session.
    Complete,
    Other,
}

impl Command {
    fn of(number: u8) -> Self {
        match number {
            0 => Self::Window,
            2 => Self::Position,
            5 => Self::PagesAfterGone,
            6 => Self::Page,
            7 => Self::Selected,
            11 => Self::PagesBeforeGone,
            12 => Self::Pinned,
            16 => Self::TabClosed,
            17 => Self::WindowClosed,
            24 => Self::PagesGone,
            25 => Self::Group,
            27 => Self::GroupLook,
            33 => Self::Extra,
            255 => Self::Complete,
            _ => Self::Other,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Session {
    /// Every open tab, window by window, in the order of its tab strip.
    pub tabs: Vec<SessionTab>,
    /// Titles of the tab groups.
    pub groups: HashMap<Token, String>,
}

/// The newest session of the profile that reads: the plain file, or the sealed one where a browser keeps only that.
/// `None` when there is none, or only sealed ones `keys` do not open.
pub fn session(profile_directory: &Path, dialect: Dialect, keys: Option<&ChromiumKeys>) -> Option<Session> {
    files(profile_directory).into_iter().find_map(|file| read(&file, dialect, keys))
}

/// Whether only the browser's key opens the profile's newest session.
pub fn needs_key(profile_directory: &Path) -> bool {
    let files = files(profile_directory);
    !files.is_empty() && !files.iter().any(|file| read(file, Dialect::Chromium, None).is_some())
}

/// Session files, newest first; of one time, the plain file first.
fn files(profile_directory: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for (folder, sealed) in [("Sessions", false), ("Sessions_Encrypted", true)] {
        let folder = profile_directory.join(folder);
        for name in f::names(&folder).unwrap_or_default() {
            if let Some(time) = name.strip_prefix("Session_").and_then(|time| time.parse::<i64>().ok()) {
                found.push((std::cmp::Reverse(time / SAME_WRITE), sealed, std::cmp::Reverse(time), folder.join(name)));
            }
        }
    }
    found.sort();
    found.into_iter().map(|(_, _, _, file)| file).collect()
}

/// The plain and the sealed file of one session are named milliseconds apart; the names count microseconds.
const SAME_WRITE: i64 = 60_000_000;

fn read(file: &Path, dialect: Dialect, keys: Option<&ChromiumKeys>) -> Option<Session> {
    if std::fs::metadata(file).ok()?.len() > MAXIMUM_BYTES {
        return None;
    }
    replay(&commands(&f::contents(file)?, keys)?, dialect)
}

/// Each command and its payload. `None` for another kind of file, or a sealed one whose first record stays shut.
fn commands(data: &[u8], keys: Option<&ChromiumKeys>) -> Option<Vec<(u8, Vec<u8>)>> {
    let mut reader = Reader(data.strip_prefix(SIGNATURE)?);
    let version = reader.int()?;
    let sealed = version == SEALED_VERSION;
    if !sealed && !PLAIN_VERSIONS.contains(&version) {
        return None;
    }
    let keys = if sealed { Some(keys?) } else { None };
    let mut result = Vec::new();
    loop {
        let length = if sealed { reader.int().and_then(|length| usize::try_from(length).ok()) } else { reader.short() };
        // A browser that is running may have written half of the last record.
        let Some(record) = length.and_then(|length| reader.take(length)) else { break };
        let opened;
        let record = match keys {
            Some(keys) => match keys.open(record) {
                Ok(plain) => {
                    opened = plain;
                    opened.as_slice()
                }
                Err(_) if result.is_empty() => return None,
                Err(_) => break,
            },
            None => record,
        };
        let Some((command, payload)) = record.split_first() else { continue };
        result.push((*command, payload.to_vec()));
    }
    Some(result)
}

#[derive(Default)]
struct TabState {
    window: i32,
    position: i32,
    selected: i32,
    pages: BTreeMap<i32, (String, String)>,
    pinned: bool,
    group: Option<Token>,
    extra: HashMap<String, String>,
}

/// `None` when the browser never finished the file's first full write.
fn replay(commands: &[(u8, Vec<u8>)], dialect: Dialect) -> Option<Session> {
    let mut tabs: BTreeMap<i32, TabState> = BTreeMap::new();
    let mut groups = HashMap::new();
    let mut closed_windows = Vec::new();
    let mut complete = false;
    for (command, payload) in commands {
        // A record that does not read is left out, as Chromium does with a command it does not know.
        let _ = apply(dialect.command(*command), payload, &mut tabs, &mut groups, &mut closed_windows, &mut complete);
    }
    if !complete {
        return None;
    }
    let mut open: Vec<TabState> = tabs.into_values().filter(|tab| !closed_windows.contains(&tab.window)).collect();
    open.sort_by_key(|tab| (tab.window, tab.position));
    let tabs = open
        .into_iter()
        .filter_map(|mut tab| {
            let shown = tab.pages.range(tab.selected..).next().or_else(|| tab.pages.last_key_value());
            let (url, title) = shown.map(|(_, page)| page.clone())?;
            Some(SessionTab { pinned: tab.pinned, url, title, group: tab.group, extra: std::mem::take(&mut tab.extra) })
        })
        .collect();
    Some(Session { tabs, groups })
}

fn apply(
    command: Command,
    payload: &[u8],
    tabs: &mut BTreeMap<i32, TabState>,
    groups: &mut HashMap<Token, String>,
    closed_windows: &mut Vec<i32>,
    complete: &mut bool,
) -> Option<()> {
    let mut reader = Reader(payload);
    match command {
        Command::Complete => *complete = true,
        Command::Window => {
            let window = reader.int()?;
            tabs.entry(reader.int()?).or_default().window = window;
        }
        Command::Position => {
            let tab = reader.int()?;
            tabs.entry(tab).or_default().position = reader.int()?;
        }
        Command::PagesAfterGone => {
            let tab = tabs.entry(reader.int()?).or_default();
            let index = reader.int()?;
            tab.pages.retain(|page, _| *page < index);
        }
        // A pickle, which starts with its length, as the others below.
        Command::Page => {
            reader.int()?;
            let tab = tabs.entry(reader.int()?).or_default();
            let index = reader.int()?;
            let page = (reader.text()?, reader.text16().unwrap_or_default());
            tab.pages.insert(index, page);
        }
        Command::Selected => {
            let tab = reader.int()?;
            tabs.entry(tab).or_default().selected = reader.int()?;
        }
        // The first `count` pages are gone, or `count` of them from `index`; the ones after move up.
        Command::PagesBeforeGone | Command::PagesGone => {
            let tab = tabs.entry(reader.int()?).or_default();
            let index = if matches!(command, Command::PagesGone) { reader.int()? } else { 0 };
            let count = reader.int()?;
            if index < 0 || count <= 0 {
                return None;
            }
            let end = index.checked_add(count)?;
            if tab.selected >= end {
                tab.selected -= count;
            } else if tab.selected >= index {
                tab.selected = (index - 1).max(0);
            }
            tab.pages = std::mem::take(&mut tab.pages)
                .into_iter()
                .filter(|(page, _)| !(index..end).contains(page))
                .map(|(page, value)| (if page >= end { page - count } else { page }, value))
                .collect();
        }
        Command::Pinned => {
            let tab = reader.int()?;
            tabs.entry(tab).or_default().pinned = reader.byte()? != 0;
        }
        Command::TabClosed => {
            tabs.remove(&reader.int()?);
        }
        Command::WindowClosed => closed_windows.push(reader.int()?),
        // A C structure, padded.
        Command::Group => {
            let tab = reader.int()?;
            reader.int()?;
            let token = (reader.long()?, reader.long()?);
            tabs.entry(tab).or_default().group = (reader.byte()? != 0).then_some(token);
        }
        Command::GroupLook => {
            reader.int()?;
            let token = (reader.long()?, reader.long()?);
            groups.insert(token, reader.text16()?);
        }
        Command::Extra => {
            reader.int()?;
            let tab = reader.int()?;
            let name = reader.text()?;
            tabs.entry(tab).or_default().extra.insert(name, reader.text()?);
        }
        Command::VivaldiExtra => {
            reader.int()?;
            let tab = reader.int()?;
            tabs.entry(tab).or_default().extra.insert(VIVALDI_EXTRA.to_owned(), reader.text()?);
        }
        Command::Other => {}
    }
    Some(())
}

/// Little-endian values of a session file; a pickle pads each to four bytes.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(taken)
    }

    fn byte(&mut self) -> Option<u8> {
        self.take(1).map(|bytes| bytes[0])
    }

    fn short(&mut self) -> Option<usize> {
        Some(usize::from(u16::from_le_bytes(self.take(2)?.try_into().ok()?)))
    }

    fn int(&mut self) -> Option<i32> {
        Some(i32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    fn long(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }

    fn padded(&mut self, count: usize) -> Option<&'a [u8]> {
        let bytes = self.take(count)?;
        let padding = (4 - count % 4) % 4;
        self.0 = self.0.get(padding..).unwrap_or_default();
        Some(bytes)
    }

    fn text(&mut self) -> Option<String> {
        let count = usize::try_from(self.int()?).ok()?;
        Some(String::from_utf8_lossy(self.padded(count)?).into_owned())
    }

    fn text16(&mut self) -> Option<String> {
        let count = usize::try_from(self.int()?).ok()?.checked_mul(2)?;
        let units = self.padded(count)?.chunks_exact(2).map(|unit| u16::from_le_bytes([unit[0], unit[1]]));
        Some(char::decode_utf16(units).map(|unit| unit.unwrap_or(char::REPLACEMENT_CHARACTER)).collect())
    }
}

/// Writes session files as the browsers do, for tests.
#[cfg(test)]
pub mod fixture {
    pub struct SessionFile {
        records: Vec<Vec<u8>>,
    }

    fn padded(mut bytes: Vec<u8>) -> Vec<u8> {
        bytes.resize(bytes.len().next_multiple_of(4), 0);
        bytes
    }

    pub fn text(text: &str) -> Vec<u8> {
        padded([&i32::try_from(text.len()).unwrap().to_le_bytes(), text.as_bytes()].concat())
    }

    pub fn text16(text: &str) -> Vec<u8> {
        let units: Vec<u16> = text.encode_utf16().collect();
        let bytes: Vec<u8> = units.iter().flat_map(|unit| unit.to_le_bytes()).collect();
        padded([&i32::try_from(units.len()).unwrap().to_le_bytes()[..], &bytes].concat())
    }

    impl SessionFile {
        pub fn new() -> Self {
            Self { records: Vec::new() }
        }

        pub fn ints(mut self, command: u8, values: &[i32]) -> Self {
            let values: Vec<u8> = values.iter().flat_map(|value| value.to_le_bytes()).collect();
            self.records.push([&[command][..], &values].concat());
            self
        }

        pub fn pickle(mut self, command: u8, id: i32, rest: &[Vec<u8>]) -> Self {
            let body = [&id.to_le_bytes()[..], &rest.concat()].concat();
            let length = i32::try_from(body.len()).unwrap().to_le_bytes();
            self.records.push([&[command][..], &length, &body].concat());
            self
        }

        /// A tab at `position` of window 1 on a page titled `title`.
        pub fn tab(self, id: i32, position: i32, url: &str, title: &str) -> Self {
            let page = [0i32.to_le_bytes().to_vec(), text(url), text16(title)];
            self.ints(0, &[1, id]).ints(2, &[id, position]).pickle(6, id, &page).ints(7, &[id, 0])
        }

        /// `seal` gives a sealed file.
        pub fn data(&self, seal: Option<&dyn Fn(&[u8]) -> Vec<u8>>) -> Vec<u8> {
            let mut data = [&b"SNSS"[..], &if seal.is_some() { 5i32 } else { 3 }.to_le_bytes()].concat();
            for record in &self.records {
                match seal {
                    Some(seal) => {
                        let sealed = seal(record);
                        data.extend(u32::try_from(sealed.len()).unwrap().to_le_bytes());
                        data.extend(sealed);
                    }
                    None => {
                        data.extend(u16::try_from(record.len()).unwrap().to_le_bytes());
                        data.extend(record);
                    }
                }
            }
            data
        }
    }

    /// An empty folder for one test's made-up profile, gone with it.
    pub struct Folder(pub std::path::PathBuf);

    impl Folder {
        pub fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("openarc-import-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&folder);
            std::fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }

        pub fn write(&self, name: &str, data: impl AsRef<[u8]>) {
            let file = self.0.join(name);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, data).unwrap();
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fixture::*;
    use super::*;

    fn group(tab: i32, token: (i32, i32)) -> [i32; 7] {
        [tab, 0, token.0, 0, token.1, 0, 1]
    }

    #[test]
    fn a_session_is_replayed_to_its_last_windows() {
        let home = Folder::new("session-replay");
        let look = [7u64.to_le_bytes().to_vec(), 9u64.to_le_bytes().to_vec(), text16("Группа")];
        // The look of a group starts with its identity, whose first half stands where other pickles have a tab's.
        let look = look.concat();
        let first = i32::from_le_bytes(look[..4].try_into().unwrap());
        let page = |index: i32, url: &str| [index.to_le_bytes().to_vec(), text(url), text16("Later")];
        let file = SessionFile::new()
            .tab(3, 2, "https://c.example/", "C")
            .tab(1, 1, "https://a.example/", "A")
            .tab(2, 0, "https://b.example/", "B")
            .tab(4, 3, "https://closed.example/", "Closed")
            .ints(12, &[2, 1])
            .ints(255, &[])
            .ints(25, &group(3, (7, 9)))
            .pickle(27, first, &[look[4..].to_vec()])
            // Two more pages, the first page dropped, back to the one before the last.
            .pickle(6, 1, &page(1, "https://a.example/1"))
            .pickle(6, 1, &page(2, "https://a.example/2"))
            .ints(7, &[1, 1])
            .ints(11, &[1, 1])
            .ints(16, &[4, 0, 0, 0]);
        let mut data = file.data(None);
        // The browser is still writing the last record.
        data.extend([40, 0, 6, 1]);
        home.write("Sessions/Session_13442000000000001", &data);
        home.write("Sessions/Tabs_13442000000000009", b"other");
        let session = session(&home.0, Dialect::Chromium, None).unwrap();
        let tabs: Vec<_> = session.tabs.iter().map(|tab| (tab.url.as_str(), tab.pinned, tab.group)).collect();
        assert_eq!(
            tabs,
            [
                ("https://b.example/", true, None),
                ("https://a.example/1", false, None),
                ("https://c.example/", false, Some((7, 9))),
            ]
        );
        assert_eq!(session.groups[&(7, 9)], "Группа");
    }

    #[test]
    fn a_sealed_session_takes_the_browsers_key_and_a_plain_one_comes_first() {
        let home = Folder::new("session-sealed");
        let key = super::super::sealed::linux_key(b"peanuts");
        let seal = |record: &[u8]| super::super::sealed::fixture::seal_cbc(b"v10", record, &key);
        let file = |url| SessionFile::new().tab(1, 0, url, "").ints(255, &[]);
        let sealed = file("https://sealed.example/").data(Some(&seal));
        home.write("Sessions_Encrypted/Session_13442000000000050", &sealed);
        assert!(needs_key(&home.0));
        assert_eq!(session(&home.0, Dialect::Chromium, None), None);
        let keys = ChromiumKeys::Linux { v11: Vec::new() };
        let url = |keys| session(&home.0, Dialect::Chromium, keys).unwrap().tabs.remove(0).url;
        assert_eq!(url(Some(&keys)), "https://sealed.example/");
        home.write("Sessions/Session_13442000000000001", &file("https://plain.example/").data(None));
        assert!(!needs_key(&home.0));
        assert_eq!(url(Some(&keys)), "https://plain.example/");
    }

    #[test]
    fn a_session_never_written_whole_gives_way_to_the_one_before() {
        let home = Folder::new("session-cut");
        let whole = SessionFile::new().tab(1, 0, "https://a.example/", "A").ints(255, &[]);
        home.write("Sessions/Session_13442000000000001", &whole.data(None));
        let cut = SessionFile::new().tab(1, 0, "https://b.example/", "B");
        home.write("Sessions/Session_13443000000000001", &cut.data(None));
        assert_eq!(session(&home.0, Dialect::Chromium, None).unwrap().tabs[0].url, "https://a.example/");
    }
}
