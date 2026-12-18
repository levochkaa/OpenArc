//! The release of pi (github.com/earendil-works/pi) the chat runs, for each platform (`BrowserChatAgentRelease`).
//! The app does not carry it: the person installs it from the chat or Settings, the download must match the
//! checksum, and it is unpacked beside the final folder and moved in place, so a half-unpacked release never looks
//! installed. Every release lives in `pi-<version>/pi` under the agent's folder, with the program in it.

use std::{
    io::Read,
    path::{Component, Path, PathBuf},
};

use sha2::{Digest, Sha256};

pub const VERSION: &str = "1.10.0";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Archive {
    /// A `.tar.gz` with the `pi` folder in it.
    TarGz,
    /// A `.zip` with the folder's contents at its top.
    Zip,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentRelease {
    pub version: &'static str,
    pub url: String,
    pub sha256: &'static str,
    /// Bytes to download, for the button and the progress bar.
    pub size: u64,
    pub archive: Archive,
    /// The program's name in the release's folder.
    pub program: &'static str,
}

/// The release for `os` ("macos", "linux", "windows") on `arch` ("aarch64", "x86_64"), as Rust names them.
pub fn current(os: &str, arch: &str) -> Option<AgentRelease> {
    let (asset, sha256, size) = match (os, arch) {
        ("macos", "aarch64") => {
            ("pi-darwin-arm64.tar.gz", "f62b267c3f5a47b5cf2c560f883b599f530be1729e5a33b4df4769e9b32b1f8f", 48_220_918)
        }
        ("macos", "x86_64") => {
            ("pi-darwin-x64.tar.gz", "ef00212bb6347f81c9c0ab1fde4d07ba958ffb26078e07e6c6202ab1907fe4e6", 50_728_611)
        }
        ("linux", "x86_64") => {
            ("pi-linux-x64.tar.gz", "9d3ab63c88f9974b74526b206592f50b2ef6e5858a5016d174a0234b28a6bd82", 59_061_180)
        }
        ("linux", "aarch64") => {
            ("pi-linux-arm64.tar.gz", "8a481b3a167f8442813e2263b1f6025a99480ac39b1d02f841b4627a8b2aaaba", 58_927_410)
        }
        ("windows", "x86_64") => {
            ("pi-windows-x64.zip", "ebfb395df6253aebf410f1efb27c8bc763d126b525f6a6b0adef6b952e5761cb", 62_081_072)
        }
        ("windows", "aarch64") => {
            ("pi-windows-arm64.zip", "28cd1c08118f53f643067af6f10b035cfa23138613da4356f67543400ed6f527", 56_756_807)
        }
        _ => return None,
    };
    Some(AgentRelease {
        version: VERSION,
        url: format!("https://github.com/earendil-works/pi/releases/download/v{VERSION}/{asset}"),
        sha256,
        size,
        archive: if asset.ends_with(".zip") { Archive::Zip } else { Archive::TarGz },
        program: if os == "windows" { "pi.exe" } else { "pi" },
    })
}

impl AgentRelease {
    /// The installed release's folder under the agent's folder: the program and the files it reads next to it.
    pub fn directory(&self, root: &Path) -> PathBuf {
        root.join(format!("pi-{}", self.version)).join("pi")
    }

    pub fn executable(&self, root: &Path) -> PathBuf {
        self.directory(root).join(self.program)
    }

    pub fn is_installed(&self, root: &Path) -> bool {
        self.executable(root).is_file()
    }

    /// Checks the archive, unpacks it beside the final folder and moves it in place; older releases go. The archive
    /// is deleted either way.
    pub fn install(&self, archive: &Path, root: &Path) -> Result<(), InstallFailure> {
        let result = self.install_kept(archive, root);
        let _ = std::fs::remove_file(archive);
        result
    }

    fn install_kept(&self, archive: &Path, root: &Path) -> Result<(), InstallFailure> {
        if sha256_of(archive).map_err(|_| InstallFailure::Unpack)? != self.sha256 {
            return Err(InstallFailure::Checksum);
        }
        std::fs::create_dir_all(root).map_err(|_| InstallFailure::Unpack)?;
        let staging = root.join(format!(".unpack-{}", super::files::uuid()));
        let unpacked = (|| {
            let file = std::fs::File::open(archive)?;
            match self.archive {
                Archive::TarGz => unpack_tar(flate2::read::GzDecoder::new(file), &staging),
                Archive::Zip => unpack_zip(file, &staging.join("pi")),
            }
        })();
        if unpacked.is_err() || !staging.join("pi").join(self.program).is_file() {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(InstallFailure::Unpack);
        }
        let last = root.join(format!("pi-{}", self.version));
        let _ = std::fs::remove_dir_all(&last);
        if std::fs::rename(&staging, &last).is_err() {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(InstallFailure::Unpack);
        }
        if let Ok(entries) = std::fs::read_dir(root) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with("pi-") && entry.path() != last {
                    let _ = std::fs::remove_dir_all(entry.path());
                }
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallFailure {
    Checksum,
    Unpack,
}

/// The SHA-256 of a file, read in pieces, in lowercase hex.
pub fn sha256_of(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1 << 20];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect())
}

/// A path inside the archive as a relative one, or `None` for one that would leave the folder.
fn safe_relative(name: &str) -> Option<PathBuf> {
    let path = Path::new(name);
    let mut relative = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => relative.push(part),
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!relative.as_os_str().is_empty()).then_some(relative)
}

fn invalid(message: &str) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, message.to_owned())
}

/// A tar stream's folders and files (ustar and GNU, with long names), each file's mode kept on Unix.
fn unpack_tar(mut reader: impl Read, destination: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(destination)?;
    let mut long_name: Option<String> = None;
    let mut header = [0u8; 512];
    loop {
        if reader.read_exact(&mut header).is_err() {
            return Ok(());
        }
        if header.iter().all(|byte| *byte == 0) {
            return Ok(());
        }
        let field = |range: std::ops::Range<usize>| {
            let bytes = &header[range];
            let end = bytes.iter().position(|byte| *byte == 0).unwrap_or(bytes.len());
            String::from_utf8_lossy(&bytes[..end]).into_owned()
        };
        let octal = |range: std::ops::Range<usize>| u64::from_str_radix(field(range).trim(), 8).unwrap_or(0);
        let size = octal(124..136);
        let mode = octal(100..108) as u32;
        let kind = header[156];
        let prefix = field(345..500);
        let name = field(0..100);
        let name =
            long_name.take().unwrap_or_else(|| if prefix.is_empty() { name } else { format!("{prefix}/{name}") });
        let mut data = Vec::new();
        let padded = size.div_ceil(512) * 512;
        let mut body = (&mut reader).take(padded);
        match kind {
            b'L' | b'x' | b'0' | 0 | b'7' => {
                body.by_ref().take(size).read_to_end(&mut data)?;
                std::io::copy(&mut body, &mut std::io::sink())?;
            }
            _ => {
                std::io::copy(&mut body, &mut std::io::sink())?;
            }
        }
        match kind {
            b'L' => long_name = Some(String::from_utf8_lossy(&data).trim_end_matches('\0').to_owned()),
            b'x' => {
                // A pax header's `path` names the next entry.
                let text = String::from_utf8_lossy(&data);
                for record in text.lines() {
                    if let Some((_, value)) = record.split_once(" path=") {
                        long_name = Some(value.to_owned());
                    }
                }
            }
            b'5' => {
                let path = destination.join(safe_relative(&name).ok_or_else(|| invalid("unsafe path"))?);
                std::fs::create_dir_all(path)?;
            }
            b'0' | 0 | b'7' => {
                let path = destination.join(safe_relative(&name).ok_or_else(|| invalid("unsafe path"))?);
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::write(&path, &data)?;
                set_mode(&path, mode);
            }
            // Links and the rest: a release has none.
            _ => {}
        }
    }
}

fn unpack_zip(file: std::fs::File, destination: &Path) -> std::io::Result<()> {
    let mut archive = zip::ZipArchive::new(file).map_err(|error| invalid(&error.to_string()))?;
    std::fs::create_dir_all(destination)?;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|error| invalid(&error.to_string()))?;
        let relative = safe_relative(entry.name()).ok_or_else(|| invalid("unsafe path"))?;
        let path = destination.join(relative);
        if entry.is_dir() {
            std::fs::create_dir_all(&path)?;
            continue;
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut output = std::fs::File::create(&path)?;
        std::io::copy(&mut entry, &mut output)?;
        if let Some(mode) = entry.unix_mode() {
            set_mode(&path, mode);
        }
    }
    Ok(())
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt as _;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode & 0o777));
}

#[cfg(not(unix))]
fn set_mode(_path: &Path, _mode: u32) {}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("openarc-chat-release-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn tar_entry(out: &mut Vec<u8>, name: &str, kind: u8, data: &[u8], mode: u32) {
        let mut header = [0u8; 512];
        header[..name.len()].copy_from_slice(name.as_bytes());
        header[100..107].copy_from_slice(format!("{mode:07o}").as_bytes());
        header[124..135].copy_from_slice(format!("{:011o}", data.len()).as_bytes());
        header[156] = kind;
        header[257..263].copy_from_slice(b"ustar ");
        out.extend_from_slice(&header);
        out.extend_from_slice(data);
        out.extend(std::iter::repeat_n(0, data.len().div_ceil(512) * 512 - data.len()));
    }

    fn release(archive: Archive, sha256: &'static str) -> AgentRelease {
        AgentRelease { version: "9.9.9", url: String::new(), sha256, size: 0, archive, program: "pi" }
    }

    #[test]
    fn every_platform_has_its_release() {
        for (os, arch) in [("macos", "aarch64"), ("linux", "x86_64"), ("windows", "x86_64")] {
            let release = current(os, arch).unwrap();
            assert!(release.url.ends_with(if os == "windows" { ".zip" } else { ".tar.gz" }));
        }
        assert_eq!(current("windows", "x86_64").unwrap().program, "pi.exe");
        assert_eq!(current("freebsd", "x86_64"), None);
    }

    #[test]
    fn a_tar_gz_installs_once_its_checksum_matches() {
        let root = scratch("tar");
        let mut tar = Vec::new();
        tar_entry(&mut tar, "pi/", b'5', b"", 0o755);
        let long = format!("pi/{}/file", "d".repeat(120));
        tar_entry(&mut tar, "././@LongLink", b'L', long.as_bytes(), 0o644);
        tar_entry(&mut tar, "ignored", b'0', b"deep", 0o644);
        tar_entry(&mut tar, "pi/pi", b'0', b"#!/bin/sh\necho pi\n", 0o755);
        tar.extend_from_slice(&[0; 1024]);
        let archive = root.join("pi.tar.gz");
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        encoder.write_all(&tar).unwrap();
        std::fs::write(&archive, encoder.finish().unwrap()).unwrap();
        let sha = sha256_of(&archive).unwrap();
        let agent = root.join("ChatAgent");
        std::fs::create_dir_all(agent.join("pi-1.0.0")).unwrap();
        let wrong = release(Archive::TarGz, "00");
        assert_eq!(wrong.install(&archive, &agent), Err(InstallFailure::Checksum));
        assert!(!archive.exists());
        std::fs::write(&archive, {
            let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
            encoder.write_all(&tar).unwrap();
            encoder.finish().unwrap()
        })
        .unwrap();
        let sha: &'static str = Box::leak(sha.into_boxed_str());
        let good = release(Archive::TarGz, sha);
        good.install(&archive, &agent).unwrap();
        assert!(good.is_installed(&agent));
        assert_eq!(std::fs::read(agent.join("pi-9.9.9").join(&long)).unwrap(), b"deep");
        assert!(!agent.join("pi-1.0.0").exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(good.executable(&agent)).unwrap().permissions().mode();
            assert_eq!(mode & 0o111, 0o111);
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_zip_unpacks_into_the_release_folder() {
        let root = scratch("zip");
        let archive = root.join("pi.zip");
        {
            let mut writer = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
            let options = zip::write::SimpleFileOptions::default();
            writer.add_directory("assets/", options).unwrap();
            writer.start_file("pi", options).unwrap();
            writer.write_all(b"MZ").unwrap();
            writer.start_file("assets/a.png", options).unwrap();
            writer.write_all(b"png").unwrap();
            writer.finish().unwrap();
        }
        let sha: &'static str = Box::leak(sha256_of(&archive).unwrap().into_boxed_str());
        let agent = root.join("ChatAgent");
        let zipped = release(Archive::Zip, sha);
        zipped.install(&archive, &agent).unwrap();
        assert_eq!(std::fs::read(zipped.executable(&agent)).unwrap(), b"MZ");
        assert!(zipped.directory(&agent).join("assets/a.png").is_file());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn paths_stay_inside() {
        assert_eq!(safe_relative("pi/../../x"), None);
        assert_eq!(safe_relative("/etc/x"), None);
        assert_eq!(safe_relative("./pi/pi"), Some(PathBuf::from("pi/pi")));
    }
}
