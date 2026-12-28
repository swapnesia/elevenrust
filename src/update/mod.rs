//! Automatic updates without a UAC prompt: a scheduled task runs `WinRust.exe autoupdate` as SYSTEM at boot and once a day.
//! It reads the latest release's signed manifest (manifest.rs), downloads only the exes whose hash differs from the
//! installed copy, checks each against the manifest and swaps it in. Nothing new is installed and no setting is changed:
//! only files that are already in Program Files get replaced.
//!
//! A running exe cannot be overwritten but can be renamed: the old one becomes `<name>.exe.old` (deleted on the next run)
//! and the new one is used from the program's next start (sign-in, reboot, or when rs-shell restarts it).
use crate::*;
mod auto_apply;
mod bundle;
mod transaction;
mod download;
mod download_win;
mod engine;
mod installed_handoff;
mod manifest;
mod swap;
use engine::{ReleaseConfig, ReleaseTransport, apply_targets, check_release, combine_outcomes, available_version, needs_update};
use i18n::install::{ARP_KEY as ARP, autoupdate_enabled, home, self_exe, version_file};
use manifest::{marker_outdated, sha256_hex, ver};

/// The owner's ed25519 public key (`winrust-sign keygen`). The private half never enters the repository.
const KEY: &str = include_str!("../../elevenrust-update-key.pub");
// Deliberately independent: trusting a package for interactive use does not authorize automatic installation.
const LEGACY_KEY: &str = match option_env!("ELEVENRUST_LEGACY_UPDATE_PUBLIC_KEY") { Some(key) => key, None => "" };
pub(crate) use auto_apply::{AUTO_WRITING, InteractiveRelease, RESUME_INSTALLED_ARG, interactive_release, is_resumed_installed_launcher, reopen_installed};
pub(crate) use download::{BASE, DownloadError};
const TASK: &str = "WinRust-update";

/// Process-wide lock so overlapping manual and scheduled runs never race on staging files.
pub(crate) struct UpdateLock(HANDLE);

impl UpdateLock {
    pub(crate) fn acquire() -> Option<Self> {
        use windows_sys::Win32::System::Threading::{CreateMutexW, WaitForSingleObject};
        let name = wide(r"Global\WinRust-AutoUpdate");
        let handle = unsafe { CreateMutexW(null(), 0, name.as_ptr()) };
        if handle.is_null() {
            return None;
        }
        match unsafe { WaitForSingleObject(handle, 0) } {
            WAIT_OBJECT_0 | WAIT_ABANDONED => Some(Self(handle)),
            _ => {
                unsafe { CloseHandle(handle) };
                None
            }
        }
    }
}

impl Drop for UpdateLock {
    fn drop(&mut self) {
        use windows_sys::Win32::System::Threading::ReleaseMutex;
        unsafe {
            ReleaseMutex(self.0);
            CloseHandle(self.0);
        }
    }
}

/// Where a released file lives once installed (debloat.exe in two places). Names are the ones in payload.txt.
fn targets(name: &str) -> Vec<PathBuf> {
    let pf = program_files();
    match name {
        "WinRust.exe" => vec![self_exe()],
        "rs.exe" | "rs-launcher.exe" => vec![prog_dir().join(name)],
        "Task manager.exe" => vec![tm_dir().join("rtaskmgr-win32.exe")],
        "rs-du.exe" => vec![tm_dir().join(name)],
        "debloat.exe" => vec![tm_dir().join(name), db_dir().join(name)],
        "topbar.exe" | "reshell.exe" | "oxid-settings.exe" => vec![bar_dir().join(name)],
        "rust-explorer.exe" => vec![rx_dir().join(name), files_dir().join(FILES_EXE)],
        "rs-shell.exe" => vec![rx_dir().join(name)],
        "rs-wallpaper.exe" => vec![st_dir().join(name)],
        "wintools.exe" => vec![wt_dir().join(name)],
        "wiztree.exe" => vec![wz_dir().join(name)], // never Program Files\wiztree: that path is also the real WizTree.exe (#410)
        "photoview.exe" | "rust-settings.exe" | "rust-shortcuts.exe" | "purge.exe" => vec![pf.join(name.trim_end_matches(".exe")).join(name)],
        _ => vec![],
    }
}

/// curl.exe ships with Windows 10 1803+ and Windows 11 (schannel TLS, the system's certificates).
/// The user-triggered download and the legacy updater share a bounded, HTTPS-only system curl transport.
struct CurlTransport;

impl CurlTransport {
    fn fetch_bytes(&self, url: &str, limit: usize) -> Result<Vec<u8>, String> {
        download_win::get_bytes(url, limit)
    }
}

impl ReleaseTransport for CurlTransport {
    fn fetch(&self, url: &str, dst: &Path) -> Result<(), String> {
        use std::io::Write as _;
        let limit = download::legacy_limit(url).ok_or("unexpected ElevenRust release asset URL")?;
        let bytes = self.fetch_bytes(url, limit)?;
        fs::OpenOptions::new().write(true).create_new(true).open(dst)
            .and_then(|mut file| file.write_all(&bytes))
            .map_err(|e| format!("{}: {e}", dst.display()))
    }
}

/// Recover interrupted swaps before update detection can mistake missing exes for uninstalled plugins.
fn sweep() -> Result<(), String> {
    let names = PAYLOAD.iter().map(|(n, _)| *n).chain(["WinRust.exe"]);
    let errors: Vec<_> = names.flat_map(targets).filter_map(|t| {
        swap::recover_target(&t).err().map(|e| format!("{}: {e}", t.display()))
    }).collect();
    if !errors.is_empty() {
        return Err(errors.join("; "));
    }
    let _ = fs::remove_dir_all(home().join("update")); // legacy fixed staging dir
    Ok(())
}

fn sync_arp_brand() {
    for (name, value) in [("DisplayName", "ElevenRust"), ("Publisher", "swapnesia")] {
        soft("Installed apps", run("reg", &["add", ARP, "/v", name, "/t", "REG_SZ", "/d", value, "/f"]));
    }
}

fn sync_arp_version(version: &str) {
    let v = version.trim().trim_start_matches('v');
    if !v.is_empty() {
        let _ = run("reg", &["add", ARP, "/v", "DisplayVersion", "/t", "REG_SZ", "/d", v, "/f"]);
    }
}

fn run_self_apply() -> Result<String, String> {
    let o = Command::new(self_exe()).args(["autoupdate", "apply"]).creation_flags(0x0800_0000).output().map_err(|e| format!("autoupdate apply: {e}"))?;
    let out = String::from_utf8_lossy(&o.stdout).trim().to_string();
    let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
    if o.status.success() {
        Ok(out)
    } else if !out.is_empty() {
        Err(out)
    } else if !err.is_empty() {
        Err(err)
    } else {
        Err(format!("autoupdate apply: exit {}", o.status))
    }
}

/// Stage 2 invoked synchronously by a freshly swapped `WinRust.exe` so embedded plugins apply right away.
pub(crate) fn autoupdate_apply() -> Result<String, String> {
    if !download::usable_key(LEGACY_KEY) { return Err("ElevenRust legacy update channel is not configured".into()); }
    let work = home().join(format!("update-{}", std::process::id()));
    let _ = fs::remove_dir_all(&work);
    fs::create_dir_all(&work).map_err(|e| format!("{}: {e}", work.display()))?;
    let r = from_self(&work);
    let _ = fs::remove_dir_all(&work);
    r
}

/// `autoupdate`: one check. Each file is on its own: a failed download leaves the others updated and itself as it was.
/// Only the version explicitly approved by the user may override the scheduled update preference.
pub(crate) fn autoupdate(approved: Option<&str>) -> Result<String, String> {
    if !download::usable_key(LEGACY_KEY) { return Err("ElevenRust signed update channel is not configured".into()); }
    if approved.is_none() && !autoupdate_enabled() {
        return Ok(t!("автообновление отключено", "autoupdate: disabled", ja: "自動更新: 無効", pt: "autoupdate: desativado", zh: "自动更新：已禁用", tw: "自動更新：已停用", ar: "التحديث التلقائي: معطّل", uk: "автооновлення: вимкнено", pl: "autoaktualizacja: wyłączona").into());
    }
    let Some(_lock) = UpdateLock::acquire() else {
        return Ok(t!("обновление уже выполняется", "autoupdate: already running", ja: "自動更新: 実行中です", pt: "autoupdate: já em execução", zh: "自动更新：正在运行", tw: "自動更新：正在執行中", ar: "التحديث التلقائي: يعمل بالفعل", uk: "автооновлення: уже виконується", pl: "autoaktualizacja: już działa").into());
    };
    sweep().map_err(|e| format!("autoupdate: swap recovery: {e}")).inspect_err(|e| log(e))?;
    // an older release left WinRust Disk in the real WizTree's folder (#410): move it to its own before anything else
    if wz_old_install() {
        match wz_install() {
            Ok(()) => log(&format!("autoupdate: ElevenRust Disk -> {}", wz_dir().display())),
            Err(e) => log(&format!("autoupdate: ElevenRust Disk: {e}")),
        }
    }
    let work = home().join(format!("update-{}", std::process::id())); // under Program Files: a normal user cannot swap a file between check and copy
    let _ = fs::remove_dir_all(&work);
    fs::create_dir_all(&work).map_err(|e| format!("{}: {e}", work.display()))?;
    let r = check(&work, approved);
    let swapped_self = r.as_ref().is_ok_and(|m| m.contains("WinRust.exe"));
    if swapped_self {
        if let Ok(v) = fs::read_to_string(version_file()) {
            sync_arp_version(&v);
        }
    }
    // a new WinRust.exe was swapped in: run it synchronously to apply its bundled plugins right now, even when AutoUpdate is off
    let own = if swapped_self { run_self_apply() } else if approved.is_some() && r.is_err() { Ok(String::new()) } else { from_self(&work) };
    let _ = fs::remove_dir_all(&work);
    for r in [&r, &own] {
        match r {
            Ok(m) if m.is_empty() => {}
            Ok(m) => log(&format!("autoupdate: {m}")),
            Err(e) => log(&tf!("autoupdate: ОШИБКА {e}", "autoupdate: ERROR {e}", ja: "自動更新: エラー {e}", pt: "autoupdate: ERRO {e}", zh: "autoupdate: 错误 {e}", es: "actualización automática: ERROR {e}", de: "autoupdate: FEHLER {e}", fr: "mise à jour automatique : ERREUR {e}", tr: "autoupdate: HATA {e}", tw: "autoupdate：錯誤 {e}", ar: "التحديث التلقائي: خطأ {e}", uk: "autoupdate: ПОМИЛКА {e}", pl: "autoaktualizacja: BŁĄD {e}")),
        }
    }
    combine_outcomes(r, own)
}

/// A release may ship WinRust.exe alone (the plugins ride inside it). Once the auto-updater has put such a release in
/// (version.txt is this copy's own version), this copy replaces installed plugins that differ from the ones it carries,
/// once per version (plugins.txt). A plugin updated by hand afterwards (`update`, a dev build) is left alone.
fn from_self(work: &Path) -> Result<String, String> {
    let own = format!("v{}", env!("CARGO_PKG_VERSION"));
    let read = |f: &str| fs::read_to_string(home().join(f)).map(|s| s.trim().to_string()).unwrap_or_default();
    let me = env::current_exe().ok().and_then(|p| p.canonicalize().ok());
    if read("version.txt") != own || read("plugins.txt") == own || me != self_exe().canonicalize().ok() {
        return Ok(String::new());
    }
    let (mut done, mut errs) = (vec![], vec![]);
    for (name, bytes) in PAYLOAD.iter() {
        let sha = sha256_hex(bytes);
        let mut stale = vec![];
        let mut read_err = false;
        for t in targets(name) {
            match needs_update(name, &t, &sha) {
                Ok(true) => stale.push(t),
                Ok(false) => {}
                Err(e) => {
                    errs.push(e);
                    read_err = true;
                }
            }
        }
        if read_err || stale.is_empty() {
            continue;
        }
        let tmp = work.join(name);
        match fs::write(&tmp, bytes).map_err(|e| format!("{name}: {e}")).and_then(|_| apply_targets(&tmp, &stale, &put)) {
            Ok(()) => done.push(*name),
            Err(e) => errs.push(e),
        }
    }
    let msg = if done.is_empty() { String::new() } else { tf!("{own}: обновлено {}", "{own}: updated {}", ja: "{own}: {} を更新しました", pt: "{own}: atualizado {}", zh: "{own}：已更新 {}", es: "{own}: actualizado {}", de: "{own}: {} aktualisiert", fr: "{own} : {} mis à jour", tr: "{own}: {} güncellendi", tw: "{own}：已更新 {}", ar: "{own}: حُدّث {}", uk: "{own}: оновлено {}", pl: "{own}: zaktualizowano {}", done.join(", ")) };
    if errs.is_empty() {
        sync_installed_brand_links();
        sync_arp_brand();
        let _ = fs::write(home().join("plugins.txt"), &own); // failed files are retried on the next run
        sync_arp_version(&own);
        Ok(msg)
    } else { Err(format!("{msg}; {}", errs.join("; "))) }
}

/// Finish owned Start-menu branding after the verified GUI launcher took over, not in the
/// payload transaction. Never block the initial frame or spawn a helper/elevate to do it.
pub(crate) fn refresh_managed_shortcuts(handoff: bool) {
    let _ = std::thread::Builder::new().name("shortcut-branding".into()).spawn(move || {
        let Some(_guard) = UpdateLock::acquire() else { return };
        if !auto_apply::is_resumed_installed_launcher() { return; }
        if let Ok(root) = download_win::protected_root() {
            match crate::install::brand_shortcuts::programs().and_then(|programs|
                crate::install::brand_shortcuts::repair(&root, &programs, i18n::lang!(), &PAYLOAD, handoff)) {
                Ok(_) => {}
                Err(e) => soft("ElevenRust Start shortcuts", Err(e.to_string())),
            }
        }
    });
}

/// This build's version. Not the installed one: an old WinRust.exe then called itself new and hid the update (#311).
pub(crate) fn current() -> &'static str {
    concat!("v", env!("CARGO_PKG_VERSION"))
}

#[derive(Clone)]
pub(crate) struct SavedRelease {
    pub version: String,
    digest: String,
}

/// Check a fresh signed manifest even if the package already exists locally.
pub(crate) fn download_release() -> Result<Option<SavedRelease>, DownloadError> {
    let transport = CurlTransport;
    let Some(installer) = download::latest_cached(
        current(), KEY, |url, max| transport.fetch_bytes(url, max),
        download_win::cached_bytes,
    )? else { return Ok(None) };
    let digest = installer.digest();
    download_win::save(&installer, &digest).map_err(|e| DownloadError::Failure(e.to_string()))?;
    Ok(Some(SavedRelease { version: installer.version().into(), digest }))
}

/// Recheck the signed hash before opening the installer through the regular Windows shell.
pub(crate) fn open_release(saved: &SavedRelease, hwnd: HWND) -> Result<(), String> {
    download_win::open_verified(&saved.version, &saved.digest, hwnd).map_err(|e| e.to_string())
}

/// A launcher may still be the old mapped image after installing a newer package on disk.
pub(crate) fn refuse_older_setup() -> Result<(), String> {
    if fs::read_to_string(version_file()).is_ok_and(|v| marker_outdated(current(), &v)) {
        return Err(t!("На диске уже новая версия. Закройте это окно и откройте ElevenRust из меню «Пуск».",
            "A newer version is already installed. Close this window and reopen ElevenRust from Start.").into());
    }
    Ok(())
}

/// Shared GUI/CLI update dispatch. The lead package already went through normal setup/UAC,
/// and a selected refresh may not silently install a component that disappeared.
pub(crate) fn update_installed_plugin(i: usize) -> Result<String, String> {
    let p = &PLUGINS[i];
    if !(p.installed)() {
        return Err(tf!("{} больше не установлен. Список компонентов изменился.", "{} is no longer installed. The component list changed.", p.title.get()));
    }
    if p.name != "wintools" { return install_plugin(i); }
    WARN.lock().unwrap().clear();
    let changed = refresh_wintools().inspect_err(|e| log(&format!("wintools refresh: {e}")))?;
    // This specific refresh is payload-only: no launcher/ARP registration, task changes,
    // default-app/IFEO writes, or forced restarts.
    let result = if changed {
        t!("Компонент wintools обновлён. Уже открытые утилиты обновятся при следующем запуске.", "wintools updated. Already-open tools will update next time they open.")
    } else {
        t!("Компонент wintools уже актуален.", "wintools is already up to date.")
    };
    log(result);
    Ok(result.into())
}

fn refresh_wintools() -> Result<bool, String> {
    let _lock = UpdateLock::acquire().ok_or("another ElevenRust update is running")?;
    let root = download_win::protected_root().map_err(|e| e.to_string())?;
    let marker = root.join("WinRust").join("version.txt");
    if fs::read_to_string(marker).is_ok_and(|v| marker_outdated(current(), &v)) {
        return Err(t!("Этот установщик старее установленной версии ElevenRust. Откройте ElevenRust в меню «Пуск».",
            "This setup is older than the installed ElevenRust version. Open ElevenRust from Start.").into());
    }
    let name = "wintools.exe";
    let bytes = PAYLOAD.iter().find(|(n, _)| *n == name).ok_or("wintools.exe is missing from the embedded payload")?.1;
    let target = root.join("wintools").join(name);
    if !engine::wintools_registered(&target, installed_wintools_debugger) {
        return Err(t!("Файл wintools.exe не подтверждён как установленный компонент ElevenRust. Файл не изменён.",
            "wintools.exe is not registered as an installed ElevenRust component. Its file was not changed.").into());
    }
    let work = download_win::fresh_directory(&root).map_err(|e| e.to_string())?;
    let staged = work.join(name);
    let result = engine::refresh_installed_binary(&target, &staged, bytes);
    let _ = fs::remove_file(staged);
    let _ = fs::remove_dir(work);
    result
}

/// Read one recognized machine-wide integration without shelling out or expanding REG_EXPAND_SZ.
fn installed_wintools_debugger(app: &str) -> Option<String> {
    machine_string(&format!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\{app}"), "Debugger")
}

fn machine_string(subkey: &str, field: &str) -> Option<String> {
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RegGetValueW, RRF_RT_REG_SZ, RRF_SUBKEY_WOW6464KEY};
    let path = wide(subkey);
    let value = wide(field);
    let mut data = [0u16; 1024];
    let mut size = size_of_val(&data) as u32;
    let result = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, path.as_ptr(), value.as_ptr(),
        RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY, null_mut(), data.as_mut_ptr().cast(), &mut size) };
    if result != 0 || size < 2 || size as usize > size_of_val(&data) || size % 2 != 0 { return None; }
    let returned = &data[..size as usize / 2];
    let (&0, contents) = returned.split_last()? else { return None; };
    if contents.contains(&0) { return None; }
    String::from_utf16(contents).ok()
}

fn probe() -> Result<Option<String>, String> {
    if !download::usable_key(LEGACY_KEY) { return Err("ElevenRust signed update channel is not configured".into()); }
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let work = env::temp_dir().join(format!("winrust-vercheck-{}-{nonce}", std::process::id()));
    fs::create_dir(&work).map_err(|e| e.to_string())?;
    let r = available_version(BASE, &work, LEGACY_KEY, current(), &CurlTransport);
    let _ = fs::remove_dir_all(&work);
    r
}

pub(crate) fn manual_check(confirm: impl FnOnce(&str) -> bool) -> Result<String, String> {
    let result = probe();
    let available = matches!(result, Ok(Some(_)));
    let applied = engine::manual_update(result, confirm, |v| autoupdate(Some(v)))?;
    Ok(applied.unwrap_or_else(|| if available {
        t!("Обновление отменено", "Update canceled", tw: "已取消更新", ar: "أُلغي التحديث", uk: "Оновлення скасовано", pl: "Anulowano aktualizację").into()
    } else { String::new() }))
}

fn check(work: &Path, approved: Option<&str>) -> Result<String, String> {
    let running = env::current_exe().ok().and_then(|p| p.canonicalize().ok()).zip(self_exe().canonicalize().ok());
    let running_own = running.is_some_and(|(running, own)| running == own).then(|| ver(current())).flatten();
    let cfg = ReleaseConfig { base: BASE, approved, work, home: &home(), running_own: running_own.as_deref(), key: LEGACY_KEY };
    check_release(&cfg, &CurlTransport, &targets, &put)
}

/// After install / uninstall: the task and the installer copy exist exactly while at least one plugin is installed.
pub(crate) fn updater_sync() {
    if PLUGINS.iter().any(|p| (p.installed)()) {
        soft(t!("автообновление не включено", "automatic updates were not enabled", ja: "自動更新は有効になりませんでした", pt: "as atualizações automáticas não foram ativadas", zh: "未启用自动更新", es: "no se activaron las actualizaciones automáticas", de: "automatische Updates wurden nicht aktiviert", fr: "les mises à jour automatiques n’étaient pas activées", tr: "otomatik güncellemeler etkinleştirilmedi", tw: "未啟用自動更新", ar: "لم تُفعّل التحديثات التلقائية", uk: "автооновлення не ввімкнено", pl: "nie włączono automatycznych aktualizacji"), enable());
    } else {
        soft("ElevenRust Start menu shortcut", standalone_link(&self_exe(), "ElevenRust", true));
        soft("ElevenRust update cache", download_win::clear_cache().map_err(|e| e.to_string()));
        let _ = crate::task::delete(TASK);
        let _ = run("reg", &["delete", ARP, "/f"]);
        let _ = fs::remove_dir_all(home()); // fails harmlessly if this very copy is running
    }
}

/// Turns automatic updates on or off: persists the desktop opt-in in HKLM and enables or disables the scheduled task.
pub(crate) fn set_autoupdate(on: bool) -> Result<String, String> {
    if on && !download::usable_key(LEGACY_KEY) { return Err("ElevenRust signed update channel is not configured".into()); }
    run("reg", &["add", ARP, "/v", i18n::install::DESKTOP_UPDATES, "/t", "REG_DWORD", "/d", if on { "1" } else { "0" }, "/f"])?;
    if on {
        enable()?;
        let msg = t!("автообновление включено", "automatic updates enabled", ja: "自動更新を有効にしました", pt: "atualizações automáticas ativadas", zh: "已启用自动更新", tw: "已啟用自動更新", ar: "التحديثات التلقائية مفعّلة", uk: "автооновлення ввімкнено", pl: "włączono automatyczne aktualizacje").to_string();
        log(&format!("autoupdate: {msg}"));
        Ok(msg)
    } else {
        if let Err(e) = crate::task::set_enabled(TASK, false) {
            log(&format!("autoupdate: disable task: {e}"));
            return Err(tf!("Проверка отключена, но задача не отключена: {e}", "Checks disabled, but could not disable the task: {e}", tw: "已關閉自動更新，但無法停用排程工作：{e}", ar: "عُطّلت عمليات التحقق، لكن تعذر تعطيل المهمة: {e}", uk: "Перевірку вимкнено, але завдання не вимкнено: {e}", pl: "Sprawdzanie wyłączono, ale nie udało się wyłączyć zadania: {e}"));
        }
        let msg = t!("автообновление отключено", "automatic updates disabled", ja: "自動更新を無効にしました", pt: "atualizações automáticas desativadas", zh: "已禁用自动更新", tw: "已停用自動更新", ar: "التحديثات التلقائية معطّلة", uk: "автооновлення вимкнено", pl: "wyłączono automatyczne aktualizacje").to_string();
        log(&format!("autoupdate: {msg}"));
        Ok(msg)
    }
}

fn enable() -> Result<(), String> {
    let me = env::current_exe().map_err(|e| e.to_string())?;
    fs::create_dir_all(home()).map_err(|e| e.to_string())?;
    let same = me.canonicalize().ok().zip(self_exe().canonicalize().ok()).is_some_and(|(a, b)| a == b);
    // a long-ago downloaded installer must not replace a newer updater: version.txt would go on calling it current
    let newer = fs::read_to_string(version_file()).ok().filter(|s| self_exe().is_file() && marker_outdated(current(), s));
    if !same && newer.is_none() {
        put(&me, &self_exe())?;
        // installed by hand over an older release (or fresh install with no marker yet): keep version.txt current (#836)
        let marker = version_file();
        let existing = fs::read_to_string(&marker).ok();
        if existing.as_deref().is_none_or(|s| s.trim().is_empty() || marker_outdated(s, current())) {
            soft("version.txt", fs::write(&marker, current()).map_err(|e| e.to_string()));
        }
    }
    soft("ElevenRust Start menu shortcut", standalone_link(&self_exe(), "ElevenRust", false));
    let exe = self_exe().display().to_string();
    let uninstall = format!("\"{exe}\" rollback --yes");
    sync_arp_brand();
    let vals = [("DisplayVersion", "REG_SZ", env!("CARGO_PKG_VERSION")), ("DisplayIcon", "REG_SZ", &exe), ("UninstallString", "REG_SZ", &uninstall), ("NoModify", "REG_DWORD", "1"), ("NoRepair", "REG_DWORD", "1")];
    for (name, kind, data) in vals {
        soft(t!("нет записи в «Установленных приложениях»", "no entry in Installed apps", ja: "インストール済みアプリに登録されませんでした", pt: "sem entrada em Aplicativos instalados", zh: "未添加到“已安装的应用”", es: "no hay entrada en Aplicaciones instaladas", de: "kein Eintrag unter „Installierte Apps“", fr: "aucune entrée dans les applications installées", tr: "Yüklü uygulamalar listesinde kayıt yok", tw: "「已安裝的應用程式」中沒有項目", ar: "لا يوجد إدخال في التطبيقات المثبّتة", uk: "немає запису в «Установлених програмах»", pl: "brak wpisu w Zainstalowanych aplikacjach"), run("reg", &["add", ARP, "/v", name, "/t", kind, "/d", data, "/f"]));
    }
    if let Some(v) = &newer {
        sync_arp_version(v); // the loop above wrote this older copy's version
    }
    if !download::usable_key(LEGACY_KEY) || !autoupdate_enabled() {
        // A clean desktop install has no updater task. An existing one also checks the opt-in at startup.
        if reg_dword(ARP, i18n::install::DESKTOP_UPDATES).is_none() {
            return Ok(());
        }
        return crate::task::set_enabled(TASK, false);
    }
    // SYSTEM: writes Program Files without asking. At boot (after 5 min: the network is up) and daily at a random time.
    crate::task::Task { name: TASK, exe: &self_exe(), args: "autoupdate", user: None, highest: true, when: crate::task::When::BootAndDaily }.register()
}
