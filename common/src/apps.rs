//! Installed apps as Windows' own Start lists them: the shell's Apps folder. Store (MSIX) apps such as the new Outlook,
//! Settings, Calculator or Terminal have no Start Menu shortcut and their program sits in the protected WindowsApps folder
//! under a name of its own (Outlook is `olk.exe`), so a file name search never finds them: they are found here, by their
//! display name, and started by their app id.
//!
//! The matching and merging below is plain Rust and tests on any host; reading the Apps folder and starting an app need
//! the `apps` feature (COM through the `windows` crate).

/// How a search row names an Apps folder item: `shell:AppsFolder\<app id>`, the address Windows itself uses.
pub const ROW_PREFIX: &str = r"shell:AppsFolder\";

const START_MENU: &str = r"\start menu\programs\";
const START_MENU_STARTUP: &str = r"\start menu\programs\startup\";

pub const SETTINGS_NAME: &str = "ElevenRust Settings";
pub const SETTINGS_LEGACY: &str = "WinRust Settings";
pub const SETTINGS_LEGACY_LOWER: &str = "winrust settings";

/// Keep the installed shortcut's stable identity, but present it in the user's interface language.
pub fn settings_display_name() -> &'static str {
    use crate::Lang::*;
    match crate::lang!() {
        En => SETTINGS_NAME, Ru => "Параметры ElevenRust", Ja => "ElevenRust 設定",
        Pt => "Configurações do ElevenRust", Zh => "ElevenRust 设置", Cs => "Nastavení ElevenRust",
        Es => "Configuración de ElevenRust", De => "ElevenRust-Einstellungen", Fr => "Paramètres ElevenRust",
        Tr => "ElevenRust Ayarları", ZhTw => "ElevenRust 設定", Ko => "ElevenRust 설정",
        Uk => "Параметри ElevenRust", Pl => "Ustawienia ElevenRust", Ar => "إعدادات ElevenRust",
    }
}

pub fn settings_label(name: &str) -> bool {
    name.eq_ignore_ascii_case(SETTINGS_LEGACY) || name.eq_ignore_ascii_case(SETTINGS_NAME)
}

fn settings_identity_in(name: &str, target: &str, has_arguments: bool, program_files: &str) -> bool {
    if has_arguments || !settings_label(name) { return false; }
    target.eq_ignore_ascii_case(r"%ProgramFiles%\rust-settings\rust-settings.exe")
        || (!program_files.is_empty()
            && target.eq_ignore_ascii_case(&format!(r"{}\rust-settings\rust-settings.exe", program_files.trim_end_matches('\\'))))
}

/// Start can preserve a cached shell display name after updating a shortcut. Apply the new name
/// only to this installed executable, not to another app or a user's custom shortcut.
pub fn settings_identity(name: &str, target: &str, has_arguments: bool) -> bool {
    if has_arguments || !settings_label(name) { return false; }
    let root = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into());
    settings_identity_in(name, target, has_arguments, &root)
}

/// Prefer the current .lnk, then the compatible .lnk, then an AppsFolder row for the same app.
pub fn settings_path_priority(path: &str) -> u8 {
    let file = path.rsplit('\\').next().unwrap_or(path);
    if file.eq_ignore_ascii_case("ElevenRust Settings.lnk") { 0 }
    else if file.eq_ignore_ascii_case("WinRust Settings.lnk") { 1 }
    else { 2 }
}

/// One installed app: a Start Menu shortcut or an entry of the Apps folder.
#[derive(Clone, Debug, PartialEq)]
pub struct App {
    pub name: String,
    /// The search row that opens it: the shortcut's path, or `shell:AppsFolder\<app id>`.
    pub row: String,
    lower: String,
    initials: String,
    branded_settings: bool,
}

impl App {
    fn with_row(name: String, row: String) -> Self {
        let lower = name.to_lowercase();
        let initials = initials(&lower);
        Self { name, row, lower, initials, branded_settings: false }
    }

    #[cfg(any(feature = "apps", test))]
    fn brand_settings(self) -> Self {
        Self { branded_settings: true, ..Self::with_row(settings_display_name().into(), self.row) }
    }

    /// An Apps folder entry, by its display name and app id.
    pub fn new(name: impl Into<String>, id: impl AsRef<str>) -> Self {
        Self::with_row(name.into(), format!("{ROW_PREFIX}{}", id.as_ref()))
    }

    /// A Start Menu shortcut: its name is the file's.
    pub fn shortcut(path: impl Into<String>) -> Self {
        let path = path.into();
        let file = path.rsplit('\\').next().unwrap_or(&path);
        let name = file.get(..file.len().saturating_sub(4)).unwrap_or(file).to_string();
        Self::with_row(name, path)
    }
}

/// The first letter of every word: "visual studio code" -> "vsc".
pub fn initials(lower: &str) -> String {
    lower.split(|c: char| !c.is_alphanumeric()).filter_map(|w| w.chars().next()).collect()
}

/// The app id of a search row made by [`App::row`]; None for a file path or any other row.
pub fn id_of(row: &str) -> Option<&str> {
    let head = row.get(..ROW_PREFIX.len())?;
    head.eq_ignore_ascii_case(ROW_PREFIX).then(|| &row[ROW_PREFIX.len()..]).filter(|id| !id.is_empty())
}

/// An Apps folder id that is an app (a package's `Family!App`, a program path, a Windows component), not a document,
/// manual or web link the folder also lists.
pub fn is_app_id(id: &str) -> bool {
    id.contains('!') || id.as_bytes().last_chunk::<4>().is_some_and(|t| t.eq_ignore_ascii_case(b".exe")) || id.starts_with("Microsoft.Windows.")
}

/// A shortcut in a Start Menu programs folder (not one in its Startup folder): how desktop apps are found by file name.
pub fn is_start_menu_app(path: &str) -> bool {
    is_own_start_menu_app(path, &[])
}

/// This account's Start Menu programs folders, lower case and ending in `\`: the all-users one (ProgramData) and the
/// user's own (APPDATA), the two Start itself lists. The user's one is left out when APPDATA is not set.
pub fn own_start_menus() -> Vec<String> {
    let mut bases = vec![crate::launch::program_data_dir()];
    if let Some(a) = std::env::var_os("APPDATA").filter(|a| !a.is_empty()) {
        bases.push(a.to_string_lossy().into_owned());
    }
    bases
        .iter()
        .map(|b| format!(r"{}\microsoft\windows\start menu\programs\", b.trim_end_matches('\\').to_lowercase()))
        .collect()
}

/// [`is_start_menu_app`] in one of `menus` ([`own_start_menus`]): the file search also finds the Start Menus of every
/// other account on the PC (other people, service accounts), which are not this user's apps. Any Start Menu counts when
/// `menus` is empty.
fn is_own_start_menu_app(path: &str, menus: &[String]) -> bool {
    let lower = path.to_lowercase();
    lower.ends_with(".lnk") && lower.contains(START_MENU) && !lower.contains(START_MENU_STARTUP)
        && (menus.is_empty() || menus.iter().any(|m| lower.starts_with(m.as_str())))
}

#[path = "app_score.rs"]
mod scoring;
pub use scoring::score_pre;

/// The level a [`score_pre`] score ranks at once launches count: the name starting with the query (0) and a later word
/// doing so (1) are one level, so "ch" puts Google Chrome, started every day, above Character Map, never started; the
/// order within it is launches first, then the score. The same holds for the scores of a query typed in the other
/// keyboard layout (Start adds 4 to them).
pub fn rank_level(score: u8) -> u8 {
    match score {
        0 | 1 => 0,
        4 | 5 => 4,
        s => s,
    }
}

/// The most Apps folder rows one query adds: one typed letter must not push every file off the card.
pub const MAX_APP_ROWS: usize = 8;

/// Joins the Start Menu shortcuts and the Apps folder entries into one list of apps: an Apps folder entry with the name
/// of a shortcut is left out (the shortcut stays: it can be shown in its folder and run as administrator), and so is
/// anything that is no app (documents, web links) or an uninstaller.
pub fn join(shortcuts: impl IntoIterator<Item = String>, folder: impl IntoIterator<Item = (String, String)>) -> Vec<App> {
    let mut v: Vec<App> = shortcuts.into_iter().filter(|p| is_start_menu_app(p)).map(App::shortcut).collect();
    let mut names: std::collections::HashSet<String> = v.iter().map(|a| a.lower.clone()).collect();
    for (name, id) in folder {
        if is_app_id(&id) && names.insert(name.to_lowercase()) {
            v.push(App::new(name, id));
        }
    }
    v.retain(|a| !a.lower.contains("uninstall"));
    v
}

/// The app rows for query `q`, best first: the Start Menu shortcuts in `found` (they are taken out of it) together with the
/// apps in `apps` that match by name, initials included ("vsc", "vs code"), which the file name search misses. An app
/// whose row or name a shortcut in `found` already has is left out, and so is a second shortcut of the same name (the
/// all-users and the user's Start Menu can both have one). Shortcuts in other accounts' Start Menus stay in `found` as
/// plain files. Order: match quality, then shorter names.
pub fn app_rows(found: &mut Vec<String>, apps: &[App], q: &str) -> Vec<String> {
    app_rows_in(found, apps, q, &own_start_menus(), |_| 0)
}

/// [`app_rows`] with the apps launched more often first among equally good matches ([`rank_level`]), as Start orders
/// them: `uses` gives the launches of an app by its lower-case name (`usage::count`). A weaker match still comes after:
/// an app found only by its initials or by letters inside a word stays below any whose word starts with the query.
pub fn app_rows_by(found: &mut Vec<String>, apps: &[App], q: &str, uses: impl Fn(&str) -> u32) -> Vec<String> {
    app_rows_in(found, apps, q, &own_start_menus(), uses)
}

/// As [`app_rows_by`], with an optional availability probe for matching application candidates.
pub fn app_rows_by_checked(found: &mut Vec<String>, apps: &[App], q: &str, uses: impl Fn(&str) -> u32, keep: impl Fn(&str) -> bool) -> Vec<String> {
    app_rows_checked(found, apps, q, &own_start_menus(), uses, keep)
}

fn app_rows_in(found: &mut Vec<String>, apps: &[App], q: &str, menus: &[String], uses: impl Fn(&str) -> u32) -> Vec<String> {
    app_rows_checked(found, apps, q, menus, uses, |_| true)
}

struct Query<'a> {
    whole: String,
    whole_chars: usize,
    terms: Vec<(&'a str, usize)>,
}

impl<'a> Query<'a> {
    fn new(lower_q: &'a str) -> Self {
        let terms: Vec<(&str, usize)> = lower_q.split_whitespace().map(|t| (t, t.chars().count())).collect();
        let whole = terms.iter().map(|t| t.0).collect::<Vec<_>>().join(" ");
        Self { whole_chars: whole.chars().count(), whole, terms }
    }
}

/// [`score_pre`] for the whole query; a query of several words that does not match as a whole still matches (as 3) when
/// every word does on its own ("code visual").
fn score_query(lower: &str, initials: &str, q: &Query) -> Option<u8> {
    score_pre(lower, initials, &q.whole, q.whole_chars)
        .or_else(|| (q.terms.len() > 1 && q.terms.iter().all(|&(t, n)| score_pre(lower, initials, t, n).is_some())).then_some(3))
}

fn app_rows_checked(found: &mut Vec<String>, apps: &[App], q: &str, menus: &[String], uses: impl Fn(&str) -> u32, keep: impl Fn(&str) -> bool) -> Vec<String> {
    use std::cmp::Reverse;
    let lower_q = q.to_lowercase();
    let query = Query::new(&lower_q);
    if query.terms.is_empty() { return vec![]; }
    let flipped_q = crate::search::flip_layout(&lower_q);
    let flipped = (flipped_q != lower_q).then(|| Query::new(&flipped_q));
    let score = |lower: &str, initials: &str| score_query(lower, initials, &query)
        .or_else(|| flipped.as_ref().and_then(|q| score_query(lower, initials, q)).map(|s| s + 4));
    let own = apps.iter().filter(|a| a.branded_settings).collect::<Vec<_>>();
    let own_row = |p: &str| own.iter().any(|a| a.row.eq_ignore_ascii_case(p));
    let own_preferred = own.iter().copied().filter(|a| keep(&a.row)).min_by_key(|a| settings_path_priority(&a.row));
    let mut rows: Vec<(u8, Reverse<u32>, u8, usize, String, String)> = vec![]; // (level, launches, score, name length, lower name, row)
    for p in found.extract_if(.., |p| is_own_start_menu_app(p, menus)) {
        if own_row(&p) || !keep(&p) { continue }
        let file = p.rsplit('\\').next().unwrap_or(&p);
        let stem = file.get(..file.len().saturating_sub(4)).unwrap_or(file).to_lowercase();
        let s = score(&stem, &initials(&stem)).unwrap_or(3); // the service matched it: at least "inside"
        rows.push((rank_level(s), Reverse(uses(&stem)), s, stem.chars().count(), stem, p));
    }
    let mut extra: Vec<(u8, Reverse<u32>, u8, usize, String, String)> = apps
        .iter()
        .filter(|a| !a.branded_settings && !rows.iter().any(|r| r.4 == a.lower || r.5.eq_ignore_ascii_case(&a.row)))
        .filter_map(|a| {
            let s = score(&a.lower, &a.initials)?;
            Some((rank_level(s), Reverse(uses(&a.lower)), s, a.lower.chars().count(), a.lower.clone(), a.row.clone()))
        })
        .collect();
    if let Some(app) = own_preferred {
        let score = score(&app.lower, &app.initials).or_else(|| score("elevenrust settings", "es"))
            .or_else(|| score(SETTINGS_LEGACY_LOWER, "ws"));
        if let Some(score) = score {
            extra.push((rank_level(score), Reverse(uses(&app.lower)), score, app.lower.chars().count(), app.lower.clone(), app.row.clone()));
        }
    }
    extra.sort();
    // Probing a .lnk may open the shortcut and its target. Walk the ranking until the
    // eight visible catalog rows are live; let a duplicate take the place of a stale row.
    let first_extra = rows.len();
    for candidate in extra {
        if rows.len() > first_extra && rows.last().is_some_and(|last| last.4 == candidate.4) { continue; }
        if !own_preferred.is_some_and(|app| app.row == candidate.5) && !keep(&candidate.5) { continue; }
        rows.push(candidate);
        if rows.len() - first_extra == MAX_APP_ROWS { break; }
    }
    rows.sort();
    rows.dedup_by(|a, b| a.4 == b.4); // same name: same score and launches, so next to each other after the sort
    rows.into_iter().map(|r| r.5).collect()
}

/// The name a launch of search row `row` is counted under (lower case), as Start counts it: a shortcut's file name, an
/// Apps folder entry's display name (`name` looks it up). None for a row that is no app.
pub fn usage_name(row: &str, name: impl FnOnce(&str) -> Option<String>) -> Option<String> {
    if id_of(row).is_some() {
        return name(row).map(|n| n.to_lowercase());
    }
    is_start_menu_app(row).then(|| {
        let file = row.rsplit('\\').next().unwrap_or(row);
        file.get(..file.len().saturating_sub(4)).unwrap_or(file).to_lowercase()
    })
}

#[cfg(feature = "apps")]
pub use shell::*;

#[cfg(feature = "apps")]
pub(crate) fn start_menu_bases() -> Vec<std::path::PathBuf> {
    let mut bases = vec![std::path::PathBuf::from(crate::launch::program_data_dir())];
    if let Some(b) = std::env::var_os("APPDATA") {
        bases.push(std::path::PathBuf::from(b));
    }
    bases
}

#[cfg(feature = "apps")]
mod shell {
    use super::App;
    use std::sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}};
    use std::time::{Duration, Instant};
    use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize};
    use windows::Win32::UI::Shell::{
        ACTIVATEOPTIONS, ApplicationActivationManager, BHID_EnumItems, FOLDERID_AppsFolder, IApplicationActivationManager, IEnumShellItems, IShellItem,
        KF_FLAG_DEFAULT, SHGetKnownFolderItem, SIGDN, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
    };
    use windows::core::PCWSTR;

    // Shell objects belong to the thread that made them; the apartment is left on every return.
    struct Apartment(bool);
    impl Apartment {
        fn new() -> Self {
            Self(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() })
        }
    }
    impl Drop for Apartment {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }

    /// (display name, app id) of everything in the shell's Apps folder (what the Windows Start menu lists).
    pub fn apps_folder() -> Vec<(String, String)> {
        let mut out = vec![];
        unsafe {
            let _com = Apartment::new();
            let Ok(folder) = SHGetKnownFolderItem::<IShellItem>(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None) else { return out };
            let Ok(en) = folder.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems) else { return out };
            loop {
                let mut items = [None];
                let mut got = 0u32;
                if en.Next(&mut items, Some(&mut got)).is_err() || got == 0 {
                    break;
                }
                let Some(it) = items[0].take() else { break };
                let name = |k: SIGDN| {
                    it.GetDisplayName(k).ok().map(|p| {
                        let s = p.to_string().unwrap_or_default();
                        CoTaskMemFree(Some(p.0 as *const _));
                        s
                    })
                };
                if let (Some(n), Some(id)) = (name(SIGDN_NORMALDISPLAY), name(SIGDN_PARENTRELATIVEPARSING)) {
                    out.push((n, id));
                }
            }
        }
        out
    }

    /// Starts a Store app by its app id through the activation manager. This works without Explorer as the shell, where
    /// `shell:AppsFolder\<id>` handed to ShellExecute fails with "class not registered". false = it did not start.
    pub fn activate(aumid: &str) -> bool {
        let id: Vec<u16> = aumid.encode_utf16().chain([0]).collect();
        unsafe {
            let _com = Apartment::new();
            CoCreateInstance::<_, IApplicationActivationManager>(&ApplicationActivationManager, None, CLSCTX_ALL)
                .and_then(|m| m.ActivateApplication(PCWSTR(id.as_ptr()), PCWSTR::null(), ACTIVATEOPTIONS(0)))
                .is_ok()
        }
    }

    /// The program file the Apps folder id of a desktop app names: the id is that path, often below a known folder
    /// ("{6D809377-6AF0-444B-8957-A3773F02200E}\VideoLAN\VLC\vlc.exe" is in Program Files). None for Store apps.
    pub fn program_path(id: &str) -> Option<String> {
        use windows::Win32::System::Com::CLSIDFromString;
        use windows::Win32::UI::Shell::SHGetKnownFolderPath;
        if id.get(1..3) == Some(r":\") {
            return Some(id.to_string());
        }
        let (guid, rest) = id.strip_prefix('{')?.split_once(r"}\")?;
        let g: Vec<u16> = format!("{{{guid}}}").encode_utf16().chain([0]).collect();
        unsafe {
            let folder = CLSIDFromString(PCWSTR(g.as_ptr())).ok()?;
            let p = SHGetKnownFolderPath(&folder, KF_FLAG_DEFAULT, None).ok()?;
            let base = p.to_string().ok();
            CoTaskMemFree(Some(p.0 as *const _));
            Some(format!(r"{}\{rest}", base?))
        }
    }

    // Only a definitely missing path on a fixed drive can disprove an app row. Leave network, removable and
    // inaccessible targets in the list; no resolving shell links, repair dialogs, installers, or registry writes.
    fn on_fixed_drive(path: &str) -> bool {
        use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
        let [drive, b':', b'\\', ..] = path.as_bytes() else { return false };
        const DRIVE_FIXED: u32 = 3;
        let root = [u16::from(*drive), b':' as u16, b'\\' as u16, 0];
        drive.is_ascii_alphabetic() && unsafe { GetDriveTypeW(root.as_ptr()) } == DRIVE_FIXED
    }

    fn missing(path: &str) -> bool {
        on_fixed_drive(path) && std::fs::metadata(path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
    }

    fn raw_link(path: &str) -> Option<(String, bool)> {
        use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, IPersistFile, STGM};
        use windows::Win32::UI::Shell::{IShellLinkW, SLGP_RAWPATH, ShellLink};
        use windows::core::Interface;
        let file: Vec<u16> = path.encode_utf16().chain([0]).collect();
        unsafe {
            let _com = Apartment::new();
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            link.cast::<IPersistFile>().ok()?.Load(PCWSTR(file.as_ptr()), STGM(0)).ok()?;
            let mut buffer = [0; 1024];
            link.GetPath(&mut buffer, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32).ok()?;
            let target = String::from_utf16(&buffer[..buffer.iter().position(|&c| c == 0)?]).ok()?;
            if !target.as_bytes().last_chunk::<4>().is_some_and(|x| x.eq_ignore_ascii_case(b".exe")) { return None; }
            let mut args = [0; 2];
            link.GetArguments(&mut args).ok()?;
            Some((target, args[0] != 0))
        }
    }

    /// An app result that is not known to be stale. Call only on the search worker, never on the UI thread.
    pub fn app_row_not_known_stale(row: &str) -> bool {
        if let Some(id) = super::id_of(row) {
            if !id.as_bytes().last_chunk::<4>().is_some_and(|t| t.eq_ignore_ascii_case(b".exe")) {
                return true;
            }
            return !program_path(id).is_some_and(|path| missing(&path));
        }
        !super::is_start_menu_app(row) || (!missing(row) && (!on_fixed_drive(row) || !raw_link(row).is_some_and(|(path, _)| missing(&path))))
    }

    /// The .lnk files of the Start Menu programs folders, the machine's and the user's.
    fn start_menu_shortcuts() -> Vec<String> {
        fn walk(dir: &std::path::Path, depth: u8, out: &mut Vec<String>) {
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let p = e.path();
                if depth < 4 && e.file_type().is_ok_and(|t| t.is_dir()) {
                    walk(&p, depth + 1, out);
                } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) {
                    out.push(p.to_string_lossy().into_owned());
                }
            }
        }
        let mut out = vec![];
        for b in super::start_menu_bases() {
            walk(&b.join(r"Microsoft\Windows\Start Menu\Programs"), 0, &mut out);
        }
        out
    }

    /// The apps worth searching for: the Start Menu shortcuts and the Apps folder (Store apps).
    pub fn load() -> Vec<App> {
        let _com = Apartment::new();
        // Verify before joining by display name. A same-named unowned .lnk must not suppress the real app.
        let mut links: Vec<_> = start_menu_shortcuts().into_iter().map(App::shortcut).map(|a| {
            if super::settings_label(&a.name)
                && raw_link(&a.row).is_some_and(|(target, args)| super::settings_identity(&a.name, &target, args)) {
                return a.brand_settings();
            }
            a
        }).collect();
        let mut names: std::collections::HashSet<_> = links.iter().filter(|a| !a.branded_settings).map(|a| a.lower.clone()).collect();
        for (name, id) in apps_folder() {
            if !super::is_app_id(&id) { continue; }
            if super::settings_label(&name) && program_path(&id).is_some_and(|target| super::settings_identity(&name, &target, false)) {
                links.push(App::new(name, id).brand_settings());
            } else if names.insert(name.to_lowercase()) {
                links.push(App::new(name, id));
            }
        }
        links.retain(|a| !a.lower.contains("uninstall"));
        links
    }

    static CACHE: Mutex<Option<(Instant, Arc<Vec<App>>)>> = Mutex::new(None);
    static LOADING: AtomicBool = AtomicBool::new(false);

    fn store(apps: Vec<App>) -> Arc<Vec<App>> {
        let apps = Arc::new(apps);
        *CACHE.lock().unwrap() = Some((Instant::now(), apps.clone()));
        apps
    }

    /// The apps read last, reading them now (a few hundred ms, so never on a window thread) when nothing was read yet.
    pub fn catalog() -> Arc<Vec<App>> {
        if let Some((_, apps)) = CACHE.lock().unwrap().as_ref() {
            return apps.clone();
        }
        store(load())
    }

    /// Reads the apps again on a thread of its own when the last read is older than `age` (apps get installed and
    /// removed while the program runs). Returns at once.
    pub fn refresh_if_older(age: Duration) {
        let stale = CACHE.lock().unwrap().as_ref().is_none_or(|(at, _)| at.elapsed() >= age);
        if !stale || LOADING.swap(true, Ordering::AcqRel) {
            return;
        }
        let spawned = std::thread::Builder::new().spawn(|| {
            store(load());
            LOADING.store(false, Ordering::Release);
        });
        if spawned.is_err() {
            LOADING.store(false, Ordering::Release);
        }
    }

    /// The display name of the app search row `row`, from the apps read last.
    /// Avoid file I/O or COM on the renderer thread; the search worker has the freshly built catalog.
    pub fn cached_settings_name(row: &str) -> Option<String> {
        CACHE.lock().unwrap().as_ref().and_then(|(_, apps)| {
            apps.iter().find(|a| a.branded_settings && a.row.eq_ignore_ascii_case(row)).map(|a| a.name.clone())
        })
    }

    pub fn name_of(row: &str) -> Option<String> {
        CACHE.lock().unwrap().as_ref()?.1.iter().find(|a| a.row.eq_ignore_ascii_case(row)).map(|a| a.name.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Start Menus of a user called Alice, whatever account runs the tests.
    fn alice() -> Vec<String> {
        vec![
            r"c:\programdata\microsoft\windows\start menu\programs\".to_string(),
            r"c:\users\alice\appdata\roaming\microsoft\windows\start menu\programs\".to_string(),
        ]
    }

    #[test]
    fn installed_settings_normalizes_shell_cache_without_renaming_other_apps() {
        let pf = r"D:\Apps";
        let owned = r"D:\Apps\rust-settings\rust-settings.exe";
        assert!(settings_identity_in("WinRust Settings", owned, false, pf));
        assert!(settings_identity_in("ElevenRust Settings", owned, false, pf));
        assert!(settings_identity_in("WINRUST SETTINGS", r"d:\apps\RUST-SETTINGS\rust-settings.exe", false, pf));
        assert!(settings_identity_in("WinRust Settings", r"%ProgramFiles%\rust-settings\rust-settings.exe", false, pf));
        assert!(!settings_identity_in("WinRust Settings", r"D:\Downloads\rust-settings.exe", false, pf));
        assert!(!settings_identity_in("WinRust Settings", owned, true, pf));
        assert!(!settings_identity_in("My Settings", owned, false, pf));
        assert!(!settings_identity_in("WinRust Settings", "", false, pf));
        assert!(!settings_identity_in("WinRust Settings", r"D:\Apps\rust-settings\..\rust-settings\rust-settings.exe", false, pf));
    }

    #[test]
    fn normalized_settings_keeps_legacy_searchable_and_launch_path_unchanged() {
        let legacy = r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\WinRust Settings.lnk";
        let native = r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\ElevenRust Settings.lnk";
        let a = App::shortcut(legacy).brand_settings();
        assert_eq!(a.name, settings_display_name());
        assert_eq!(a.row, legacy);
        for query in ["winrust settings", "elevenrust settings", "ws", "settings"] {
            assert_eq!(app_rows_in(&mut vec![legacy.to_string()], std::slice::from_ref(&a), query, &alice(), |_| 0), [legacy]);
        }
        let b = App::shortcut(native).brand_settings();
        assert_eq!(app_rows_in(&mut vec![legacy.into(), native.into()], &[a, b], "settings", &alice(), |_| 0), [native]);
    }

    fn store_apps() -> Vec<App> {
        vec![
            App::new("Outlook", "Microsoft.OutlookForWindows_8wekyb3d8bbwe!Microsoft.OutlookforWindows"),
            App::new("Calculator", "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"),
            App::new("Settings", "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel"),
            App::new("Visual Studio Code", r"{6D809377-6AF0-444B-8957-A3773F02200E}\Microsoft VS Code\Code.exe"),
            App::new("Terminal", "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App"),
        ]
    }

    #[test]
    fn catalog_probes_only_enough_ranked_rows_to_fill_the_card() {
        use std::cell::Cell;
        let mut catalog: Vec<_> = (0..100).rev().map(|i| App::new(format!("Desk {i:02}"), format!("Package!App{i:02}"))).collect();
        // First name has a dead better-ranked alias, second is entirely stale.
        catalog.push(App::new("Desk 00", "AAA!Dead"));
        let calls = Cell::new(0);
        let rows = app_rows_checked(&mut vec![], &catalog, "desk", &[], |_| 0, |p| {
            calls.set(calls.get() + 1);
            !p.ends_with("!Dead") && !p.ends_with("!App01")
        });
        let expected: Vec<_> = [0, 2, 3, 4, 5, 6, 7, 8].map(|i| format!("{ROW_PREFIX}Package!App{i:02}")).into();
        assert_eq!(rows, expected);
        assert_eq!(calls.get(), MAX_APP_ROWS + 2, "probe the two dead rows, not the whole catalog");
    }

    #[test]
    fn direct_app_name_outranks_keyboard_layout_fallback() {
        let exact = App::new("Сркщьу", "Exact");
        let flip = App::new("Chrome", "Other");
        let (a,b) = (exact.row.clone(), flip.row.clone());
        let apps = [exact, flip];
        assert_eq!(app_rows_in(&mut vec![], &apps, "сркщьу", &[], |_| 0), [a, b]);
    }

    #[test]
    fn stale_app_rows_do_not_hide_valid_apps_or_touch_file_results() {
        let lnk = r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Editor.lnk";
        let vanished = r"C:\Program Files\Editor\Editor.exe";
        let desktop = App::new("Editor", vanished);
        let store = App::new("Editor", "Package!Editor");
        let file = r"C:\Documents\Editor project.txt";
        let mut found = vec![lnk.into(), file.into()];
        let rows = app_rows_checked(&mut found, &[desktop.clone(), store.clone()], "editor", &alice(), |_| 0,
            |row| row != lnk && row != desktop.row);
        assert_eq!(rows, [store.row]);
        assert_eq!(found, [file]);
    }

    #[cfg(feature = "apps")]
    #[test]
    fn missing_local_executable_is_not_an_application_result() {
        let dir = std::env::temp_dir().join(format!("winrust-app-test-{}-{}", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir(&dir).unwrap();
        let target = dir.join("Editor.exe");
        let row = format!("{ROW_PREFIX}{}", target.display());
        std::fs::write(&target, b"metadata only; not executable").unwrap();
        assert!(app_row_not_known_stale(&row));
        std::fs::remove_file(&target).unwrap();
        assert!(!app_row_not_known_stale(&row));
        std::fs::remove_dir(dir).unwrap();
        assert!(app_row_not_known_stale(r"shell:AppsFolder\Package!Editor"));
        assert!(app_row_not_known_stale(r"shell:AppsFolder\\\server\offline\Editor.exe"));
        assert!(app_row_not_known_stale(r"shell:AppsFolder\Microsoft.Windows.Settings"));
    }

    #[test]
    fn outlook_store_app_comes_before_its_helper_files() {
        // what rust-search answers for "outlook" on a machine with the new Outlook and Office installed
        let mut found = vec![
            r"C:\Program Files\Microsoft Office\root\Office16\OutlookUriHandler\OutlookUriLauncher.exe".to_string(),
            r"C:\Program Files\WindowsApps\microsoft.windowscommunicationsapps_16005.14326.22342.0_x64__8wekyb3d8bbwe\HxOutlook.exe".to_string(),
            r"C:\Program Files\TeamViewer\outlook".to_string(),
        ];
        let rows = app_rows(&mut found, &store_apps(), "outlook");
        assert_eq!(rows, vec![r"shell:AppsFolder\Microsoft.OutlookForWindows_8wekyb3d8bbwe!Microsoft.OutlookforWindows".to_string()]);
        assert_eq!(found.len(), 3, "file results stay below, untouched");
    }

    #[test]
    fn start_menu_shortcuts_and_store_apps_rank_together() {
        let mut found = vec![
            r"D:\Tools\code.exe".to_string(),
            r"C:\Users\Alice\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Visual Studio Code\Visual Studio Code.lnk".to_string(),
            r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Startup\Code Helper.lnk".to_string(),
        ];
        let rows = app_rows_in(&mut found, &store_apps(), "code", &alice(), |_| 0);
        // the shortcut wins over the Apps folder entry of the same name, and a Startup entry is no app
        assert_eq!(rows, vec![r"C:\Users\Alice\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Visual Studio Code\Visual Studio Code.lnk".to_string()]);
        assert_eq!(found, vec![r"D:\Tools\code.exe".to_string(), r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Startup\Code Helper.lnk".to_string()]);
    }

    #[test]
    fn join_prefers_shortcuts_and_drops_non_apps() {
        let apps = join(
            [
                r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Visual Studio Code\Visual Studio Code.lnk".to_string(),
                r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Startup\Helper.lnk".to_string(),
                r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Tool\Uninstall Tool.lnk".to_string(),
            ],
            [
                ("Visual Studio Code".to_string(), "Microsoft.VisualStudioCode".to_string()),
                ("Outlook".to_string(), "Microsoft.OutlookForWindows_8wekyb3d8bbwe!Microsoft.OutlookforWindows".to_string()),
                ("Tool Readme".to_string(), r"{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}\Tool\readme.txt".to_string()),
            ],
        );
        let rows: Vec<&str> = apps.iter().map(|a| a.row.as_str()).collect();
        assert_eq!(rows, vec![
            r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Visual Studio Code\Visual Studio Code.lnk",
            r"shell:AppsFolder\Microsoft.OutlookForWindows_8wekyb3d8bbwe!Microsoft.OutlookforWindows",
        ]);
    }

    #[test]
    fn a_shortcut_the_file_search_misses_is_found_by_initials() {
        // rust-search needs every word in the file name: "vs code" does not find "Visual Studio Code.lnk"
        let lnk = r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Visual Studio Code\Visual Studio Code.lnk";
        let apps = join([lnk.to_string()], []);
        assert_eq!(app_rows(&mut vec![], &apps, "vs code"), vec![lnk.to_string()]);
        // and when the search did return it, it is one row, not two
        assert_eq!(app_rows_in(&mut vec![lnk.to_string()], &apps, "code", &alice(), |_| 0), vec![lnk.to_string()]);
    }

    #[test]
    fn other_accounts_start_menus_are_not_apps_and_a_name_shows_once() {
        let mine = r"C:\Users\Alice\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\System Tools\Control Panel.lnk";
        let all = r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Control Panel.lnk";
        let bob = r"C:\Users\Bob\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\System Tools\Control Panel.lnk";
        let service = r"C:\Windows\ServiceProfiles\LocalService\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\System Tools\Control Panel.lnk";
        let mut found = vec![bob.to_string(), mine.to_string(), service.to_string(), all.to_string()];
        let rows = app_rows_in(&mut found, &[], "control", &alice(), |_| 0);
        assert_eq!(rows, vec![all.to_string()], "one Control Panel, from this account's Start");
        assert_eq!(found, vec![bob.to_string(), service.to_string()], "the others stay plain file results");
        // no Start Menu known: every one counts, still once
        assert_eq!(app_rows_in(&mut vec![bob.to_string(), service.to_string()], &[], "control", &[], |_| 0).len(), 1);
    }

    #[test]
    fn prefix_beats_word_start_beats_initials() {
        let apps = vec![App::new("Microsoft Teams", "MSTeams_8wekyb3d8bbwe!MSTeams"), App::new("Terminal", "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App")];
        let rows = app_rows(&mut vec![], &apps, "te");
        assert_eq!(rows[0], r"shell:AppsFolder\Microsoft.WindowsTerminal_8wekyb3d8bbwe!App");
        assert_eq!(rows[1], r"shell:AppsFolder\MSTeams_8wekyb3d8bbwe!MSTeams");
        assert_eq!(app_rows(&mut vec![], &store_apps(), "vsc"), vec![r"shell:AppsFolder\{6D809377-6AF0-444B-8957-A3773F02200E}\Microsoft VS Code\Code.exe".to_string()]);
    }

    #[test]
    fn apps_launched_more_often_lead_among_equal_matches() {
        let apps = vec![
            App::new("Termius", "Termius.App!App"),
            App::new("Terminal", "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App"),
            App::new("Microsoft Teams", "MSTeams_8wekyb3d8bbwe!MSTeams"),
        ];
        let used = |n: &str| match n { "terminal" => 40, "microsoft teams" => 500, _ => 0 };
        let rows = app_rows_by(&mut vec![], &apps, "te", used);
        // a word of each starts with "te": the most launched first, Teams although its name starts with "Microsoft"
        assert_eq!(rows, vec![
            r"shell:AppsFolder\MSTeams_8wekyb3d8bbwe!MSTeams".to_string(),
            r"shell:AppsFolder\Microsoft.WindowsTerminal_8wekyb3d8bbwe!App".to_string(),
            r"shell:AppsFolder\Termius.App!App".to_string(),
        ]);
        // never launched: the name starting with it first, then shorter names, as before
        assert_eq!(app_rows(&mut vec![], &apps, "te"), vec![
            r"shell:AppsFolder\Termius.App!App".to_string(),
            r"shell:AppsFolder\Microsoft.WindowsTerminal_8wekyb3d8bbwe!App".to_string(),
            r"shell:AppsFolder\MSTeams_8wekyb3d8bbwe!MSTeams".to_string(),
        ]);
    }

    #[test]
    fn launches_never_lift_a_weaker_kind_of_match() {
        let apps = vec![App::new("Google Chrome", "Chrome"), App::new("Character Map", "charmap.exe"), App::new("Snipping Tool", "Snip!App")];
        let used = |n: &str| match n { "google chrome" => 7, "snipping tool" => 900, _ => 0 };
        let row = |id: &str| format!("{ROW_PREFIX}{id}");
        // "ch": Chrome (a word starts with it, 7 launches) above Character Map (the name does, none)
        assert_eq!(app_rows_by(&mut vec![], &apps, "ch", used), vec![row("Chrome"), row("charmap.exe")]);
        // "ip" is only inside "Snipping": however often it is started it stays below a word match
        let apps = vec![App::new("Snipping Tool", "Snip!App"), App::new("IP Scanner", "ipscan.exe")];
        assert_eq!(app_rows_by(&mut vec![], &apps, "ip", used), vec![row("ipscan.exe"), row("Snip!App")]);
    }

    #[test]
    fn launches_count_under_the_name_start_uses() {
        let lnk = r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Visual Studio Code\Visual Studio Code.lnk";
        assert_eq!(usage_name(lnk, |_| None), Some("visual studio code".to_string()));
        let row = r"shell:AppsFolder\Microsoft.OutlookForWindows_8wekyb3d8bbwe!Microsoft.OutlookforWindows";
        assert_eq!(usage_name(row, |_| Some("Outlook".into())), Some("outlook".to_string()));
        assert_eq!(usage_name(r"D:\Docs\report.pdf", |_| None), None);
        assert_eq!(usage_name(r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Startup\Sync.lnk", |_| None), None);
    }

    #[test]
    fn every_word_may_match_on_its_own_and_empty_matches_nothing() {
        assert_eq!(app_rows(&mut vec![], &store_apps(), "code visual").len(), 1);
        assert!(app_rows(&mut vec![], &store_apps(), "   ").is_empty());
        assert!(app_rows(&mut vec![], &store_apps(), "zzz").is_empty());
    }

    #[test]
    fn one_letter_adds_a_bounded_number_of_rows() {
        let many: Vec<App> = (0..30).map(|i| App::new(format!("App {i}"), format!("Pkg{i}!App"))).collect();
        assert_eq!(app_rows(&mut vec![], &many, "a").len(), MAX_APP_ROWS);
    }

    #[test]
    fn ids_and_rows() {
        assert!(is_app_id("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"));
        assert!(is_app_id(r"C:\Tools\tool.EXE"));
        assert!(is_app_id("Microsoft.Windows.Explorer"));
        assert!(!is_app_id("https://support.microsoft.com"));
        assert!(!is_app_id(r"{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}\App\Readme.txt"));
        let a = App::new("Calculator", "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App");
        assert_eq!(id_of(&a.row), Some("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"));
        let l = App::shortcut(r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Visual Studio Code.lnk");
        assert_eq!(l.name, "Visual Studio Code");
        assert_eq!(id_of(&l.row), None);
        assert_eq!(id_of(r"SHELL:APPSFOLDER\X!Y"), Some("X!Y"));
        assert_eq!(id_of(r"C:\Windows\notepad.exe"), None);
        assert_eq!(id_of(ROW_PREFIX), None);
        assert_eq!(id_of("é"), None); // no panic on a short multi-byte row
    }

    #[test]
    fn scorer() {
        let s = |n: &str, q: &str| score_pre(n, &initials(n), q, q.chars().count());
        assert_eq!(s("visual studio code", "vis"), Some(0));
        assert_eq!(s("visual studio code", "cod"), Some(1));
        assert_eq!(s("visual studio code", "vsc"), Some(2));
        assert_eq!(s("calculator", "cul"), Some(3));
        assert_eq!(s("calculator", "xyz"), None);
        assert_eq!(s("calculator", ""), None);
        assert_eq!(s("v", "v"), Some(0));
    }
}
