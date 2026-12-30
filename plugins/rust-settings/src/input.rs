//! rust-settings: clicks, navigation and running commands.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

pub(super) static MAIN: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// The row under client y (device px), None above the rows or past the last one.
pub(super) fn row_at_scrolled(a: &App, y: i32) -> Option<usize> {
    let p = |v: i32| (v as f64 * (a.dpi as f64 / 96.0)) as i32;
    if y < p(ROWS_TOP - 8) {
        return None;
    }
    let rows = &a.pages.get(a.page)?.rows;
    row_at(y + p(a.scroll), p(ROWS_TOP), p(ROW_H), rows.len())
}

pub(super) fn click(x: i32, y: i32, cw: i32) -> Option<Act> {
    APP.with_borrow(|a| {
        if a.home {
            return None; // tiles open on button release, see `release_tile`
        }
        let b = home::back_rect(cw, a.dpi);
        if x >= b.left && x < b.right && y >= b.top && y < b.bottom {
            return Some(Act::Home);
        }
        if a.page == SECURITY_PAGE && security::is_home() {
            return security::card_at(cw, a.dpi, a.scroll, x, y).map(Act::SecCard);
        }
        if let Some(target) = gallery::target_at(a, x, y) {
            return target.map(Act::Wallpaper);
        }
        let rows = &a.pages.get(a.page)?.rows;
        let (index, y_in_row) = if a.page == SOUND_PAGE {
            sound_slider::row_at(y, SOUND_SCROLL.get(), a.dpi, ROWS_TOP, ROW_H, rows.len())?
        } else {
            (row_at_scrolled(a, y)?, 0)
        };
        match rows.get(index)? {
            row if gallery::is_gallery(row) => None,
            Row::Cycle(_, _, op) if listed(*op) => Some(Act::Pick(*op, index)),
            Row::Cycle(_, _, op) => Some(Act::Do(*op)),
            Row::Slider(_, src) => {
                let slider = sound_slider::layout(cw, a.dpi, col(cw, a.dpi));
                slider.hit(x, y_in_row, sound_slider::px(ROW_H, a.dpi), a.dpi).then(|| Act::Volume(slider.value_at(x), *src))
            }
            Row::Item(_, _, cmd) => Some(Act::Cmd(cmd.clone())),
            Row::Arrange(_) => Some(Act::Arr(x, y)),
            Row::Preview(_) | Row::AppearanceControls(_) | Row::WallpaperGrid(_) => None,
            Row::Toggle { key, name, on_when, default, .. } => {
                let on = is_on(sys::dword(HKEY_CURRENT_USER, key, name), *on_when, *default);
                Some(Act::Flip(key, name, if on { 1 - on_when } else { *on_when }))
            }
            Row::Wifi(n, _) => Some(Act::Wifi(n.clone())),
            Row::Menu(e) => Some(Act::Menu(e.clsid.clone(), !e.on)),
            Row::Optional(id, ..) => Some(Act::Cmd(Cmd::PickUpdate(id.clone()))),
            Row::Adapter(ad, _) => Some(Act::Adapter(ad.name.clone())),
            Row::Switch(_, _, op) => Some(Act::Do(*op)),
            Row::Info(..) | Row::Header(_) | Row::State(..) => None,
        }
    })
}

/// Ends the confirmation of a display change: `keep` saves the mode, otherwise the saved one comes back.
pub(super) unsafe fn finish_confirm(hwnd: HWND, keep: bool) {
    unsafe {
        KillTimer(hwnd, 1);
        APP.with_borrow_mut(|a| a.pending = 0);
        if !keep || !display::keep() {
            display::revert();
        }
        InvalidateRect(hwnd, null(), 0);
    }
}

/// The rows that act on a click (the others open a list, see `choose`).
pub(super) unsafe fn display_or_mute(_hwnd: HWND, op: Op) {
    match op {
        Op::WallpaperColors => {
            if let Err(e) = gallery::toggle_matching() {
                note(wallpaper_copy::save_error(&e));
            }
            unsafe { InvalidateRect(_hwnd, null(), 0) };
        }
        Op::Mute => audio::set_mute(false, !audio::muted(false).unwrap_or(false)),
        Op::MicMute => audio::set_mute(true, !audio::muted(true).unwrap_or(false)),
        Op::Primary => drop(display::make_primary()),
        Op::BarHere => {
            // the topbar reads the list once a second
            if let (Some(key), Some(on)) = (display::selected_key(), bar_here_on()) {
                let _ = winrust_common::bar_displays::set_hidden(&key, on);
            }
            bar_here_changed();
        }
        Op::Hdr => {
            if let Some(on) = display::hdr() {
                display::set_hdr(!on);
            }
        }
        Op::Bt => {
            if let Some(on) = bt::state().bt {
                bt::set_bluetooth(!on, ping);
            }
        }
        Op::Air => {
            if let Some(on) = bt::state().air {
                bt::set_airplane(!on, ping);
            }
        }
        Op::Hot => {
            if let Some(on) = hotspot::state().on {
                hotspot::set(!on, ping);
            }
        }
        Op::LiveScreen | Op::LiveVolume | Op::LiveSpeed | Op::LiveFit | Op::LivePause => live::change(op),
        Op::FwDomain | Op::FwPrivate | Op::FwPublic | Op::SmartScreen | Op::Pua | Op::EdgeSmartScreen | Op::EdgePua | Op::Cfa | Op::MemoryIntegrity => security::toggle(op),
        Op::HotName => unsafe { open_prompt(_hwnd, Prompt::HotName) },
        Op::HotPass => unsafe { open_prompt(_hwnd, Prompt::HotPass) },
        Op::Proxy => unsafe { open_prompt(_hwnd, Prompt::Proxy(false)) },
        Op::Pac => unsafe { open_prompt(_hwnd, Prompt::Proxy(true)) },
        Op::WinRustAutoUpdate => {
            if let Some(on) = winrust_autoupdate_on() {
                set_winrust_autoupdate(!on);
            }
        }
        _ => {}
    }
}

/// Asks the window (from any thread) to read the page again.
pub(super) fn ping() {
    unsafe { PostMessageW(MAIN.load(std::sync::atomic::Ordering::Relaxed) as HWND, WM_REFRESH, 0, 0) };
}

/// Shows `s` in the bottom bar and reads the page again (from any thread).
pub(super) fn note(s: String) {
    let b = Box::into_raw(Box::new(s));
    if unsafe { PostMessageW(MAIN.load(std::sync::atomic::Ordering::Relaxed) as HWND, WM_NOTE, 0, b as isize) } == 0 {
        drop(unsafe { Box::from_raw(b) });
    }
}

/// WLAN events may happen before background registration finishes. A fresh list is proof
/// only when both the SSID and the saved profile match the attempt started in this window.
fn connected_row(attempt: Option<&(String, String, bool)>, rows: &[Row]) -> bool {
    let Some((ssid, profile, _)) = attempt else { return false };
    rows.iter().any(|row| matches!(row, Row::Wifi(n, _) if n.connected && n.ssid == *ssid && n.profile.as_ref() == Some(profile)))
}

/// Reads the rows of the page on screen again (not while a list is open or something is being dragged). The rows are read
/// outside the borrow of the state: the Win32/COM calls that read them can run the window procedure (STA message pumping).
pub(super) unsafe fn refresh_page(hwnd: HWND) {
    unsafe {
        if APP.with_borrow(|a| a.home) {
            InvalidateRect(hwnd, null(), 0);
            return;
        }
        let (page, busy, empty, mut apps) = APP.with_borrow_mut(|a| (
            a.page, a.pick.is_some() || a.drag.is_some() || a.arr.is_some(),
            a.pages.get(a.page).is_some_and(|p| p.rows.is_empty()), a.apps.take(),
        ));
        let (rows, layout) = if busy {
            (None, None)
        } else {
            let rows = dynamic(page, &mut apps).or_else(|| if empty { initial_static_rows(page) } else { None });
            (rows, (page == 0).then(display::layout))
        };
        APP.with_borrow_mut(|a| {
            a.apps = apps;
            if let Some(l) = layout {
                a.layout = l;
            }
            if let Some(rows) = rows {
                if page == NET_PAGE && connected_row(a.connecting.as_ref(), &rows) {
                    a.connecting = None;
                    a.msg = None;
                    KillTimer(hwnd, 3);
                }
                if let Some(p) = a.pages.get_mut(page) {
                    if page == SECURITY_PAGE {
                        p.title = security::page_title();
                    }
                    p.rows = rows;
                }
                a.hover = a.hover.filter(|&i| a.pages.get(a.page).is_some_and(|p| i < p.rows.len()));
            }
        });
        clamp_scroll(hwnd, 0);
        InvalidateRect(hwnd, null(), 0);
    }
}

/// Opens page `i` (the pages that change by themselves are read fresh).
pub(super) unsafe fn goto(hwnd: HWND, i: usize) {
    gallery::leave();
    unsafe {
        close_prompt(hwnd);
        let search = GetDlgItem(hwnd, APP_SEARCH);
        if !search.is_null() {
            SetFocus(hwnd);
            DestroyWindow(search);
        }
        APP.with_borrow_mut(|a| {
            (a.pick, a.armed, a.focus) = (None, None, None);
            (a.page, a.scroll, a.hover, a.home) = (i, 0, None, false);
            a.app_query.clear();
            if i == APPS_PAGE {
                a.apps = None; // read the programs again
            }
            if i == SECURITY_PAGE {
                security::close_view();
                security::forget();
            }
        });
        match i {
            APPS_PAGE => open_app_search(hwnd),
            NET_PAGE => {
                static WATCH: std::sync::Once = std::sync::Once::new();
                WATCH.call_once(|| wifi::watch(hwnd));
                wifi::scan();
                hotspot::refresh(ping);
            }
            BT_PAGE => bt::refresh(ping),
            2 => {
                if ext::TEMP_BYTES.load(std::sync::atomic::Ordering::Relaxed) == u64::MAX {
                    ext::measure_temp(ping);
                }
                ext::measure_bin(ping);
            }
            _ => {}
        }
        home::FX.with_borrow_mut(|f| f.enter());
        refresh_page(hwnd);
    }
}

/// Opens the page represented by tile `i`.
pub(super) unsafe fn open_tile(hwnd: HWND, i: usize) {
    unsafe {
        goto(hwnd, i);
    }
}

/// The button came up: the tile it went down on opens, unless the pointer left it.
pub(super) unsafe fn release_tile(hwnd: HWND, lp: LPARAM) {
    unsafe {
        let Some(i) = home::FX.with_borrow_mut(|f| {
            let i = f.pressed;
            f.release();
            i
        }) else { return };
        let mut rc: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut rc);
        if tile_under(rc.right, rc.bottom, (lp & 0xFFFF) as i16 as i32, (lp >> 16) as i16 as i32) == Some(i) {
            open_tile(hwnd, i);
        }
        InvalidateRect(hwnd, null(), 0);
    }
}

pub(super) fn tile_under(cw: i32, ch: i32, x: i32, y: i32) -> Option<usize> {
    APP.with_borrow(|a| if a.home { home::tile_at(a.pages.len(), cw, ch, a.dpi, a.scroll, x, y) } else { None })
}

/// Returns to the overview (or to Security from one of its subpages).
pub(super) unsafe fn go_home(hwnd: HWND) {
    gallery::leave();
    unsafe {
        if APP.with_borrow(|a| !a.home && a.page == SECURITY_PAGE) && !security::is_home() {
            security::close_view();
            APP.with_borrow_mut(|a| { (a.scroll, a.hover, a.armed) = (0, None, None); });
            refresh_page(hwnd);
            InvalidateRect(hwnd, null(), 0);
            return;
        }
        close_prompt(hwnd);
        let search = GetDlgItem(hwnd, APP_SEARCH);
        if !search.is_null() {
            SetFocus(hwnd);
            DestroyWindow(search);
        }
        let mut rc: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut rc);
        APP.with_borrow_mut(|a| {
            (a.pick, a.armed) = (None, None);
            (a.hover, a.home) = (None, true);
            a.scroll = home::reveal_tile(a.pages.len(), rc.right, rc.bottom, a.dpi, 0, a.page);
            a.focus = Some(a.page);
            a.app_query.clear();
        });
        home::FX.with_borrow_mut(|f| f.enter());
        InvalidateRect(hwnd, null(), 0);
    }
}

pub(super) fn once_more(label: &str) -> bool {
    APP.with_borrow_mut(|a| {
        let again = a.armed.as_deref() == Some(label);
        a.armed = if again { None } else { Some(label.to_string()) };
        again
    })
}

/// What a click on an `Item` row does.
pub(super) unsafe fn run_cmd(hwnd: HWND, label: &str, cmd: Cmd) {
    unsafe {
        let say = |m: String| {
            APP.with_borrow_mut(|a| a.msg = Some(m));
            SetTimer(hwnd, MSG_TIMER, MSG_MS, None);
        };
        let choose_folder = || match sys::pick_folder(hwnd) {
            Ok(choice) => choice,
            Err(error) => { say(format!("{}: {error}", t!("Выбор папки", "Folder selection", ja: "フォルダーの選択", pt: "Seleção de pasta", zh: "选择文件夹", cs: "Výběr složky", es: "Selección de carpeta", de: "Ordnerauswahl", fr: "Sélection du dossier", tr: "Klasör seçimi", tw: "選擇資料夾", ko: "폴더 선택", uk: "Вибір папки", ar: "اختيار المجلد", pl: "Wybór folderu"))); None }
        };
        match cmd {
            // destructive ones need a second click on the same row
            Cmd::Uninstall(c, _) => {
                if once_more(label) {
                    say(if ext::uninstall(&c) { tf!("Запущено удаление «{}»", "Uninstalling \"{}\"", ja: "「{}」をアンインストールしています", pt: "Desinstalando \"{}\"", zh: "正在卸载“{}”", es: "Desinstalando «{}»", de: "„{}“ wird deinstalliert", fr: "Désinstallation de « {} »", tr: "\"{}\" kaldırılıyor", tw: "正在解除安裝「{}」", ar: "جارٍ إلغاء تثبيت \"{}\"", uk: "Запущено видалення «{}»", pl: "Odinstalowywanie „{}”", label) } else { tf!("Не удалось запустить удаление «{}»", "Could not start uninstalling \"{}\"", ja: "「{}」のアンインストールを開始できませんでした", pt: "Não foi possível iniciar a desinstalação de \"{}\"", zh: "无法开始卸载“{}”", es: "No se pudo iniciar la desinstalación de «{}»", de: "Deinstallation von „{}“ konnte nicht gestartet werden", fr: "Impossible de démarrer la désinstallation de « {} »", tr: "\"{}\" kaldırma işlemi başlatılamadı", tw: "無法開始解除安裝「{}」", ar: "تعذر بدء إلغاء تثبيت \"{}\"", uk: "Не вдалося запустити видалення «{}»", pl: "Nie udało się rozpocząć odinstalowywania „{}”", label) });
                }
            }
            Cmd::Restore(path) => {
                if once_more(label) {
                    security::restore(path);
                }
            }
            Cmd::RemoveExclusion(path) => {
                if once_more(label) {
                    security::remove_exclusion(path);
                }
            }
            // never removes: a second click used to unpair the headset someone was trying to connect (#768)
            Cmd::BtDevice(id) => {
                if bt::state().paired.iter().any(|d| d.id == id && d.connected) {
                    bt::disconnect(id, label.to_string(), ping);
                } else {
                    bt::connect(id, label.to_string(), ping);
                }
            }
            c => {
                APP.with_borrow_mut(|a| a.armed = None);
                match c {
                    Cmd::AdapterStatus(guid, up) => {
                        if !net::status::open(hwnd, &guid, up) {
                            say(t!("Не удалось открыть состояние адаптера", "Could not open adapter status", ar: "تعذّر فتح حالة المحوّل", ja: "アダプターの状態を開けませんでした", pt: "Não foi possível abrir o status do adaptador", zh: "无法打开适配器状态", cs: "Nepodařilo se otevřít stav adaptéru", es: "No se pudo abrir el estado del adaptador", de: "Adapterstatus konnte nicht geöffnet werden", fr: "Impossible d’ouvrir l’état de la carte", tr: "Bağdaştırıcı durumu açılamadı", tw: "無法開啟介面卡狀態", ko: "어댑터 상태를 열 수 없습니다", uk: "Не вдалося відкрити стан адаптера", pl: "Nie udało się otworzyć stanu karty").into());
                        }
                    }
                    Cmd::Vpn(v) => {
                        let name = v.name.clone();
                        if v.on {
                            std::thread::spawn(move || {
                                ext::hang_up(&name);
                                note(tf!("VPN «{}» отключён", "VPN \"{}\" disconnected", ja: "VPN「{}」を切断しました", pt: "VPN \"{}\" desconectada", zh: "VPN“{}”已断开", es: "VPN «{}» desconectada", de: "VPN „{}“ getrennt", fr: "VPN « {} » déconnecté", tr: "VPN \"{}\" bağlantısı kesildi", tw: "VPN「{}」已中斷連線", ar: "انقطع اتصال VPN \"{}\"", uk: "VPN «{}» відключено", pl: "Rozłączono VPN „{}”", name));
                            });
                        } else {
                            say(tf!("Подключение к «{}»…", "Connecting to \"{}\"…", ja: "「{}」に接続中…", pt: "Conectando a \"{}\"…", zh: "正在连接“{}”…", es: "Conectando a «{}»…", de: "Verbindung mit „{}“ wird hergestellt …", fr: "Connexion à « {} »…", tr: "\"{}\" ağına bağlanılıyor…", tw: "正在連線至「{}”…", ar: "جارٍ الاتصال بـ\"{}\"…", uk: "Підключення до «{}»…", pl: "Łączenie z „{}”…", name));
                            std::thread::spawn(move || note(ext::dial(&name, v.pbk.as_deref()).map_or_else(|e| e, |_| tf!("VPN «{}» подключён", "VPN \"{}\" connected", ja: "VPN「{}」に接続しました", pt: "VPN \"{}\" conectada", zh: "VPN“{}”已连接", es: "VPN «{}» conectada", de: "VPN „{}“ verbunden", fr: "VPN « {} » connecté", tr: "VPN \"{}\" bağlandı", tw: "VPN「{}」已連線", ar: "اتصل VPN \"{}\"", uk: "VPN «{}» підключено", pl: "Połączono VPN „{}”", name))));
                        }
                    }
                    Cmd::CleanTemp => {
                        say(t!("Очистка…", "Cleaning…", ja: "クリーンアップ中…", pt: "Limpando…", zh: "正在清理…", es: "Limpiando…", de: "Bereinigung läuft …", fr: "Nettoyage…", tr: "Temizleniyor…", tw: "正在清理…", ar: "جارٍ التنظيف…", uk: "Очищення…", pl: "Czyszczenie…").into());
                        ext::clean_temp(note);
                    }
        Cmd::UiFont => {
            let cur = winrust_common::style::ui_face();
            if let Some(name) = pick_ui_font(hwnd, cur) {
                match winrust_common::style::set_custom_ui_font(&name) {
                    Ok(()) => {
                        sync_ui_font_row(hwnd);
                        say(tf!("Шрифт изменён: {}", "UI font changed: {}", tw: "介面字型已變更：{}", ar: "تغيّر خط واجهة المستخدم: {}", uk: "Шрифт змінено: {}", pl: "Zmieniono czcionkę interfejsu: {}", name));
                    }
                    Err(e) => say(e),
                }
            }
        }
        Cmd::ResetUiFont => {
            match winrust_common::style::set_custom_ui_font("") {
                Ok(()) => {
                    sync_ui_font_row(hwnd);
                    say(t!("Шрифт интерфейса сброшен", "UI font reset to default", tw: "介面字型已重設為預設值", ar: "أُعيد خط واجهة المستخدم إلى الافتراضي", uk: "Шрифт інтерфейсу скинуто", pl: "Przywrócono domyślną czcionkę interfejsu").into());
                }
                Err(e) => say(e),
            }
        }
        Cmd::Wallpaper => {
                        if sys::pick_wallpaper(hwnd).is_ok() {
                            winrust_common::live_wallpaper::off();
                            say(t!("Обои изменены", "Wallpaper changed", ja: "壁紙を変更しました", pt: "Plano de fundo alterado", es: "Fondo de pantalla cambiado", de: "Hintergrundbild geändert", fr: "Fond d’écran modifié", tr: "Duvar kâğıdı değiştirildi", tw: "桌布已變更", uk: "Шпалери змінено", ar: "تغيّرت الخلفية", pl: "Zmieniono tapetę").into());
                        }
                    }
                    Cmd::ToggleBuiltinWallpapers => {
                        gallery::toggle();
                        gallery::refresh_rows();
                        refresh_page(hwnd);
                    }
                    Cmd::PreviewBuiltinWallpaper(index) => {
                        gallery::select(index);
                        // The fixed grid and Apply slot keep their positions.
                        InvalidateRect(hwnd, null(), 0);
                    }
                    Cmd::ApplyBuiltinWallpaper => {
                        match gallery::apply_selected() {
                            Ok(gallery::ApplyOutcome::Confirmed) => {
                                winrust_common::live_wallpaper::off();
                                say(t!("Обои изменены", "Wallpaper changed", uk: "Шпалери змінено", ar: "تغيّرت الخلفية", pl: "Zmieniono tapetę").into());
                            }
                            Ok(gallery::ApplyOutcome::Unverified) => say(t!(
                                "Не удалось подтвердить смену обоев в Windows. Живые обои оставлены без изменений.",
                                "Windows did not confirm the wallpaper change. Live wallpaper was left unchanged."
                            ).into()),
                            Err(e) => say(tf!("Не удалось применить обои: {e}", "Could not apply wallpaper: {e}")),
                        }
                        gallery::refresh_rows();
                        refresh_page(hwnd);
                    }
                    Cmd::Video(v) => {
                        if let Err(e) = live::play(Some(&v.path)) {
                            say(e);
                        }
                    }
                    Cmd::AddVideo => {
                        if let Some(file) = sys::pick_file(hwnd, live::FILTER) {
                            match live::add(std::path::Path::new(&file)) {
                                Ok(()) => {
                                    APP.with_borrow_mut(|a| a.pages[PERSONAL_PAGE].rows.clear()); // reload this gallery only
                                    refresh_page(hwnd);
                                }
                                Err(e) => say(e),
                            }
                        }
                    }
                    Cmd::Engine => live::open_engine(),
                    Cmd::LiveOff => {
                        if let Err(e) = live::play(None) {
                            say(e);
                        }
                    }
                    Cmd::Defender(args) => security::defender(args.iter().map(|a| a.to_string()).collect()),
                    Cmd::ScanFolder => {
                        if let Some(folder) = choose_folder() {
                            security::defender(["-Scan", "-ScanType", "3", "-File"].iter().map(|a| a.to_string()).chain([folder]).collect());
                        }
                    }
                    Cmd::DefenderUri(uri) => security::open_uri(hwnd, uri),
                    Cmd::SecToggle(kind) => security::toggle_defender(hwnd, kind),
                    Cmd::AddExclusion => {
                        if let Some(folder) = choose_folder() {
                            security::add_exclusion(folder);
                        }
                    }
                    Cmd::DefaultApps(app, _) => default_apps::open(hwnd, &app),
                    Cmd::OpenShortcuts(tool) => {
                        if !winrust_common::shortcuts::open_tool(tool) {
                            if winrust_common::shortcuts::open_file_in_notepad() {
                                say(t!("rust-shortcuts не установлен — файл shortcuts.txt открыт в Блокноте.", "rust-shortcuts is not installed — opened shortcuts.txt in Notepad.", ja: "rust-shortcuts が未導入のため、shortcuts.txt をメモ帳で開きました。", pt: "rust-shortcuts não está instalado — shortcuts.txt aberto no Bloco de Notas.", zh: "未安装 rust-shortcuts，已用记事本打开 shortcuts.txt。", tw: "尚未安裝 rust-shortcuts，已用記事本開啟 shortcuts.txt。", ar: "rust-shortcuts غير مثبت — فُتح shortcuts.txt في المفكرة.", uk: "rust-shortcuts не встановлено — файл shortcuts.txt відкрито в Блокноті.", pl: "rust-shortcuts nie jest zainstalowany — otwarto shortcuts.txt w Notatniku.").into());
                            } else {
                                say(t!("Установите rust-shortcuts через установщик ElevenRust.", "Install rust-shortcuts from the ElevenRust setup.", ja: "ElevenRust セットアップから rust-shortcuts をインストールしてください。", pt: "Instale o rust-shortcuts pelo instalador da ElevenRust.", zh: "请先通过 ElevenRust 安装程序安装 rust-shortcuts。", tw: "請透過 ElevenRust 安裝程式安裝 rust-shortcuts。").into());
                            }
                        }
                    }
                    Cmd::EmptyBin => {
                        if ext::empty_bin(hwnd) {
                            say(t!("Корзина очищена", "Recycle Bin emptied", ja: "ごみ箱を空にしました", pt: "Lixeira esvaziada", zh: "回收站已清空", es: "Papelera de reciclaje vaciada", de: "Papierkorb geleert", fr: "Corbeille vidée", tr: "Geri Dönüşüm Kutusu boşaltıldı", tw: "資源回收筒已清空", ar: "أُفرغت سلة المحذوفات", uk: "Кошик очищено", pl: "Opróżniono Kosz").into());
                        }
                    }
                    Cmd::BtPair(id) => {
                        say(t!("Сопряжение…", "Pairing…", ja: "ペアリング中…", pt: "Pareando…", zh: "正在配对…", es: "Emparejando…", de: "Koppeln …", fr: "Association…", tr: "Eşleştiriliyor…", tw: "正在配對…", ar: "جارٍ الاقتران…", uk: "Сполучення…", pl: "Parowanie…").into());
                        bt::pair(id, ping);
                    }
                    Cmd::BtScan => {
                        bt::scan(ping);
                        ping();
                    }
                    Cmd::BtFiles(arg) => {
                        if std::process::Command::new("fsquirt.exe").arg(arg).spawn().is_err() {
                            say(t!("Мастер передачи файлов Bluetooth (fsquirt.exe) не найден", "The Bluetooth file transfer wizard (fsquirt.exe) was not found", ja: "Bluetooth ファイル転送ウィザード (fsquirt.exe) が見つかりません", pt: "O assistente de transferência de arquivos Bluetooth (fsquirt.exe) não foi encontrado", zh: "找不到蓝牙文件传输向导（fsquirt.exe）", es: "No se encontró el asistente de transferencia de archivos Bluetooth (fsquirt.exe)", de: "Der Bluetooth-Dateiübertragungs-Assistent (fsquirt.exe) wurde nicht gefunden", fr: "L’assistant de transfert de fichiers Bluetooth (fsquirt.exe) est introuvable", tr: "Bluetooth dosya aktarım sihirbazı (fsquirt.exe) bulunamadı", tw: "找不到藍牙檔案傳輸精靈（fsquirt.exe）", ar: "لم يتم العثور على معالج نقل ملفات Bluetooth (fsquirt.exe)", uk: "Майстер передавання файлів Bluetooth (fsquirt.exe) не знайдено", pl: "Nie znaleziono kreatora transferu plików Bluetooth (fsquirt.exe)").into());
                        }
                    }
                    Cmd::WinRustUpdate => run_winrust(""),
                    Cmd::Check => {
                        wu::check(ping);
                        ping();
                    }
                    Cmd::AppsSort => {
                        BY_DATE.fetch_xor(true, std::sync::atomic::Ordering::Relaxed);
                        ping();
                    }
                    Cmd::Install | Cmd::InstallPicked => {
                        wu::install(matches!(c, Cmd::InstallPicked), ping);
                        ping();
                    }
                    Cmd::PickUpdate(id) => wu::pick(&id),
                    Cmd::Uninstall(..) | Cmd::BtDevice(_) | Cmd::Restore(_) | Cmd::RemoveExclusion(_) => {}
                }
            }
        }
        refresh_page(hwnd);
    }
}

/// Updates cached fonts and the `UI font…` row label without rebuilding all pages.
pub(super) unsafe fn sync_ui_font_row(hwnd: HWND) {
    refresh_fonts();
    let face = winrust_common::style::ui_face().to_string();
    APP.with_borrow_mut(|a| {
        for p in &mut a.pages {
            for r in &mut p.rows {
                if let Row::Item(_, val, Cmd::UiFont) = r {
                    *val = face.clone();
                }
            }
        }
    });
    unsafe { InvalidateRect(hwnd, null(), 0) };
}
/// Whether a wheel or touch input changed the logical scroll offset. At a bound (or on a short
/// page) there is no new frame to paint unless clearing hover changed the UI.
pub(super) fn update_scroll(scroll: &mut i32, by: i32, max: i32) -> bool {
    let next = scroll.saturating_add(by).clamp(0, max.max(0));
    let changed = next != *scroll;
    *scroll = next;
    changed
}

pub(super) unsafe fn clamp_scroll(hwnd: HWND, by: i32) -> bool {
    unsafe {
        let mut rc: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut rc);
        APP.with_borrow_mut(|a| {
            let max = if a.home {
                home::home_max_scroll(a.pages.len(), rc.right, rc.bottom, a.dpi.max(1))
            } else if a.page == SECURITY_PAGE && security::is_home() {
                security::home_max_scroll(rc.right, rc.bottom, a.dpi.max(1))
            } else {
                max_scroll(a.pages.get(a.page).map_or(0, |p| p.rows.len()), rc.bottom * 96 / a.dpi.max(1))
            };
            update_scroll(&mut a.scroll, by, max)
        })
    }
}

/// Opens Windows' native font picker pre-seeded with `current` and returns the selected family name.
unsafe fn pick_ui_font(hwnd: HWND, current: &str) -> Option<String> {
    use windows_sys::Win32::{
        Graphics::Gdi::LOGFONTW,
        UI::Controls::Dialogs::{CF_INITTOLOGFONTSTRUCT, CF_SCREENFONTS, CHOOSEFONTW, ChooseFontW},
    };
    unsafe {
        let mut lf: LOGFONTW = std::mem::zeroed();
        lf.lfHeight = -16;
        lf.lfWeight = 400;
        for (dst, src) in lf.lfFaceName.iter_mut().zip(current.encode_utf16()) {
            *dst = src;
        }
        let mut cf: CHOOSEFONTW = std::mem::zeroed();
        cf.lStructSize = std::mem::size_of::<CHOOSEFONTW>() as u32;
        cf.hwndOwner = hwnd;
        cf.lpLogFont = &mut lf;
        cf.Flags = CF_SCREENFONTS | CF_INITTOLOGFONTSTRUCT;
        if ChooseFontW(&mut cf) == 0 {
            return None;
        }
        let end = lf.lfFaceName.iter().position(|&c| c == 0).unwrap_or(lf.lfFaceName.len());
        let name = String::from_utf16_lossy(&lf.lfFaceName[..end]).trim().to_string();
        (!name.is_empty()).then_some(name)
    }
}

#[cfg(test)]
mod scroll_bounds_tests {
    use super::update_scroll;

    #[test]
    fn only_visible_movement_needs_a_repaint() {
        let mut at = 0;
        assert!(!update_scroll(&mut at, -120, 80));
        assert!(update_scroll(&mut at, 120, 80));
        assert_eq!(at, 80);
        assert!(!update_scroll(&mut at, i32::MAX, 80));
        assert!(!update_scroll(&mut at, 0, 80));
        assert!(update_scroll(&mut at, 0, 0)); // viewport was enlarged
        assert!(!update_scroll(&mut at, 120, 0));
    }
}


#[cfg(test)]
mod network_result_tests {
    use super::*;
    #[test]
    fn a_late_watch_uses_only_the_confirmed_matching_profile() {
        let attempt = ("Guest".into(), "Guest 2".into(), false);
        let row = |connected, ssid: &str, profile: Option<&str>| Row::Wifi(wifi::Net {
            ssid: ssid.into(), raw: ssid.as_bytes().into(), quality: 50, connected,
            profile: profile.map(Into::into), sec: None, eap: None, iface: unsafe { std::mem::zeroed() },
        }, String::new());
        assert!(!connected_row(Some(&attempt), &[row(true, "Guest", None), row(false, "Guest", Some("Guest 2")), row(true, "Guest", Some("Guest 1")), row(true, "Other", Some("Guest 2"))]));
        assert!(connected_row(Some(&attempt), &[row(true, "Guest", Some("Guest 2"))]));
    }
}
