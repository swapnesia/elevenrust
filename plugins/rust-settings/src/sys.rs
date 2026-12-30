//! Registry reads/writes through documented Win32 calls only (no reg.exe, no shell, no strings run as commands).
use std::ptr::null_mut;
use windows_sys::Win32::{Foundation::*, System::Registry::*, UI::WindowsAndMessaging::*};

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub fn dword(root: HKEY, key: &str, name: &str) -> Option<u32> {
    let (mut v, mut n) = (0u32, 4u32);
    let rc = unsafe { RegGetValueW(root, wide(key).as_ptr(), wide(name).as_ptr(), RRF_RT_REG_DWORD, null_mut(), &mut v as *mut u32 as _, &mut n) };
    (rc == ERROR_SUCCESS).then_some(v)
}

pub fn string(root: HKEY, key: &str, name: &str) -> Option<String> {
    let mut buf = [0u16; 256];
    let mut n = size_of_val(&buf) as u32;
    let rc = unsafe { RegGetValueW(root, wide(key).as_ptr(), wide(name).as_ptr(), RRF_RT_REG_SZ, null_mut(), buf.as_mut_ptr() as _, &mut n) };
    // n counts bytes including the closing NUL
    (rc == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&buf[..(n as usize / 2).saturating_sub(1)]))
}

/// Writes a REG_DWORD under HKCU (the key is created when missing).
pub fn set_hkcu_dword(key: &str, name: &str, v: u32) -> bool {
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr(), REG_DWORD, &v as *const u32 as _, 4) == ERROR_SUCCESS }
}

/// Writes a REG_DWORD under HKLM (requires administrator privileges).
pub fn set_hklm_dword(key: &str, name: &str, v: u32) -> bool {
    unsafe { RegSetKeyValueW(HKEY_LOCAL_MACHINE, wide(key).as_ptr(), wide(name).as_ptr(), REG_DWORD, &v as *const u32 as _, 4) == ERROR_SUCCESS }
}

/// Writes a REG_SZ under HKLM (requires administrator privileges).
pub fn set_hklm_string(key: &str, name: &str, v: &str) -> bool {
    let w = wide(v);
    unsafe { RegSetKeyValueW(HKEY_LOCAL_MACHINE, wide(key).as_ptr(), wide(name).as_ptr(), REG_SZ, w.as_ptr() as _, (w.len() * 2) as u32) == ERROR_SUCCESS }
}

/// Tells running programs the theme changed. In a thread: a hung window can hold the broadcast for seconds.
pub fn announce_theme() {
    std::thread::spawn(|| {
        let what = wide("ImmersiveColorSet");
        unsafe { SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, 0, what.as_ptr() as isize, SMTO_ABORTIFHUNG, 2000, null_mut()) };
    });
}

/// A REG_SZ of any length (the 256-character `string` is too short for uninstall commands).
pub fn string_long(root: HKEY, key: &str, name: &str) -> Option<String> {
    let mut n = 0u32;
    let (k, v) = (wide(key), wide(name));
    if unsafe { RegGetValueW(root, k.as_ptr(), v.as_ptr(), RRF_RT_REG_SZ, null_mut(), null_mut(), &mut n) } != ERROR_SUCCESS || n < 2 {
        return None;
    }
    let mut buf = vec![0u16; n as usize / 2 + 1];
    let mut n2 = (buf.len() * 2) as u32;
    let rc = unsafe { RegGetValueW(root, k.as_ptr(), v.as_ptr(), RRF_RT_REG_SZ, null_mut(), buf.as_mut_ptr() as _, &mut n2) };
    (rc == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&buf[..(n2 as usize / 2).saturating_sub(1)]))
}

/// Writes a REG_SZ under HKCU (the key is created when missing); an empty text deletes the value.
pub fn set_hkcu_string(key: &str, name: &str, v: &str) -> bool {
    unsafe {
        if v.is_empty() {
            let rc = RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr());
            return rc == ERROR_SUCCESS || rc == ERROR_FILE_NOT_FOUND;
        }
        let w = wide(v);
        RegSetKeyValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr(), REG_SZ, w.as_ptr() as _, (w.len() * 2) as u32) == ERROR_SUCCESS
    }
}

/// The names of the subkeys of `root\key`.
pub fn subkeys(root: HKEY, key: &str) -> Vec<String> {
    let mut out = vec![];
    unsafe {
        let mut h: HKEY = null_mut();
        if RegOpenKeyExW(root, wide(key).as_ptr(), 0, KEY_READ, &mut h) != ERROR_SUCCESS {
            return out;
        }
        for i in 0.. {
            let mut buf = [0u16; 256];
            let mut n = buf.len() as u32;
            if RegEnumKeyExW(h, i, buf.as_mut_ptr(), &mut n, null_mut(), null_mut(), null_mut(), null_mut()) != ERROR_SUCCESS {
                break;
            }
            out.push(String::from_utf16_lossy(&buf[..n as usize]));
        }
        RegCloseKey(h);
    }
    out
}

/// Single-file wallpaper selection. Keep the system dialog available as a fallback.
pub fn pick_file(owner: HWND, filter: &str) -> Option<String> {
    winrust_picker::choose(owner, filter, || native_file(owner, filter).map(Into::into))
        .map(|p| p.to_string_lossy().into_owned())
}

fn native_file(owner: HWND, filter: &str) -> Option<String> {
    use windows_sys::Win32::UI::Controls::Dialogs::{GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW};
    let mut file = [0u16; 1024];
    let filter: Vec<u16> = format!("{filter}\0\0").encode_utf16().collect();
    let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    ofn.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = owner;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.lpstrFile = file.as_mut_ptr();
    ofn.nMaxFile = file.len() as u32;
    ofn.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
    (unsafe { GetOpenFileNameW(&mut ofn) } != 0).then(|| String::from_utf16_lossy(&file[..file.iter().position(|&c| c == 0).unwrap_or(0)]))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PolicyState { Unconfigured, Managed, Unreadable }

fn policy_value(status: WIN32_ERROR, present: PolicyState) -> PolicyState {
    match status {
        ERROR_SUCCESS => present,
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => PolicyState::Unconfigured,
        _ => PolicyState::Unreadable,
    }
}

fn wallpaper_dword(status: WIN32_ERROR, bytes: u32, value: u32) -> PolicyState {
    policy_value(status, match (bytes, value) {
        (4, 0) => PolicyState::Unconfigured,
        (4, _) => PolicyState::Managed,
        _ => PolicyState::Unreadable,
    })
}

/// Honor the Prevent changing desktop background and Desktop Wallpaper administrative templates.
pub fn check_builtin_wallpaper_policy() -> std::io::Result<()> {
    let active = wide(r"Software\Microsoft\Windows\CurrentVersion\Policies\ActiveDesktop");
    let system = wide(r"Software\Microsoft\Windows\CurrentVersion\Policies\System");
    let lock = wide("NoChangingWallPaper");
    let forced = wide("Wallpaper");
    let mut unreadable = false;
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let (mut value, mut size) = (0u32, 4u32);
        let enabled = unsafe {
            RegGetValueW(root, active.as_ptr(), lock.as_ptr(), RRF_RT_REG_DWORD,
                null_mut(), (&raw mut value).cast(), &mut size)
        };
        // Only need existence/type. Don't read a domain's forced path or expand its variables.
        let mut forced_len = 0u32;
        let forced_exists = unsafe {
            RegGetValueW(root, system.as_ptr(), forced.as_ptr(), RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND,
                null_mut(), null_mut(), &mut forced_len)
        };
        for state in [wallpaper_dword(enabled, size, value), policy_value(forced_exists, PolicyState::Managed)] {
            match state {
                PolicyState::Managed => return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied,
                    winrust_common::t!("Фон рабочего стола задан или заблокирован политикой Windows.", "Windows policy sets or locks the desktop background."))),
                PolicyState::Unreadable => unreadable = true,
                PolicyState::Unconfigured => {}
            }
        }
    }
    if unreadable {
        return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied,
            winrust_common::t!("Не удалось проверить политику обоев Windows. Обои не изменены.", "Could not verify Windows wallpaper policy. No wallpaper was changed.")));
    }
    Ok(())
}

fn verified_wallpaper_path(expected: &std::path::Path, readback: &[u16]) -> bool {
    use std::os::windows::ffi::OsStrExt;
    // Windows can return a transcoded file, another monitor's path, or no path at all.
    // Confirm an exact original only; don't open any (possibly remote) readback path.
    let Some(end) = readback.iter().position(|&n| n == 0) else { return false };
    end != 0 && end + 1 < readback.len() && expected.is_absolute()
        && expected.as_os_str().encode_wide().eq(readback[..end].iter().copied())
}

pub fn builtin_wallpaper_is_current(expected: &std::path::Path) -> bool {
    let mut readback = [u16::MAX; MAX_PATH as usize];
    let ok = unsafe { SystemParametersInfoW(SPI_GETDESKWALLPAPER, readback.len() as u32, readback.as_mut_ptr().cast(), 0) };
    ok != 0 && verified_wallpaper_path(expected, &readback)
}

/// Lets the user pick a picture and sets it as the wallpaper. Err(()) when cancelled or refused.
pub fn pick_wallpaper(owner: HWND) -> Result<(), ()> {
    let file = pick_file(owner, "Images\0*.jpg;*.jpeg;*.png;*.bmp;*.gif;*.tif;*.tiff;*.webp").ok_or(())?;
    set_wallpaper(std::path::Path::new(&file)).map_err(|_| ())
}

/// Share the existing Windows wallpaper path with the built-in still images.
pub fn set_wallpaper(file: &std::path::Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    let mut file: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
    // SPI_SETDESKWALLPAPER writes the registry value and tells the desktop (rust-explorer follows it like explorer).
    if unsafe { SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0, file.as_mut_ptr() as _, SPIF_UPDATEINIFILE | SPIF_SENDCHANGE) } != 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

/// Distinguish Escape / Cancel from shell or COM failures. An action must run only on a
/// confirmed filesystem path; a failure must not look like a successful selection.
fn folder_choice<T>(result: windows::core::Result<T>) -> windows::core::Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.code() == windows::Win32::Foundation::ERROR_CANCELLED.to_hresult() => Ok(None),
        Err(error) => Err(error),
    }
}

/// The Windows file dialog in folder mode, with an editable address bar, filesystem
/// items only and no MAX_PATH-sized workspace. Never changes the process working directory.
pub fn pick_folder(owner: HWND) -> windows::core::Result<Option<String>> {
    use windows::Win32::{Foundation as F, System::Com::*, UI::Shell::*};
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) { unsafe { CoUninitialize() }; }
    }
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()?;
        let _apartment = Apartment;
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(dialog.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR | FOS_DONTADDTORECENT)?;
        if folder_choice(dialog.Show(Some(F::HWND(owner as _))))?.is_none() { return Ok(None); }
        let path = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        if path.is_null() { return Err(F::E_UNEXPECTED.into()); }
        let name = path.to_string();
        CoTaskMemFree(Some(path.0.cast()));
        let name = name.map_err(|_| windows::core::Error::from(F::ERROR_NO_UNICODE_TRANSLATION.to_hresult()))?;
        if name.is_empty() { return Err(F::E_UNEXPECTED.into()); }
        Ok(Some(name))
    }
}

#[cfg(test)]
mod folder_choice_tests {
    use super::folder_choice;
    use windows::Win32::Foundation::{E_ACCESSDENIED, ERROR_CANCELLED};
    #[test]
    fn cancel_is_quiet_and_operational_failure_is_reported() {
        assert_eq!(folder_choice::<()>(Err(ERROR_CANCELLED.to_hresult().into())).unwrap(), None);
        assert_eq!(folder_choice::<()>(Err(E_ACCESSDENIED.into())).unwrap_err().code(), E_ACCESSDENIED);
        assert_eq!(folder_choice(Ok("C:\\пример")).unwrap(), Some("C:\\пример"));
    }
}

#[cfg(test)]
mod wallpaper_policy_tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn only_absent_or_explicitly_disabled_wallpaper_policy_is_open() {
        for status in [ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND] {
            assert_eq!(wallpaper_dword(status, 0, 0), PolicyState::Unconfigured);
            assert_eq!(policy_value(status, PolicyState::Managed), PolicyState::Unconfigured);
        }
        for status in [ERROR_ACCESS_DENIED, ERROR_UNSUPPORTED_TYPE, ERROR_MORE_DATA] {
            assert_eq!(wallpaper_dword(status, 4, 0), PolicyState::Unreadable);
            assert_eq!(policy_value(status, PolicyState::Managed), PolicyState::Unreadable);
        }
        assert_eq!(wallpaper_dword(ERROR_SUCCESS, 4, 0), PolicyState::Unconfigured);
        assert_eq!(wallpaper_dword(ERROR_SUCCESS, 4, 1), PolicyState::Managed);
        assert_eq!(wallpaper_dword(ERROR_SUCCESS, 4, 2), PolicyState::Managed);
        assert_eq!(wallpaper_dword(ERROR_SUCCESS, 3, 0), PolicyState::Unreadable);
        assert_eq!(policy_value(ERROR_SUCCESS, PolicyState::Managed), PolicyState::Managed);
    }

    #[test]
    fn no_path_or_transcoded_path_does_not_confirm_wallpaper() {
        let selected = r"C:\LocalAppData\ElevenRust\Wallpapers\01.jpg";
        let mut exact = wide(selected);
        assert!(!verified_wallpaper_path(Path::new(selected), &exact), "do not accept a buffer filled to its last slot");
        exact.push(u16::MAX);
        assert!(verified_wallpaper_path(Path::new(selected), &exact));
        assert!(!verified_wallpaper_path(Path::new(selected), &[0]));
        let mut transcode = wide(r"C:\Themes\TranscodedWallpaper");
        transcode.push(u16::MAX);
        assert!(!verified_wallpaper_path(Path::new(selected), &transcode));
        assert!(!verified_wallpaper_path(Path::new(selected), &wide(selected)[..selected.len()]));
        assert!(!verified_wallpaper_path(Path::new("01.jpg"), &wide("01.jpg")));
    }
}
