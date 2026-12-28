//! Windows and Linux: the icon of a browser this computer has, taken from the browser itself.

#[cfg(any(windows, target_os = "linux"))]
use crate::{file_previews, settings::InstalledBrowser};

#[cfg(any(windows, target_os = "linux"))]
pub(crate) fn png(browser: InstalledBrowser, points: f64, scale: f64) -> Option<Vec<u8>> {
    let side = file_previews::pixels(points, scale)?;
    file_previews::png(&platform::icon(browser, side)?)
}

/// Whether a browser that registers itself as `registered` is `name`: installers add their maker, a channel, a version
/// or the installation's hash ("Vivaldi.X3K…", "Firefox-308046B0AF4A39CB", "OperaStable", "Zen Browser (x64 en-US)").
#[cfg(any(windows, test))]
fn same_browser(registered: &str, name: &str) -> bool {
    fn plain(name: &str) -> String {
        let name = name.split(['(', '.', '-']).next().unwrap_or(name).to_lowercase();
        let words: String = name
            .split_whitespace()
            .filter(|word| !matches!(*word, "google" | "microsoft" | "mozilla" | "browser" | "web"))
            .take_while(|word| !word.starts_with(|c: char| c.is_ascii_digit()))
            .collect();
        words.strip_suffix("stable").or(words.strip_suffix("browser")).unwrap_or(&words).to_owned()
    }
    let plain_name = plain(name);
    !plain_name.is_empty() && plain(registered) == plain_name
}

/// The program of a `DefaultIcon` or `DisplayIcon` value: `"C:\…\browser.exe",0`.
#[cfg(any(windows, test))]
fn icon_program(value: &str) -> Option<&str> {
    let value = value.trim();
    let path = match value.strip_prefix('"') {
        Some(quoted) => quoted.split('"').next()?,
        None => match value.rsplit_once(',') {
            Some((path, index)) if index.trim().parse::<i32>().is_ok() => path,
            _ => value,
        },
    };
    path.to_ascii_lowercase().ends_with(".exe").then_some(path)
}

/// The `Icon` of a desktop entry's main group.
#[cfg(any(target_os = "linux", test))]
fn entry_icon(entry: &str) -> Option<&str> {
    entry
        .lines()
        .map(str::trim)
        .skip_while(|line| *line != "[Desktop Entry]")
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .find_map(|line| line.strip_prefix("Icon")?.trim_start().strip_prefix('='))
        .map(str::trim)
        .filter(|icon| !icon.is_empty())
}

#[cfg(target_os = "linux")]
use linux as platform;
#[cfg(windows)]
use windows as platform;

#[cfg(target_os = "linux")]
mod linux {
    use std::{
        io::Read,
        path::{Path, PathBuf},
    };

    use image::{DynamicImage, ImageFormat, imageops::FilterType};

    use super::{InstalledBrowser, entry_icon};
    use crate::{
        default_browser_linux::{data_home, dirs},
        file_previews::decode,
    };

    const LARGEST_FILE: u64 = 4 * 1024 * 1024;

    pub(super) fn icon(browser: InstalledBrowser, side: u32) -> Option<DynamicImage> {
        let mut shares = vec![data_home()];
        shares.extend(dirs("XDG_DATA_DIRS", "/usr/local/share:/usr/share"));
        // Where Flatpak and snap put theirs, in a session that does not name them, and the host's seen from a Flatpak.
        shares.push(data_home().join("flatpak/exports/share"));
        shares.extend(
            [
                "/usr/share",
                "/var/lib/flatpak/exports/share",
                "/var/lib/snapd/desktop",
                "/run/host/user-share",
                "/run/host/share",
            ]
            .map(PathBuf::from),
        );
        find(&shares, browser.desktop_entries, browser.program_folders, side)
    }

    pub(super) fn find(shares: &[PathBuf], entries: &[&str], programs: &[PathBuf], side: u32) -> Option<DynamicImage> {
        let installed = entries.iter().find_map(|entry| {
            let text = shares.iter().find_map(|share| {
                std::fs::read_to_string(share.join("applications").join(format!("{entry}.desktop"))).ok()
            });
            // A Flatpak sees the host's icons and not its desktop entries; most icons have the entry's name.
            let icon = text.as_deref().and_then(entry_icon).unwrap_or(entry);
            if icon.starts_with('/') { picture(Path::new(icon)) } else { themed(shares, icon, side) }
        });
        let unpacked =
            || programs.iter().find_map(|folder| picture(&folder.join("browser/chrome/icons/default/default128.png")));
        Some(installed.or_else(unpacked)?.resize_exact(side, side, FilterType::Lanczos3))
    }

    /// Apps install their icons into the `hicolor` theme: the nearest size that needs no enlarging, then the largest.
    fn themed(shares: &[PathBuf], name: &str, side: u32) -> Option<DynamicImage> {
        let mut sizes = [512u32, 256, 192, 128, 96, 64, 48, 32];
        sizes.sort_by_key(|&size| if size >= side { size } else { 1024 - size });
        let file = format!("{name}.png");
        sizes
            .iter()
            .flat_map(|size| {
                let folder = format!("icons/hicolor/{size}x{size}/apps");
                shares.iter().map(move |share| share.join(&folder))
            })
            .chain(shares.iter().map(|share| share.join("pixmaps")))
            .find_map(|folder| picture(&folder.join(&file)))
    }

    fn picture(path: &Path) -> Option<DynamicImage> {
        if !std::fs::metadata(path).ok()?.is_file() {
            return None;
        }
        let mut bytes = Vec::new();
        std::fs::File::open(path).ok()?.take(LARGEST_FILE).read_to_end(&mut bytes).ok()?;
        decode(&bytes, ImageFormat::Png)
    }
}

#[cfg(windows)]
mod windows {
    use std::{ffi::c_void, path::PathBuf, ptr::null_mut};

    use image::DynamicImage;
    use windows::{
        Win32::{
            Foundation::SIZE,
            System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx},
            UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_ICONONLY},
        },
        core::HSTRING,
    };
    use windows_sys::Win32::{
        Graphics::Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDIBits,
        },
        System::Registry::{
            HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_ENUMERATE_SUB_KEYS, RRF_RT_REG_SZ, RegCloseKey,
            RegEnumKeyExW, RegGetValueW, RegOpenKeyExW,
        },
    };

    use super::{InstalledBrowser, icon_program, same_browser};
    use crate::file_previews::stock_bitmap;

    /// The browsers Windows offers as the default one.
    const BROWSERS: &str = "SOFTWARE\\Clients\\StartMenuInternet";
    /// The installed apps, for a browser that does not register as one.
    const APPS: &str = "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall";

    pub(super) fn icon(browser: InstalledBrowser, side: u32) -> Option<DynamicImage> {
        // SAFETY: COM for this thread; a second call, or one in another mode, changes nothing here.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        program(browser.name)
            .and_then(|path| shell_icon(&path, side))
            .or_else(|| shell_icon(&package_app(browser.package?)?, side))
    }

    fn program(name: &str) -> Option<String> {
        let found =
            |root: HKEY, key: &str, named: &dyn Fn(&str) -> Vec<String>, icon: &dyn Fn(&str) -> Option<String>| {
                subkeys(root, key).into_iter().find_map(|entry| {
                    let path = format!("{key}\\{entry}");
                    let ours =
                        std::iter::once(entry).chain(named(&path)).any(|registered| same_browser(&registered, name));
                    let value = ours.then(|| icon(&path)).flatten()?;
                    let program = icon_program(&value)?;
                    std::path::Path::new(program).is_file().then(|| program.to_owned())
                })
            };
        [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().find_map(|root| {
            let registered = |path: &str| text(root, &format!("{path}\\Capabilities"), "ApplicationName");
            let shown = |path: &str| text(root, path, "DisplayName");
            found(root, BROWSERS, &|path| registered(path).into_iter().collect(), &|path| {
                text(root, &format!("{path}\\DefaultIcon"), "")
            })
            .or_else(|| {
                found(root, APPS, &|path| shown(path).into_iter().collect(), &|path| text(root, path, "DisplayIcon"))
            })
        })
    }

    /// The Store package's app as the shell names it (`shell:AppsFolder\family!app`).
    fn package_app(prefix: &str) -> Option<String> {
        let packages = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Packages");
        let family = std::fs::read_dir(packages)
            .ok()?
            .flatten()
            .find_map(|entry| entry.file_name().into_string().ok().filter(|name| name.starts_with(prefix)))?;
        let manifest = std::fs::read_to_string(package_folder(&family)?.join("AppxManifest.xml")).ok()?;
        let application = manifest.split("<Application ").nth(1)?.split('>').next()?;
        let id = application.split("Id=\"").nth(1)?.split('"').next()?;
        Some(format!("shell:AppsFolder\\{family}!{id}"))
    }

    fn package_folder(family: &str) -> Option<PathBuf> {
        use windows_sys::Win32::Storage::Packaging::Appx::{GetPackagePathByFullName, GetPackagesByPackageFamily};
        let family = wide(family);
        let (mut count, mut length) = (0, 0);
        // SAFETY: the first call only answers how much room the second needs, which writes no more than that.
        let name = unsafe {
            GetPackagesByPackageFamily(family.as_ptr(), &mut count, null_mut(), &mut length, null_mut());
            if count == 0 || length == 0 {
                return None;
            }
            let mut names = vec![null_mut(); count as usize];
            let mut buffer = vec![0u16; length as usize];
            if GetPackagesByPackageFamily(
                family.as_ptr(),
                &mut count,
                names.as_mut_ptr(),
                &mut length,
                buffer.as_mut_ptr(),
            ) != 0
            {
                return None;
            }
            buffer
        };
        let mut length = 1024;
        let mut path = vec![0u16; length as usize];
        // SAFETY: the first terminated name of the buffer above and a buffer of `length` characters.
        (unsafe { GetPackagePathByFullName(name.as_ptr(), &mut length, path.as_mut_ptr()) } == 0)
            .then(|| PathBuf::from(string(&path)))
    }

    /// The picture Explorer shows for `item`, a program's path or an app of the Start menu.
    fn shell_icon(item: &str, side: u32) -> Option<DynamicImage> {
        let size = SIZE { cx: side as i32, cy: side as i32 };
        // SAFETY: a valid string; the bitmap is ours and deleted after its pixels are copied.
        unsafe {
            let factory: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(item), None).ok()?;
            let bitmap = factory.GetImage(size, SIIGBF_ICONONLY).ok()?;
            let mut info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: side as i32,
                    biHeight: -(side as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut pixels = vec![0u8; (side * side * 4) as usize];
            let dc = CreateCompatibleDC(null_mut());
            let lines =
                GetDIBits(dc, bitmap.0, 0, side, pixels.as_mut_ptr().cast::<c_void>(), &mut info, DIB_RGB_COLORS);
            DeleteDC(dc);
            DeleteObject(bitmap.0);
            (lines == side as i32).then(|| stock_bitmap(side, pixels)).flatten()
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    fn string(text: &[u16]) -> String {
        String::from_utf16_lossy(&text[..text.iter().position(|&c| c == 0).unwrap_or(text.len())])
    }

    fn text(root: HKEY, key: &str, value: &str) -> Option<String> {
        let mut buffer = [0u16; 1024];
        let mut size = size_of_val(&buffer) as u32;
        // SAFETY: terminated names and a buffer of `size` bytes; the call terminates what it writes.
        let status = unsafe {
            RegGetValueW(
                root,
                wide(key).as_ptr(),
                wide(value).as_ptr(),
                RRF_RT_REG_SZ,
                null_mut(),
                buffer.as_mut_ptr().cast(),
                &mut size,
            )
        };
        (status == 0).then(|| string(&buffer)).filter(|text| !text.is_empty())
    }

    fn subkeys(root: HKEY, key: &str) -> Vec<String> {
        let mut handle = null_mut();
        // SAFETY: a terminated name and an out-parameter, closed below.
        if unsafe { RegOpenKeyExW(root, wide(key).as_ptr(), 0, KEY_ENUMERATE_SUB_KEYS, &mut handle) } != 0 {
            return Vec::new();
        }
        let mut names = Vec::new();
        for index in 0.. {
            // A key's name has at most 255 characters.
            let mut name = [0u16; 256];
            let mut length = name.len() as u32;
            // SAFETY: an open key and a buffer of `length` characters.
            let status = unsafe {
                RegEnumKeyExW(
                    handle,
                    index,
                    name.as_mut_ptr(),
                    &mut length,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                )
            };
            if status != 0 {
                break;
            }
            names.push(string(&name));
        }
        // SAFETY: opened above.
        unsafe { RegCloseKey(handle) };
        names
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_registered_browser_is_known_by_its_own_name() {
        for (registered, name) in [
            ("Google Chrome", "Google Chrome"),
            ("Brave", "Brave"),
            ("Vivaldi.X3KQ7", "Vivaldi"),
            ("Yandex.ABC", "Yandex Browser"),
            ("OperaStable", "Opera"),
            ("Opera Stable 140.0.1", "Opera"),
            ("Opera GXStable", "Opera GX"),
            ("Firefox-308046B0AF4A39CB", "Firefox"),
            ("Mozilla Firefox (x64 en-US)", "Firefox"),
            ("Zen Browser", "Zen"),
        ] {
            assert!(same_browser(registered, name), "{registered} is {name}");
        }
        for (registered, name) in [
            ("OperaStable", "Opera GX"),
            ("Opera GXStable", "Opera"),
            ("Chromium", "Google Chrome"),
            ("Google Chrome", "Chromium"),
            ("Firefox Developer Edition", "Firefox"),
            ("IEXPLORE.EXE", "Microsoft Edge"),
            ("", "Zen"),
        ] {
            assert!(!same_browser(registered, name), "{registered} is not {name}");
        }
    }

    #[test]
    fn a_default_icon_names_its_program() {
        assert_eq!(icon_program(r"C:\Apps, new\brave.exe,0"), Some(r"C:\Apps, new\brave.exe"));
        assert_eq!(icon_program(r#""C:\Zen\zen.exe",-1"#), Some(r"C:\Zen\zen.exe"));
        assert_eq!(icon_program(r"C:\Opera\Launcher.EXE"), Some(r"C:\Opera\Launcher.EXE"));
        assert_eq!(icon_program(r"C:\Opera\opera.ico"), None);
    }

    #[test]
    fn a_desktop_entry_gives_the_icon_of_its_main_group() {
        let entry =
            "#!/usr/bin/env xdg-open\n[Desktop Entry]\nName=Opera\nIcon = opera\n[Desktop Action new]\nIcon=x\n";
        assert_eq!(entry_icon(entry), Some("opera"));
        assert_eq!(entry_icon("[Desktop Entry]\nName=Opera\n[Desktop Action new]\nIcon=x\n"), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn an_installed_browser_gives_its_icon() {
        let share = std::env::temp_dir().join(format!("openarc-installed-icon-{}", std::process::id()));
        let save = |path: &str, side: u32| {
            let path = share.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            image::RgbaImage::from_pixel(side, side, image::Rgba([side as u8, 0, 0, 255])).save(&path).unwrap();
            path
        };
        let entry = |name: &str, icon: &str| {
            let folder = share.join("applications");
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join(format!("{name}.desktop")), format!("[Desktop Entry]\nIcon={icon}\n")).unwrap();
        };
        save("icons/hicolor/48x48/apps/brave.png", 48);
        save("icons/hicolor/128x128/apps/brave.png", 128);
        entry("brave-browser", "brave");
        let snap = save("snap/firefox.png", 200);
        entry("firefox_firefox", snap.to_str().unwrap());
        save("icons/hicolor/64x64/apps/com.vivaldi.Vivaldi.png", 64);
        let found = |entries: &[&str]| {
            linux::find(std::slice::from_ref(&share), entries, &[share.join("waterfox")], 96)
                .map(|icon| (icon.width(), icon.to_rgba8()[(9, 9)][0]))
        };
        assert_eq!(found(&["brave-browser"]), Some((96, 128)));
        assert_eq!(found(&["firefox", "firefox_firefox"]), Some((96, 200)));
        assert_eq!(found(&["com.vivaldi.Vivaldi"]), Some((96, 64)));
        assert_eq!(found(&["waterfox"]), None);
        // Unpacked from an archive: the picture in the program's own folder.
        save("waterfox/browser/chrome/icons/default/default128.png", 32);
        assert_eq!(found(&["waterfox"]), Some((96, 32)));
        std::fs::remove_dir_all(share).unwrap();
    }
}
