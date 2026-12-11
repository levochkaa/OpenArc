//! Linux: the home's trash of the freedesktop.org trash specification (`$XDG_DATA_HOME/Trash`, else
//! `~/.local/share/Trash`), where file managers show and restore what lies in it. Its tests run on every system.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::{
    io,
    path::{Path, PathBuf},
};

/// The home trash's folder.
fn trash_folder() -> io::Result<PathBuf> {
    let data = std::env::var_os("XDG_DATA_HOME")
        .filter(|data| !data.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no home"))?;
    Ok(data.join("Trash"))
}

/// Moves `path` into the home trash with its `.trashinfo` (where it was and when), under a name no other trashed
/// file has. A file on another file system than the trash's stays and answers an error, as the specification
/// gives such files a trash of their own there.
pub fn trash(path: &Path) -> io::Result<()> {
    trash_into(path, &trash_folder()?, &deletion_date())
}

fn trash_into(path: &Path, trash: &Path, date: &str) -> io::Result<()> {
    let path = std::path::absolute(path)?;
    let name = path.file_name().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no file name"))?;
    let (files, info) = (trash.join("files"), trash.join("info"));
    std::fs::create_dir_all(&files)?;
    std::fs::create_dir_all(&info)?;
    let name = name.to_string_lossy();
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem.to_owned(), format!(".{extension}")),
        _ => (name.to_string(), String::new()),
    };
    for attempt in 0..10_000 {
        let chosen = if attempt == 0 { name.to_string() } else { format!("{stem}.{attempt}{extension}") };
        let record = info.join(format!("{chosen}.trashinfo"));
        // The record is made first and only if new, which claims the name.
        let mut file = match std::fs::OpenOptions::new().write(true).create_new(true).open(&record) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        };
        use std::io::Write as _;
        let written = write!(file, "[Trash Info]\nPath={}\nDeletionDate={date}\n", encoded(&path));
        drop(file);
        let moved = written.and_then(|()| std::fs::rename(&path, files.join(&chosen)));
        if let Err(error) = moved {
            let _ = std::fs::remove_file(&record);
            return Err(error);
        }
        return Ok(());
    }
    Err(io::Error::new(io::ErrorKind::AlreadyExists, "the trash has too many files of that name"))
}

/// The path percent-encoded as the specification's `Path` key takes it: bytes outside unreserved characters and `/`
/// escaped.
fn encoded(path: &Path) -> String {
    let text = path.to_string_lossy();
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Now in local time as `YYYY-MM-DDThh:mm:ss`.
fn deletion_date() -> String {
    let seconds =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_secs() as i64)
            + crate::utc_offset_seconds();
    let (days, time) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    // Days since 1970 to a civil date (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 { month_index + 3 } else { month_index - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}", time / 3600, time % 3600 / 60, time % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let nanos =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_nanos());
        let folder = std::env::temp_dir().join(format!("openarc-trash-{name}-{nanos}"));
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn a_file_goes_into_the_trash_with_where_it_was() {
        let root = folder("one");
        let file = root.join("report 1.pdf");
        std::fs::write(&file, "x").unwrap();
        let trash = root.join("Trash");
        trash_into(&file, &trash, "2026-12-12T03:04:05").unwrap();
        assert!(!file.exists());
        assert!(trash.join("files/report 1.pdf").exists());
        let info = std::fs::read_to_string(trash.join("info/report 1.pdf.trashinfo")).unwrap();
        assert!(info.starts_with("[Trash Info]\n"));
        assert!(info.contains("/report%201.pdf\n"));
        assert!(info.contains("DeletionDate=2026-12-12T03:04:05\n"));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_second_file_of_the_same_name_takes_a_number() {
        let root = folder("two");
        let trash = root.join("Trash");
        for _ in 0..2 {
            let file = root.join("photo.png");
            std::fs::write(&file, "x").unwrap();
            trash_into(&file, &trash, "2026-12-12T03:04:05").unwrap();
        }
        assert!(trash.join("files/photo.png").exists());
        assert!(trash.join("files/photo.1.png").exists());
        assert!(trash.join("info/photo.1.png.trashinfo").exists());
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn the_date_reads_as_the_specification_writes_it() {
        let date = deletion_date();
        assert_eq!(date.len(), 19);
        assert_eq!(&date[4..5], "-");
        assert_eq!(&date[10..11], "T");
    }
}
