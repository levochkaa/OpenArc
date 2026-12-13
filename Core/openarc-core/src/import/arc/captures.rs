//! Arc's captures: `StorableCaptures.json` lists them (alternating identities and items, each with the page's
//! address, its text and when it was taken, in seconds since 2001) and the `Captures` folder beside it holds
//! their pictures, each named for its capture.

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::import::foundation::{self as f};
use crate::import::sidebar::{identifier, string};

const SINCE_2001: f64 = 978_307_200.0;

/// A capture whose picture is on disk.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreImportedCapture {
    /// Seconds since 1970.
    pub created_at: f64,
    pub page_url: Option<String>,
    pub title: Option<String>,
    /// The picture's file; PNG, or another format the platform reads.
    pub image_path: String,
}

/// The captures of `StorableCaptures.json` in `arc_folder` with a picture in its `Captures` folder.
pub fn read(arc_folder: &Path) -> Vec<CoreImportedCapture> {
    let Some(root) = f::contents(&arc_folder.join("StorableCaptures.json")).as_deref().and_then(f::parse_json) else {
        return Vec::new();
    };
    let folder = arc_folder.join("Captures");
    if folder.is_symlink() {
        return Vec::new();
    }
    let files: Vec<PathBuf> = std::fs::read_dir(&folder)
        .map(|listing| {
            listing
                .filter_map(Result::ok)
                .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
                .map(|entry| entry.path())
                .collect()
        })
        .unwrap_or_default();
    f::list(root.get("items"))
        .iter()
        .filter_map(Value::as_object)
        .filter_map(|item| {
            let id = identifier(item.get("id"))?;
            // The picture is named for the capture, with or without an extension.
            let image = files.iter().find(|file| {
                file.file_stem().is_some_and(|stem| f::uppercased(&stem.to_string_lossy()) == id)
                    || file.file_name().is_some_and(|name| f::uppercased(&name.to_string_lossy()).starts_with(&id))
            })?;
            let created_at = f::double(item.get("createdDate")).map_or(0.0, |date| date + SINCE_2001);
            if !(0.0..i64::MAX as f64).contains(&created_at) {
                return None;
            }
            Some(CoreImportedCapture {
                created_at,
                page_url: string(item.get("url")).filter(|url| f::url_scheme(url).is_some()),
                title: string(item.get("text")),
                image_path: image.to_string_lossy().into_owned(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captures_with_a_picture_come_over() {
        let nanos =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_nanos());
        let folder = std::env::temp_dir().join(format!("openarc-arc-captures-{nanos}"));
        std::fs::create_dir_all(folder.join("Captures")).unwrap();
        std::fs::write(folder.join("Captures/aa-11.png"), b"\x89PNG").unwrap();
        let file = r#"{"version": 1, "items": [
            "AA-11", {"id": "AA-11", "url": "https://page.example/", "createdDate": 10.0, "text": "Quote"},
            "BB-22", {"id": "BB-22", "url": "https://other.example/", "createdDate": 20.0}
        ]}"#;
        std::fs::write(folder.join("StorableCaptures.json"), file).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(folder.join("StorableCaptures.json"), folder.join("Captures/bb-22.png")).unwrap();
        let captures = read(&folder);
        assert_eq!(captures.len(), 1);
        assert_eq!(captures[0].page_url.as_deref(), Some("https://page.example/"));
        assert_eq!(captures[0].title.as_deref(), Some("Quote"));
        assert_eq!(captures[0].created_at, 10.0 + SINCE_2001);
        assert!(captures[0].image_path.ends_with("aa-11.png"));
        std::fs::remove_dir_all(&folder).ok();
    }
}
