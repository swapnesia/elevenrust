//! Desktop edition: install only the taskbar and hotkey components. Clean up legacy profile blocks on uninstall.
use crate::*;
use windows_sys::Win32::{Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS}, System::Registry::*};

pub(crate) fn bar_dir() -> PathBuf {
    program_files().join("topbar")
}

pub(crate) const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

struct RunKey(HKEY);

impl Drop for RunKey {
    fn drop(&mut self) { unsafe { RegCloseKey(self.0) }; }
}

fn registry_missing(rc: u32) -> bool {
    rc == ERROR_FILE_NOT_FOUND || rc == ERROR_PATH_NOT_FOUND
}

fn registry_error(name: &str, what: &str, rc: u32) -> String {
    format!("Run {name}: {what}: {}", std::io::Error::from_raw_os_error(rc as i32))
}

fn desktop_run_key(sid: &str, name: &str, rights: REG_SAM_FLAGS) -> Result<Option<RunKey>, String> {
    fn open(root: HKEY, key: &str, rights: REG_SAM_FLAGS) -> Result<RunKey, u32> {
        let mut h = std::ptr::null_mut();
        let rc = unsafe { RegOpenKeyExW(root, wide(key).as_ptr(), 0, rights, &mut h) };
        if rc == ERROR_SUCCESS { Ok(RunKey(h)) } else { Err(rc) }
    }
    let hive = open(HKEY_USERS, sid, KEY_QUERY_VALUE).map_err(|rc| registry_error(name, "could not open the signed-in user's hive", rc))?;
    let subkey = RUN_KEY.strip_prefix("HKCU\\").expect("per-user Run key");
    match open(hive.0, subkey, rights) {
        Ok(k) => Ok(Some(k)),
        Err(rc) if registry_missing(rc) => Ok(None),
        Err(rc) => Err(registry_error(name, "could not open the Run key", rc)),
    }
}

fn desktop_run_present(sid: &str, name: &str) -> Result<bool, String> {
    let Some(key) = desktop_run_key(sid, name, KEY_QUERY_VALUE)? else { return Ok(false) };
    let value = wide(name);
    let rc = unsafe { RegQueryValueExW(key.0, value.as_ptr(), std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) };
    if rc == ERROR_SUCCESS { Ok(true) }
    else if registry_missing(rc) { Ok(false) }
    else { Err(registry_error(name, "could not read the value", rc)) }
}

/// Delete a fallback Run value only when it still has the exact command this installer registered.
/// A missing value is benign only in the known, loaded hive for the signed-in user.
fn clear_desktop_run(sid: &str, name: &str, exe: &Path, args: &str) -> Result<(), String> {
    let Some(key) = desktop_run_key(sid, name, KEY_QUERY_VALUE | KEY_SET_VALUE)? else { return Ok(()) };
    let value = wide(name);
    let suffix = if args.is_empty() { String::new() } else { format!(" {args}") };
    let command = format!("\"{}\"{suffix}", exe.display());
    let mut buffer = vec![0u16; command.encode_utf16().count() + 1];
    let mut size = (buffer.len() * 2) as u32;
    let mut ty = 0;
    let rc = unsafe { RegQueryValueExW(key.0, value.as_ptr(), std::ptr::null(), &mut ty, buffer.as_mut_ptr().cast(), &mut size) };
    if registry_missing(rc) {
        Ok(())
    } else if rc == ERROR_SUCCESS {
        let units = (size / 2) as usize;
        let our_command = ty == REG_SZ && (size & 1) == 0 && buffer.get(..units)
            .and_then(|stored| String::from_utf16(stored.strip_suffix(&[0]).unwrap_or(stored)).ok())
            .is_some_and(|stored| stored == command);
        if !our_command {
            Err(format!("Run {name}: command differs from ElevenRust; left untouched"))
        } else {
            let rc = unsafe { RegDeleteValueW(key.0, value.as_ptr()) };
            if rc != ERROR_SUCCESS && !registry_missing(rc) {
                Err(registry_error(name, "could not remove the value", rc))
            } else {
                let rc = unsafe { RegQueryValueExW(key.0, value.as_ptr(), std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) };
                if registry_missing(rc) { Ok(()) }
                else if rc == ERROR_SUCCESS { Err(format!("Run {name}: still exists after removal")) }
                else { Err(registry_error(name, "could not verify removal", rc)) }
            }
        }
    } else {
        Err(registry_error(name, "could not read the value; left untouched", rc))
    }
}

pub(crate) fn clear_desktop_autostart(name: &str, exe: &Path, args: &str) -> Result<(), String> {
    let sid = &init()?.sid;
    let task = crate::task::Task { name, exe, args, user: Some(sid), highest: name == "topbar", when: crate::task::When::Logon };
    crate::task::delete_desktop_logon(&task, name_sid)?;
    clear_desktop_run(sid, name, exe, args)
}

// topbar.cfg next to topbar.exe (the bar re-reads it every few seconds). Missing file = OneDrive hidden.
pub(crate) fn cfg_path() -> PathBuf {
    bar_dir().join("topbar.cfg")
}

pub(crate) fn od_hidden() -> bool {
    fs::read_to_string(cfg_path()).map_or(true, |c| !c.contains("hide_onedrive=0"))
}

pub(crate) fn set_od_hidden(v: bool) -> Result<(), String> {
    fs::create_dir_all(bar_dir()).and_then(|_| fs::write(cfg_path(), format!("hide_onedrive={}\n", v as u8))).map_err(|e| e.to_string())
}

// Only older installations wrote this PowerShell profile block.
// The profile is the signed-in user's (session.rs), also when UAC was answered with another administrator.
// $o = the profile as it is, $t = without our block, $c = the encoding to write it back with. PowerShell 5.1's Get-Content takes
// UTF-8 without a BOM for ANSI, so the file is read through .NET: UTF-8 or a BOM; anything else byte for byte as Latin-1.
pub(crate) fn ps_strip() -> String {
    format!(r"$ErrorActionPreference='Stop'; {} $c=New-Object Text.UTF8Encoding($true,$true); $o=''; if(Test-Path -LiteralPath $p){{try{{$r=New-Object IO.StreamReader($p,$c,$true); try{{$o=$r.ReadToEnd(); $c=$r.CurrentEncoding}}finally{{$r.Close()}}}}catch{{$c=[Text.Encoding]::GetEncoding(28591); $o=[IO.File]::ReadAllText($p,$c)}}}}; $t=[regex]::Replace($o,'(?s)# >>> topbar >>>.*?# <<< topbar <<<\r?\n?','');", profile_path())
}
pub(crate) const SHELLS: [&str; 2] = ["powershell", "pwsh"];

pub(crate) fn profile_uninstall() -> Result<(), String> {
    // a profile without our block is left as it is; one with nothing but the block is deleted
    shells_run(&format!("{} if($t -ne $o){{if($t.Trim()){{[IO.File]::WriteAllText($p, $t, $c)}}else{{Remove-Item -LiteralPath $p}}}}", ps_strip()))
}

/// Runs `script` in every shell. Only the first (always present) can fail the call: a missing pwsh is not an error.
pub(crate) fn shells_run(script: &str) -> Result<(), String> {
    let r = run(SHELLS[0], &["-NoProfile", "-Command", script]);
    let _ = run(SHELLS[1], &["-NoProfile", "-Command", script]);
    r
}

pub(crate) fn same_desktop_user() -> Result<(), String> {
    let session = detected_session()?;
    let conflicting = env::var_os(i18n::reg::SID_ENV).is_some_and(|sid| !sid.is_empty() && sid != std::ffi::OsStr::new(&session.sid));
    if session.other || conflicting {
        return Err(t!("Для изменения рабочего стола подтвердите UAC под текущей учётной записью Windows, а не от имени другого администратора.",
            "To change the desktop, approve UAC as the signed-in Windows user, not as another administrator.").into());
    }
    Ok(())
}

fn prior_bar_installation() -> Result<bool, String> {
    let sid = &detected_session()?.sid;
    let snapshot = env::var_os("APPDATA").map(PathBuf::from).filter(|p| p.is_absolute())
        .ok_or_else(|| "topbar: user profile unavailable".to_string())?.join("topbar-taskbar-state.txt");
    Ok(bar_dir().try_exists().map_err(|e| e.to_string())? || snapshot.try_exists().map_err(|e| e.to_string())?
        || !winrust_common::proc::pids("topbar.exe").is_empty()
        || crate::task::desktop_task_present("topbar")? || crate::task::desktop_task_present("reshell")?
        || desktop_run_present(sid, "topbar")? || desktop_run_present(sid, "reshell")?)
}

/// Enabled even if only a startup entry or retained recovery snapshot remains after interrupted cleanup.
pub(crate) fn bar_leftovers() -> bool {
    prior_bar_installation().unwrap_or(true)
}

pub(crate) fn bar_install() -> Result<(), String> {
    same_desktop_user()?;
    let prior = prior_bar_installation()?;
    with_payload(&["topbar.exe", "rs-du.exe", "reshell.exe", "oxid-settings.exe"], |d| {
        let helper = d.join("topbar.exe");
        let prepare = if prior { ["--check-taskbar-backup", "--prepare-install"] }
            else { ["--check-taskbar-clean", "--prepare-clean-install"] };
        // The staged helper checks and durably captures the current native state before stopping any old component.
        for arg in prepare { run(&helper.to_string_lossy(), &[arg])?; }
        fs::create_dir_all(bar_dir()).map_err(|e| e.to_string())?;
        let _ = run("taskkill", &["/f", "/im", "oxid-settings.exe"]);
        put(&d.join("oxid-settings.exe"), &bar_dir().join("oxid-settings.exe"))?;
        let dst = bar_dir().join("topbar.exe");
        let _ = run("taskkill", &["/f", "/im", "topbar.exe"]);
        put(&d.join("topbar.exe"), &dst)?;
        fs::create_dir_all(tm_dir()).map_err(|e| e.to_string())?;
        put(&d.join("rs-du.exe"), &tm_dir().join("rs-du.exe"))?; // topbar menu "Чистильщик диска"
        let rsh = bar_dir().join("reshell.exe"); // Win+1/2/3 desktop hotkeys, no args = hotkeys
        let _ = run("taskkill", &["/f", "/im", "reshell.exe"]);
        put(&d.join("reshell.exe"), &rsh)?;
        if logon_task("reshell", &rsh) {
            let _ = run("reg", &["delete", RUN_KEY, "/v", "reshell", "/f"]);
        } else {
            run("reg", &["add", RUN_KEY, "/v", "reshell", "/t", "REG_SZ", "/d", &format!("\"{}\"", rsh.display()), "/f"])?; // fallback
        }
        let _ = winrust_common::launch::program(&rsh.to_string_lossy());
        // The bar runs elevated (a task with the highest run level starts it at logon without a UAC prompt): that lets it close
        // elevated windows and click elevated apps' tray icons. It starts everything else through explorer, i.e. unelevated.
        // Fallback when the task cannot be made: the plain Run key and a normal-rights bar.
        if user_task("topbar", &dst, "", true, crate::task::When::Logon).is_ok() && crate::task::run("topbar").is_ok() {
            let _ = run("reg", &["delete", RUN_KEY, "/v", "topbar", "/f"]);
        } else {
            WARN.lock().unwrap().push(t!("задача topbar не создана: запуск через Run, без прав администратора", "topbar task was not created: it starts via Run, without administrator rights", ja: "topbar タスクを作成できませんでした: 管理者権限なしで Run 経由で起動します", pt: "a tarefa topbar não foi criada: ela inicia pelo Run, sem direitos de administrador", zh: "topbar 计划任务未创建：它将通过 Run 启动，没有管理员权限", es: "no se creó la tarea topbar: se inicia mediante Run, sin permisos de administrador", de: "Aufgabe topbar wurde nicht erstellt: Sie startet über Run, ohne Administratorrechte", fr: "la tâche topbar n’a pas été créée : elle démarre via Run, sans droits d’administrateur", tr: "topbar görevi oluşturulamadı: yönetici izni olmadan Çalıştır üzerinden başlayacak", tw: "未建立 topbar 排程工作：它將透過 Run 機碼啟動，且不具系統管理員權限", ar: "لم تُنشأ مهمة topbar: فهي تبدأ عبر Run، دون صلاحيات المسؤول", uk: "завдання topbar не створено: запуск через Run, без прав адміністратора", pl: "nie utworzono zadania topbar: uruchamia się przez Run, bez uprawnień administratora").into());
            run("reg", &["add", RUN_KEY, "/v", "topbar", "/t", "REG_SZ", "/d", &format!("\"{}\"", dst.display()), "/f"])?;
            let _ = winrust_common::launch::program(&dst.to_string_lossy()); // normal user token, like rs-launcher
        }
        Ok(())
    })
}

pub(crate) fn bar_uninstall() -> Result<(), String> {
    same_desktop_user()?;
    if rx_installed() || rx_leftovers() {
        return Err(t!("Сначала завершите восстановление рабочего стола Windows, чтобы не потерять панель задач.",
            "Finish restoring the Windows desktop first so the taskbar remains available.").into());
    }
    with_payload(&["topbar.exe"], |d| {
        restore_windows_shell()?; // keep the bar running until Explorer can take over
        clear_desktop_autostart("topbar", &bar_dir().join("topbar.exe"), "")?;
        clear_desktop_autostart("reshell", &bar_dir().join("reshell.exe"), "")?;
        profile_uninstall()?;
        let _ = run("taskkill", &["/f", "/im", "reshell.exe"]);
        let _ = run("taskkill", &["/f", "/im", "topbar.exe"]);
        let _ = run("taskkill", &["/f", "/im", "oxid-settings.exe"]);
        // An old installed helper may exit successfully without restoring the native taskbar.
        run(&d.join("topbar.exe").to_string_lossy(), &["--restore"])?;
        let dir = bar_dir();
        match fs::remove_dir_all(&dir) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("{}: {e}", dir.display())),
        }
        cleaner_release(tm_dir().join("rtaskmgr-win32.exe").is_file());
        run(&d.join("topbar.exe").to_string_lossy(), &["--forget-restored-taskbar-state"])
    })
}
