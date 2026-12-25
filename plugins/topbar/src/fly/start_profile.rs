use super::*;
use super::profile_plan::{candidate, drive_path, plan};
use std::path::Path;
use windows::{
    Win32::{
        System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, IPersistFile, STGM},
        UI::Shell::{IShellLinkW, SLGP_RAWPATH, ShellLink},
    },
    core::{Interface, PCWSTR},
};
use windows_sys::Win32::{Storage::FileSystem::GetDriveTypeW, System::RemoteDesktop::ProcessIdToSessionId};

const MAX_APPS: usize = 16;
const DRIVE_FIXED: u32 = 3;
static STARTING: AtomicBool = AtomicBool::new(false);

pub(super) unsafe fn menu_for_group(hw: HWND, idx: usize, x: i32, y: i32) {
    let apps = {
        let pins = lock_pins();
        let Some(crate::start_pins::StartItem::Group { apps, .. }) = pins.items.get(idx) else { return };
        apps.clone()
    };
    let menu = CreatePopupMenu();
    if menu.is_null() { return; }
    let label = t!("Запустить недостающие приложения", "Launch missing apps",
        cs: "Spustit dosud neotevřené aplikace", ja: "起動していないアプリを開く", pt: "Abrir aplicativos não iniciados", zh: "启动尚未运行的应用",
        es: "Abrir aplicaciones que no se estén ejecutando", de: "Noch nicht laufende Apps starten",
        fr: "Lancer les applications non ouvertes", tr: "Çalışmayan uygulamaları başlat",
        tw: "啟動尚未執行的應用程式", ko: "실행되지 않은 앱 열기");
    let mut at = POINT { x, y };
    ClientToScreen(hw, &mut at);
    AppendMenuW(menu, if STARTING.load(Relaxed) { MF_GRAYED } else { MF_STRING }, 1, wide(label).as_ptr());
    let choice = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, at.x, at.y, 0, hw, null());
    DestroyMenu(menu);
    if choice != 1 || STARTING.swap(true, Relaxed) { return; }

    // Only members explicitly pinned from the installed Start catalog can be launched as a group.
    let allowed = {
        let catalog = lock_apps();
        apps.iter().take(MAX_APPS).map(|path| {
            catalog.iter().find(|a| !a.loose && !a.is_store && !a.is_group
                && a.path_str.eq_ignore_ascii_case(path)).map(|a| a.path_str.clone())
        }).collect::<Vec<_>>()
    };
    let over_limit = apps.len().saturating_sub(MAX_APPS);
    close();
    if thread::Builder::new().spawn(move || {
        start_apps(allowed, over_limit);
        STARTING.store(false, Relaxed);
    }).is_err() {
        STARTING.store(false, Relaxed);
        status_message(t!("Не удалось запустить группу приложений.", "Could not start the app group.",
            cs: "Skupinu aplikací se nepodařilo spustit.", ja: "アプリのグループを起動できませんでした。",
            pt: "Não foi possível iniciar o grupo de aplicativos.", zh: "无法启动应用组。",
            es: "No se pudo iniciar el grupo de aplicaciones.", de: "Die App-Gruppe konnte nicht gestartet werden.",
            fr: "Impossible de lancer le groupe d’applications.", tr: "Uygulama grubu başlatılamadı.",
            tw: "無法啟動應用程式群組。", ko: "앱 그룹을 시작할 수 없습니다."));
    }
}

fn fixed_drive(path: &str) -> bool {
    drive_path(path).is_some() && unsafe { GetDriveTypeW(wide(&format!("{}:\\", &path[..1])).as_ptr()) } == DRIVE_FIXED
}

fn local_path(path: &str) -> Option<(PathBuf, String)> {
    if !fixed_drive(path) { return None; }
    let file = std::fs::canonicalize(path).ok()?;
    let text = file.to_str()?;
    let clean = text.strip_prefix(r"\\?\").unwrap_or(text);
    let clean = clean.to_owned();
    fixed_drive(&clean).then_some((file, clean))
}

fn local_file(path: &str) -> Option<String> {
    local_path(path).filter(|(file, _)| file.is_file()).map(|(_, clean)| clean)
}

fn link_app(path: &str) -> Option<(String, String)> {
    let link = unsafe { CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()? };
    unsafe {
        link.cast::<IPersistFile>().ok()?.Load(PCWSTR(wide(path).as_ptr()), STGM(0)).ok()?;
        let mut args = [0u16; 2];
        link.GetArguments(&mut args).ok()?;
        if args[0] != 0 { return None; }
        let mut buf = [0u16; 520];
        link.GetPath(&mut buf, null_mut(), SLGP_RAWPATH.0 as u32).ok()?;
        let end = buf.iter().position(|c| *c == 0)?;
        let target = String::from_utf16(&buf[..end]).ok()?;
        buf.fill(0);
        link.GetWorkingDirectory(&mut buf).ok()?;
        let end = buf.iter().position(|c| *c == 0)?;
        Some((target, String::from_utf16(&buf[..end]).ok()?))
    }
}

fn approved_target(path: &str, com: bool) -> Option<String> {
    let source = local_file(path)?;
    let path = Path::new(&source);
    let exe = if com && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) {
        let (target, working_dir) = link_app(&source)?;
        if !candidate(&target) { return None; }
        let target = local_file(&target)?;
        if !working_dir.is_empty() {
            let (dir, working_dir) = local_path(&working_dir)?;
            let parent = Path::new(&target).parent()?.to_str()?;
            if !dir.is_dir() || working_dir.to_lowercase() != parent.to_lowercase() { return None; }
        }
        target
    } else {
        source
    };
    candidate(&exe).then_some(exe)
}

fn session_id(pid: u32) -> Option<u32> {
    let mut session = 0;
    (unsafe { ProcessIdToSessionId(pid, &mut session) } != 0).then_some(session)
}

fn start_apps(items: Vec<Option<String>>, over_limit: usize) {
    let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };
    let targets = items.into_iter().map(|item| item.and_then(|path| approved_target(&path, com))).collect::<Vec<_>>();
    if com { unsafe { CoUninitialize() }; }
    let pid = std::process::id();
    let snapshot = winrust_common::proc::list();
    let Some(current_session) = session_id(pid).filter(|_| snapshot.iter().any(|(p, _)| *p == pid)) else {
        status_message(t!("Не удалось проверить запущенные приложения.", "Could not check which apps are running.",
            cs: "Nepodařilo se zjistit běžící aplikace.", ja: "実行中のアプリを確認できませんでした。",
            pt: "Não foi possível verificar os aplicativos em execução.", zh: "无法检查正在运行的应用。",
            es: "No se pudo comprobar qué aplicaciones se están ejecutando.", de: "Laufende Apps konnten nicht ermittelt werden.",
            fr: "Impossible de détecter les applications en cours.", tr: "Çalışan uygulamalar denetlenemedi.",
            tw: "無法檢查正在執行的應用程式。", ko: "실행 중인 앱을 확인할 수 없습니다."));
        return;
    };
    let plan = plan(targets, |path| {
        let Some(file) = Path::new(path).file_name().and_then(|p| p.to_str()) else { return true };
        snapshot.iter().filter(|(_, name)| name.eq_ignore_ascii_case(file)).any(|(pid, _)| {
            if session_id(*pid) != Some(current_session) { return false; }
            winrust_common::proc::exe_path(*pid).is_none_or(|running| {
                running.to_lowercase() == path.to_lowercase()
                    || local_file(&running).is_some_and(|p| p.to_lowercase() == path.to_lowercase())
            })
        })
    });
    let started = plan.start.iter().filter(|path| winrust_common::launch::desktop_app_no_args(Path::new(path))).count();
    let failed = plan.start.len() - started;
    let skipped = plan.unsupported + over_limit;
    if failed != 0 || skipped != 0 {
        status_message(&tf!(
            "Запущено: {}. Уже запущено: {}. Пропущено: {}. Не удалось запустить: {}.",
            "Started: {}. Already running: {}. Skipped: {}. Could not start: {}.",
            cs: "Spuštěno: {}. Již běží: {}. Přeskočeno: {}. Nepodařilo se spustit: {}.", ja: "起動: {}。実行中: {}。スキップ: {}。起動できませんでした: {}。",
            pt: "Iniciados: {}. Já em execução: {}. Ignorados: {}. Falha ao iniciar: {}.",
            zh: "已启动：{}。已在运行：{}。已跳过：{}。无法启动：{}。",
            es: "Abiertas: {}. Ya en ejecución: {}. Omitidas: {}. No se pudieron abrir: {}.",
            de: "Gestartet: {}. Bereits aktiv: {}. Übersprungen: {}. Start fehlgeschlagen: {}.",
            fr: "Lancées : {}. Déjà ouvertes : {}. Ignorées : {}. Échecs : {}.",
            tr: "Başlatılan: {}. Zaten çalışan: {}. Atlanan: {}. Başlatılamayan: {}.",
            tw: "已啟動：{}。已在執行：{}。已略過：{}。無法啟動：{}。",
            ko: "시작함: {}. 이미 실행 중: {}. 건너뜀: {}. 시작 실패: {}.",
            started, plan.running, skipped, failed));
    } else if started == 0 && plan.running > 0 {
        status_message(t!("Все приложения группы уже запущены.", "All apps in this group are already running.",
            cs: "Všechny aplikace v této skupině již běží.", ja: "このグループのアプリはすべて実行中です。", pt: "Todos os aplicativos do grupo já estão em execução.",
            zh: "此组中的所有应用都已在运行。", es: "Todas las aplicaciones del grupo ya están en ejecución.",
            de: "Alle Apps dieser Gruppe laufen bereits.", fr: "Toutes les applications du groupe sont déjà ouvertes.",
            tr: "Bu gruptaki tüm uygulamalar zaten çalışıyor.", tw: "此群組中的所有應用程式均已在執行。",
            ko: "이 그룹의 앱이 모두 실행 중입니다."));
    }
}

fn status_message(message: &str) {
    let title = t!("Запуск группы", "App group",
        cs: "Skupina aplikací", ja: "アプリのグループ", pt: "Grupo de aplicativos", zh: "应用组", es: "Grupo de aplicaciones",
        de: "App-Gruppe", fr: "Groupe d’applications", tr: "Uygulama grubu", tw: "應用程式群組", ko: "앱 그룹");
    unsafe { MessageBoxW(null_mut(), wide(message).as_ptr(), wide(title).as_ptr(), MB_OK | MB_ICONINFORMATION) };
}



#[cfg(test)]
mod tests {
    use super::*;

    struct LinkFixture(PathBuf);
    impl Drop for LinkFixture {
        fn drop(&mut self) { let _ = std::fs::remove_file(&self.0); }
    }

    #[test]
    fn profile_shortcut_uses_only_its_argumentless_executable() {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap(); }
        struct Uninit;
        impl Drop for Uninit {
            fn drop(&mut self) { unsafe { CoUninitialize() }; }
        }
        let _com = Uninit;
        let file = LinkFixture(std::env::temp_dir().join(format!("elevenrust-profile-link-{}.lnk", std::process::id())));
        let link: IShellLinkW = unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap() };
        let exe = std::env::current_exe().unwrap();
        let full = exe.to_str().unwrap();
        let lnk = file.0.to_str().unwrap();
        unsafe {
            link.SetPath(PCWSTR(wide(full).as_ptr())).unwrap();
            link.cast::<IPersistFile>().unwrap().Save(PCWSTR(wide(lnk).as_ptr()), true).unwrap();
        }
        let expected = local_file(full).expect("the test binary is an existing local executable");
        assert_eq!(approved_target(lnk, true).as_deref(), Some(expected.as_str()));
        assert!(approved_target(lnk, false).is_none());
        unsafe {
            link.SetArguments(PCWSTR(wide("--run-another-target").as_ptr())).unwrap();
            link.cast::<IPersistFile>().unwrap().Save(PCWSTR(wide(lnk).as_ptr()), true).unwrap();
        }
        assert!(approved_target(lnk, true).is_none());
    }
}
