//! The macOS version a Mach-O binary the app loads needs: an engine's framework or the GPUI shell's library. Each
//! states it in its build version load command (`LC_BUILD_VERSION`, or `LC_VERSION_MIN_MACOSX` in older binaries),
//! and the app offers an engine or an interface only where the running system meets it. Universal binaries are read
//! by the slice for the running architecture. Only the headers are read, not the whole file.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

const MH_MAGIC_64: u32 = 0xfeed_facf;
const FAT_MAGIC: u32 = 0xcafe_babe;
const FAT_MAGIC_64: u32 = 0xcafe_babf;
const CPU_TYPE_ARM64: u32 = 0x0100_000c;
const CPU_TYPE_X86_64: u32 = 0x0100_0007;
const LC_BUILD_VERSION: u32 = 0x32;
const LC_VERSION_MIN_MACOSX: u32 = 0x24;
const PLATFORM_MACOS: u32 = 1;
const MACH_HEADER_64_SIZE: usize = 32;
/// Load commands of real binaries take a few kilobytes; more is not a binary this reads.
const MAX_LOAD_COMMANDS_SIZE: usize = 1 << 20;

/// A macOS version, as `OperatingSystemVersion` has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, uniffi::Record)]
pub struct CoreSystemVersion {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl CoreSystemVersion {
    pub const fn new(major: u32, minor: u32, patch: u32) -> Self {
        Self { major, minor, patch }
    }

    /// The `xxxx.yy.zz` nibbles of a Mach-O version field.
    fn from_packed(value: u32) -> Self {
        Self::new(value >> 16, (value >> 8) & 0xff, value & 0xff)
    }

    /// `13`, `14.4` or `15.0.1`: the version as a settings key or a command line names it. None when it is not one.
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.trim().split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = parts.next().map_or(Some(0), |part| part.parse().ok())?;
        let patch = parts.next().map_or(Some(0), |part| part.parse().ok())?;
        parts.next().is_none().then_some(Self::new(major, minor, patch))
    }
}

/// The oldest macOS the Mac app runs on, its deployment target in project.yml; the Chrome engine (Chromium's
/// `mac_deployment_target`) and WebKit, the system's, run there too.
pub const APP_MINIMUM: CoreSystemVersion = CoreSystemVersion::new(13, 0, 0);

/// The oldest macOS the Ladybird engine runs on: Ladybird's own build sets it (`CMAKE_OSX_DEPLOYMENT_TARGET`).
pub const LADYBIRD_MINIMUM: CoreSystemVersion = CoreSystemVersion::new(14, 4, 0);

/// The oldest macOS a release edition (docs/releasing.md) is offered on: the Ladybird edition's, Ladybird's, since
/// on an older Mac it would run only WebKit, the WebKit edition's whole. The full edition runs there without
/// Ladybird. `script/release_edition.sh` writes the same version into the edition's `LSMinimumSystemVersion`, so its
/// appcast does not offer it there either.
#[uniffi::export(name = "core_edition_minimum_system_version")]
pub fn edition_minimum_system_version(edition: String) -> CoreSystemVersion {
    if edition == "ladybird" { LADYBIRD_MINIMUM } else { APP_MINIMUM }
}

/// The macOS version the binary at `path` needs, for the running architecture. None when it is not a Mach-O binary
/// for macOS, has no slice for this architecture or names no version. Use `macho_runs_on` to also check the CPU.
#[uniffi::export(name = "core_macho_minimum_system_version")]
pub fn macho_minimum_system_version(path: String) -> Option<CoreSystemVersion> {
    minimum_system_version_in_file(&path, host_cpu_type())
}

/// A known Mach-O must have a slice for this CPU and meet the system requirement of that slice.
#[uniffi::export(name = "core_macho_runs_on")]
pub fn macho_runs_on(path: String, system: CoreSystemVersion) -> bool {
    match binary_requirement(&path, host_cpu_type()) {
        Some(Requirement::MissingSlice) => false,
        Some(Requirement::Minimum(minimum)) => minimum <= system,
        None => true,
    }
}

const fn host_cpu_type() -> u32 {
    if cfg!(target_arch = "x86_64") { CPU_TYPE_X86_64 } else { CPU_TYPE_ARM64 }
}

fn minimum_system_version_in_file(path: &str, cpu_type: u32) -> Option<CoreSystemVersion> {
    match binary_requirement(path, cpu_type)? {
        Requirement::Minimum(minimum) => Some(minimum),
        Requirement::MissingSlice => None,
    }
}

enum Requirement {
    MissingSlice,
    Minimum(CoreSystemVersion),
}

fn binary_requirement(path: &str, cpu_type: u32) -> Option<Requirement> {
    let mut file = File::open(path).ok()?;
    let magic = u32::from_be_bytes(read_array(&mut file)?);
    let offset = match magic {
        FAT_MAGIC | FAT_MAGIC_64 => match fat_slice_offset(&mut file, magic == FAT_MAGIC_64, cpu_type) {
            Some(offset) => offset,
            None => return Some(Requirement::MissingSlice),
        },
        _ if magic.swap_bytes() == MH_MAGIC_64 => 0,
        _ => return None,
    };
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut header = [0u8; MACH_HEADER_64_SIZE];
    file.read_exact(&mut header).ok()?;
    if le_u32(&header, 0)? != MH_MAGIC_64 || le_u32(&header, 4)? != cpu_type {
        return Some(Requirement::MissingSlice);
    }
    let size = le_u32(&header, 20)? as usize;
    if size > MAX_LOAD_COMMANDS_SIZE {
        return None;
    }
    let mut commands = vec![0u8; size];
    file.read_exact(&mut commands).ok()?;
    minimum_in_load_commands(&commands, le_u32(&header, 16)?).map(Requirement::Minimum)
}

/// The offset of the slice for `cpu_type` in a universal binary, whose header fields are big-endian.
fn fat_slice_offset(file: &mut File, wide: bool, cpu_type: u32) -> Option<u64> {
    let count = u32::from_be_bytes(read_array(file)?);
    for _ in 0..count.min(64) {
        let entry_cpu = u32::from_be_bytes(read_array(file)?);
        let _subtype: [u8; 4] = read_array(file)?;
        let offset = if wide {
            let offset = u64::from_be_bytes(read_array(file)?);
            let _rest: [u8; 16] = read_array(file)?;
            offset
        } else {
            let offset = u64::from(u32::from_be_bytes(read_array(file)?));
            let _rest: [u8; 8] = read_array(file)?;
            offset
        };
        if entry_cpu == cpu_type {
            return Some(offset);
        }
    }
    None
}

/// The version in the first macOS build version command of a 64-bit header's load commands.
pub fn minimum_in_load_commands(commands: &[u8], count: u32) -> Option<CoreSystemVersion> {
    let mut at = 0usize;
    for _ in 0..count {
        let command = le_u32(commands, at)?;
        let size = le_u32(commands, at + 4)? as usize;
        match command {
            LC_BUILD_VERSION if le_u32(commands, at + 8)? == PLATFORM_MACOS => {
                return Some(CoreSystemVersion::from_packed(le_u32(commands, at + 12)?));
            }
            LC_VERSION_MIN_MACOSX => return Some(CoreSystemVersion::from_packed(le_u32(commands, at + 8)?)),
            _ => {}
        }
        if size < 8 {
            return None;
        }
        at = at.checked_add(size)?;
    }
    None
}

fn le_u32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

fn read_array<const N: usize>(file: &mut File) -> Option<[u8; N]> {
    let mut bytes = [0u8; N];
    file.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(cmd: u32, words: &[u32]) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend(cmd.to_le_bytes());
        bytes.extend((8 + 4 * words.len() as u32).to_le_bytes());
        for word in words {
            bytes.extend(word.to_le_bytes());
        }
        bytes
    }

    fn thin(cpu: u32, commands: &[Vec<u8>]) -> Vec<u8> {
        let body: Vec<u8> = commands.concat();
        let mut bytes = Vec::new();
        for word in [MH_MAGIC_64, cpu, 0, 6, commands.len() as u32, body.len() as u32, 0, 0] {
            bytes.extend(word.to_le_bytes());
        }
        bytes.extend(body);
        bytes
    }

    fn write(name: &str, bytes: &[u8]) -> String {
        let path = std::env::temp_dir().join(format!("openarc-macho-{}-{name}", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        path.to_string_lossy().into_owned()
    }

    const UUID: u32 = 0x1b;

    #[test]
    fn reads_the_build_version_of_a_thin_binary() {
        let bytes = thin(
            CPU_TYPE_ARM64,
            &[command(UUID, &[0, 0, 0, 0]), command(LC_BUILD_VERSION, &[PLATFORM_MACOS, 0x000e_0400, 0x001a_0500, 0])],
        );
        let path = write("thin", &bytes);
        assert_eq!(minimum_system_version_in_file(&path, CPU_TYPE_ARM64), Some(CoreSystemVersion::new(14, 4, 0)));
        assert_eq!(minimum_system_version_in_file(&path, CPU_TYPE_X86_64), None);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn reads_the_older_version_command_and_skips_other_platforms() {
        let older = thin(CPU_TYPE_X86_64, &[command(LC_VERSION_MIN_MACOSX, &[0x000d_0000, 0])]);
        assert_eq!(minimum_in_load_commands(&older[32..], 1), Some(CoreSystemVersion::new(13, 0, 0)));
        let ios = command(LC_BUILD_VERSION, &[2, 0x001a_0000, 0, 0]);
        assert_eq!(minimum_in_load_commands(&ios, 1), None);
    }

    #[test]
    fn picks_the_slice_of_a_universal_binary() {
        let arm = thin(CPU_TYPE_ARM64, &[command(LC_BUILD_VERSION, &[PLATFORM_MACOS, 0x000e_0000, 0, 0])]);
        let intel = thin(CPU_TYPE_X86_64, &[command(LC_BUILD_VERSION, &[PLATFORM_MACOS, 0x000d_0000, 0, 0])]);
        let mut bytes = Vec::new();
        bytes.extend(FAT_MAGIC.to_be_bytes());
        bytes.extend(2u32.to_be_bytes());
        let first = 64u32;
        let second = first + arm.len() as u32;
        for (cpu, offset, size) in [(CPU_TYPE_X86_64, first, intel.len()), (CPU_TYPE_ARM64, second, arm.len())] {
            for word in [cpu, 0, offset, size as u32, 0] {
                bytes.extend(word.to_be_bytes());
            }
        }
        bytes.resize(first as usize, 0);
        bytes.extend(&intel);
        bytes.extend(&arm);
        let path = write("fat", &bytes);
        assert_eq!(minimum_system_version_in_file(&path, CPU_TYPE_ARM64), Some(CoreSystemVersion::new(14, 0, 0)));
        assert_eq!(minimum_system_version_in_file(&path, CPU_TYPE_X86_64), Some(CoreSystemVersion::new(13, 0, 0)));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_binary_without_a_matching_architecture_is_unavailable() {
        let other = if host_cpu_type() == CPU_TYPE_ARM64 { CPU_TYPE_X86_64 } else { CPU_TYPE_ARM64 };
        let binary = thin(other, &[]);
        let path = write("other-cpu", &binary);
        assert!(!macho_runs_on(path.clone(), APP_MINIMUM));
        let mut fat = Vec::new();
        for word in [FAT_MAGIC, 1, other, 0, 28, binary.len() as u32, 0] {
            fat.extend(word.to_be_bytes());
        }
        fat.extend(binary);
        std::fs::write(&path, fat).unwrap();
        assert!(!macho_runs_on(path.clone(), APP_MINIMUM));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn an_unreadable_binary_runs_anywhere() {
        let path = write("text", b"not a binary at all, just text");
        assert_eq!(macho_minimum_system_version(path.clone()), None);
        assert!(macho_runs_on(path.clone(), CoreSystemVersion::new(13, 0, 0)));
        std::fs::remove_file(path).unwrap();
        assert!(macho_runs_on("/nonexistent/openarc".into(), CoreSystemVersion::new(13, 0, 0)));
    }

    #[test]
    fn only_the_ladybird_edition_needs_a_newer_system() {
        assert_eq!(edition_minimum_system_version("ladybird".into()), CoreSystemVersion::new(14, 4, 0));
        for edition in ["chrome", "full", "webkit", "unknown"] {
            assert_eq!(edition_minimum_system_version(edition.into()), APP_MINIMUM);
        }
    }

    #[test]
    fn parses_versions() {
        assert_eq!(CoreSystemVersion::parse("13"), Some(CoreSystemVersion::new(13, 0, 0)));
        assert_eq!(CoreSystemVersion::parse(" 14.4 "), Some(CoreSystemVersion::new(14, 4, 0)));
        assert_eq!(CoreSystemVersion::parse("15.0.1"), Some(CoreSystemVersion::new(15, 0, 1)));
        assert_eq!(CoreSystemVersion::parse("15.x"), None);
        assert_eq!(CoreSystemVersion::parse("1.2.3.4"), None);
        assert!(CoreSystemVersion::new(13, 6, 0) < CoreSystemVersion::new(14, 4, 0));
    }
}
