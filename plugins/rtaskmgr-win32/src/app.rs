//! Окно приложения: состояние интерфейса, раскладка, события, меню и действия.
use crate::{data::*, draw::*, model::*, startup, store, sys, typeahead, ui::*};
use native_windows_gui as nwg;
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use winapi::shared::windef::{HMENU, HWND};
use winapi::um::winuser::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Btn {
    RunTask,
    EndTask,
    Efficiency,
    More,
    SvcStart,
    SvcStop,
    StartEnable,
    StartDisable,
    RuleDelete,
    BoostOn,
    BoostOff,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit {
    None,
    NavToggle,
    Nav(usize),
    Button(Btn),
    Header(usize),
    /// Граница колонки i (между i-1 и i) — тянется мышью.
    ColResize(usize),
    /// Кнопки окна «Запустить новую задачу».
    RunOk,
    RunCancel,
    RunBrowse,
    RunPanel,
    Row(usize),
    Chevron(usize),
    VBar,
    HBar,
    PerfItem(usize),
    Setting(usize),
}

#[derive(Clone)]
pub struct Lay {
    pub client: R,
    pub nav: R,
    pub nav_toggle: R,
    pub nav_items: Vec<R>,
    pub band: R,
    pub title: R,
    pub search: R,
    pub buttons: Vec<(R, Btn, &'static str, char)>,
    pub body: R,
    pub header: R,
    pub rows_area: R,
    pub col_x: Vec<i32>,
    pub vbar: R,
    pub hbar: Option<TableHScroll>,
    pub perf_list: R,
    pub perf_items: Vec<R>,
    pub perf_main: R,
    pub perf_content_h: f64,
    pub perf_last_bottom: i32,
    pub setting_cards: Vec<(R, SettingId)>,
    /// Окно «Запустить новую задачу»: панель, поле ввода (настоящий контрол поверх), кнопки.
    pub run_panel: R,
    pub run_label: R,
    pub run_input: R,
    pub run_ok: R,
    pub run_cancel: R,
    pub run_browse: R,
}

pub struct Ui {
    pub page: Page,
    pub nav_open: bool,
    pub th: Theme,
    pub theme_mode: u8,
    pub rows: Vec<Row>,
    pub sel: Option<String>,
    /// Row order held while the pointer is over the list or a row is selected (see `keep_order`).
    pub hold: Option<Vec<String>>,
    pub hover_list: bool,
    pub expanded: HashSet<String>,
    pub sorts: HashMap<Page, (usize, bool)>,
    pub search: String,
    pub hit: Hit,
    pub mouse: (i32, i32),
    pub scroll: f64,
    pub table_x: i32,
    pub table_drag: Option<i32>, // where the pointer grabbed the thumb, measured from its left edge
    pub drag: Option<(i32, f64)>,
    pub perf_sel: PerfKind,
    pub toast: Option<(String, Instant)>,
    pub tip: Option<(String, (i32, i32))>,
    pub lay: Option<Lay>,
    pub last_click: Option<(Instant, String)>,
    /// Перетаскивание границы колонки: (граница i, x нажатия, ширина колонки i-1 в начале).
    pub col_drag: Option<(usize, i32, f64)>,
    /// Открыто ли окно «Запустить новую задачу» (текст живёт в настоящем поле ввода).
    pub run: bool,
}

impl Ui {
    pub fn sort_of(&self, p: Page) -> (usize, bool) {
        self.sorts.get(&p).copied().unwrap_or_else(|| default_sort(p))
    }
    pub fn page_has_search(&self) -> bool {
        matches!(self.page, Page::Processes | Page::Users | Page::Details | Page::Services | Page::Startup | Page::History | Page::Rules)
    }
    pub fn has_table(&self) -> bool {
        self.page_has_search() || self.page == Page::Boost
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    StoragePreview,
    RunTask,
    EndTask,
    EndTree,
    Efficiency,
    Suspend(bool),
    Prio(u32),
    Affinity(bool),
    OpenDir,
    CopyCmd,
    RuleLower,
    RuleNotify,
    RulePriority(u32),
    RuleToggle,
    RuleDelete,
    SvcStart,
    SvcStop,
    StartEnable,
    StartDisable,
    BoostOn,
    BoostOff,
    Export,
    SetTheme(u8),
    ToggleTray,
    ToggleAutostart,
    ToggleEtw,
    ToggleGpuTemp,
    ShowWindow,
    RelaunchAdmin,
    Exit,
    Toggle,
    Go(Page),
    /// Страница «Производительность», ЦП: вид графика (0 общий, 1 логические процессоры, 2 узлы NUMA).
    CpuGraph(u8),
    ToggleKernelTimes,
    ToggleSummary,
    RefreshNow,
    SetSpeed(u8),
    CopyPerf,
}

/// `Ui::last_click` key of a click on the Performance graph (double-click there toggles the graph summary view).
const PERF_GRAPH: &str = "\0perf-graph";

pub enum MI {
    Item(&'static str, Act),
    Check(&'static str, Act, bool),
    /// Переключатель из набора: помечается точкой, а не галочкой («Изменить график на»).
    Radio(&'static str, Act, bool),
    /// Недоступный (серый) пункт, как «Узлы NUMA».
    Dim(&'static str),
    Sep,
    Sub(&'static str, Vec<MI>),
}

pub struct App {
    pub win: nwg::Window,
    pub search: nwg::TextInput,
    /// Поле ввода окна «Запустить новую задачу»: настоящий контрол, виден только пока окно открыто.
    pub run_input: nwg::TextInput,
    #[allow(dead_code, deprecated)] // owned only to stay alive: dropping it stops the 1 s refresh
    pub timer: nwg::Timer,
    pub tray: nwg::TrayNotification,
    #[allow(dead_code)] // the tray and the window keep using these handles: they must outlive them
    pub tray_icon: nwg::Icon,
    #[allow(dead_code)]
    pub icon_big: nwg::Icon,
    pub data: RefCell<Data>,
    pub ui: RefCell<Ui>,
    pub fonts: Fonts,
    pub scale: f64,
    pub edit_brush: Cell<isize>,
    pub search_rect: Cell<R>,
    pub theme_refresh_pending: Cell<bool>,
    pub run_rect: Cell<R>,
    pub last_tick: Cell<Instant>,
}

fn layout_log_path() -> Option<&'static std::ffi::OsString> {
    static P: std::sync::OnceLock<Option<std::ffi::OsString>> = std::sync::OnceLock::new();
    // only for autotests, and never elevated: the variable names a file to overwrite
    P.get_or_init(|| std::env::var_os("RTASKMGR_LAYOUT_LOG").filter(|_| !sys::is_admin())).as_ref()
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// Ширина колонки: заданная перетаскиванием границы или по умолчанию (0 — «всё оставшееся место»).
pub fn col_width(cfg: &store::Settings, page: Page, i: usize, default: f64) -> f64 {
    if default == 0.0 {
        return 0.0; // гибкая колонка всегда занимает остаток — её ширину не запоминаем
    }
    cfg.colw.get(&(page as usize)).and_then(|v| v.get(i)).copied().filter(|w| *w > 0.0).map_or(default, |w| w.clamp(COL_MIN, COL_MAX))
}

fn page_buttons(p: Page) -> Vec<(Btn, &'static str, char)> {
    match p {
        Page::Processes => vec![(Btn::RunTask, t!("Запустить новую задачу", "Run new task", ja: "新しいタスクの実行", pt: "Executar nova tarefa", zh: "运行新任务", es: "Ejecutar nueva tarea", de: "Neuen Task ausführen", fr: "Exécuter une nouvelle tâche", tr: "Yeni görev çalıştır", tw: "執行新工作", ar: "تشغيل مهمة جديدة", uk: "Запустити нове завдання", pl: "Uruchom nowe zadanie"), '\u{E710}'), (Btn::EndTask, t!("Снять задачу", "End task", ja: "タスクの終了", pt: "Finalizar tarefa", zh: "结束任务", es: "Finalizar tarea", de: "Task beenden", fr: "Terminer la tâche", tr: "Görevi sonlandır", tw: "結束工作", ar: "إنهاء المهمة", uk: "Зняти завдання", pl: "Zakończ zadanie"), '\u{E711}'), (Btn::Efficiency, t!("Режим эффективности", "Efficiency mode", ja: "効率モード", pt: "Modo de eficiência", zh: "能效模式", es: "Modo de eficiencia", de: "Effizienzmodus", fr: "Mode d’efficacité", tr: "Verimlilik modu", tw: "效率模式", ar: "وضع الكفاءة", uk: "Режим ефективності", pl: "Tryb wydajności"), '\u{E945}'), (Btn::More, "", '\u{E712}')],
        Page::Users => vec![(Btn::EndTask, t!("Снять задачу", "End task", ja: "タスクの終了", pt: "Finalizar tarefa", zh: "结束任务", es: "Finalizar tarea", de: "Task beenden", fr: "Terminer la tâche", tr: "Görevi sonlandır", tw: "結束工作", ar: "إنهاء المهمة", uk: "Зняти завдання", pl: "Zakończ zadanie"), '\u{E711}'), (Btn::More, "", '\u{E712}')],
        Page::Details => vec![(Btn::RunTask, t!("Запустить новую задачу", "Run new task", ja: "新しいタスクの実行", pt: "Executar nova tarefa", zh: "运行新任务", es: "Ejecutar nueva tarea", de: "Neuen Task ausführen", fr: "Exécuter une nouvelle tâche", tr: "Yeni görev çalıştır", tw: "執行新工作", ar: "تشغيل مهمة جديدة", uk: "Запустити нове завдання", pl: "Uruchom nowe zadanie"), '\u{E710}'), (Btn::EndTask, t!("Снять задачу", "End task", ja: "タスクの終了", pt: "Finalizar tarefa", zh: "结束任务", es: "Finalizar tarea", de: "Task beenden", fr: "Terminer la tâche", tr: "Görevi sonlandır", tw: "結束工作", ar: "إنهاء المهمة", uk: "Зняти завдання", pl: "Zakończ zadanie"), '\u{E711}'), (Btn::More, "", '\u{E712}')],
        Page::Services => vec![(Btn::SvcStart, t!("Запустить", "Start", ja: "開始", pt: "Iniciar", zh: "启动", es: "Iniciar", de: "Starten", fr: "Démarrer", tr: "Başlat", tw: "啟動", ar: "ابدأ", uk: "Запустити", pl: "Uruchom"), '\u{E768}'), (Btn::SvcStop, t!("Остановить", "Stop", ja: "停止", pt: "Parar", zh: "停止", es: "Detener", de: "Beenden", fr: "Arrêter", tr: "Durdur", tw: "停止", ar: "إيقاف", uk: "Зупинити", pl: "Zatrzymaj"), '\u{E71A}'), (Btn::More, "", '\u{E712}')],
        Page::Startup => vec![(Btn::StartEnable, t!("Включить", "Enable", ja: "有効にする", pt: "Ativar", zh: "启用", es: "Habilitar", de: "Aktivieren", fr: "Activer", tr: "Etkinleştir", tw: "啟用", ar: "تمكين", uk: "Увімкнути", pl: "Włącz"), '\u{E73E}'), (Btn::StartDisable, t!("Отключить", "Disable", ja: "無効にする", pt: "Desativar", zh: "禁用", es: "Deshabilitar", de: "Deaktivieren", fr: "Désactiver", tr: "Devre dışı bırak", tw: "停用", ar: "تعطيل", uk: "Вимкнути", pl: "Wyłącz"), '\u{E711}'), (Btn::More, "", '\u{E712}')],
        Page::Rules => vec![(Btn::RuleDelete, t!("Удалить правило", "Delete rule", ja: "ルールを削除", pt: "Excluir regra", zh: "删除规则", es: "Eliminar regla", de: "Regel löschen", fr: "Supprimer la règle", tr: "Kuralı sil", tw: "刪除規則", ar: "حذف القاعدة", uk: "Видалити правило", pl: "Usuń regułę"), '\u{E74D}'), (Btn::More, "", '\u{E712}')],
        Page::History => vec![(Btn::More, "", '\u{E712}')],
        Page::Boost => vec![(Btn::BoostOn, t!("Включить", "Enable", ja: "有効にする", pt: "Ativar", zh: "启用", es: "Habilitar", de: "Aktivieren", fr: "Activer", tr: "Etkinleştir", tw: "啟用", ar: "تمكين", uk: "Увімкнути", pl: "Włącz"), '\u{E73E}'), (Btn::BoostOff, t!("Выключить", "Disable", ja: "無効にする", pt: "Desativar", zh: "禁用", es: "Deshabilitar", de: "Deaktivieren", fr: "Désactiver", tr: "Devre dışı bırak", tw: "停用", ar: "تعطيل", uk: "Вимкнути", pl: "Wyłącz"), '\u{E711}')],
        _ => vec![],
    }
}

struct Header {
    band: R,
    title: R,
    search: R,
    actions: Vec<R>,
}

// Allocate the title, search and actions from the same space. Keep full localized
// labels where possible; each additional row pushes the body below its hit targets.
fn header_layout(left: i32, right: i32, scale: f64, title_text: i32, has_search: bool, labels: &[i32]) -> Header {
    let px = |v: f64| (v * scale).round() as i32;
    let available = (right - left).max(0);
    let start = left + px(16.0).min(available / 8);
    let end = right - px(12.0).min(available / 8);
    let inner = (end - start).max(0);
    let gap = px(8.0);
    let height = px(32.0);
    let top = px(10.0);
    let step = height + gap;
    let title_w = (title_text + px(4.0)).min(inner);
    let search_min = px(160.0).min(inner);
    let widths: Vec<_> = labels.iter().map(|&w| (if w == 0 { px(36.0) } else { w + px(48.0) }).min(inner)).collect();
    let actions_w = widths.iter().sum::<i32>() + gap * widths.len().saturating_sub(1) as i32;
    let first_end = if widths.is_empty() { end } else { end - actions_w - gap };
    let title_and_search = title_w + if has_search { gap + search_min } else { 0 };
    let inline = title_and_search <= first_end - start;
    let title = R::new(start, top, start + title_w, top + height);
    let mut y = top;
    let search = if has_search {
        let limit = if inline { first_end } else { end };
        let after_title = title.r + gap;
        let search_left = if limit - after_title >= search_min { after_title } else {
            y += step;
            start
        };
        let room = (limit - search_left).max(0);
        let width = room.min(px(440.0));
        let x = search_left + (room - width) / 2;
        R::new(x, y, x + width, y + height)
    } else {
        R::new(0, 0, 0, 0)
    };
    let mut actions = Vec::with_capacity(widths.len());
    let mut rest = widths.as_slice();
    if !rest.is_empty() && !inline {
        y += step;
    }
    while let Some((&first, others)) = rest.split_first() {
        let (mut used, mut n) = (first, 1);
        for &w in others {
            if used + gap + w > inner {
                break;
            }
            used += gap + w;
            n += 1;
        }
        let mut x = end - used;
        for &w in &rest[..n] {
            actions.push(R::new(x, y, x + w, y + height));
            x += w + gap;
        }
        rest = &rest[n..];
        if !rest.is_empty() {
            y += step;
        }
    }
    Header { band: R::new(left, 0, right, px(BAND_H) + (y - top)), title, search, actions }
}

#[derive(Clone, Copy)]
pub struct TableHScroll {
    pub track: R,
    pub thumb: R,
    range: i32,
}

impl TableHScroll {
    fn offset_at(self, thumb_left: i32) -> i32 {
        let travel = i64::from(self.track.w() - self.thumb.w());
        let x = (i64::from(thumb_left) - i64::from(self.track.l)).clamp(0, travel);
        ((x * i64::from(self.range) + travel / 2) / travel) as i32
    }
}

fn table_hscroll(track: R, content: i32, offset: i32, min_thumb: i32) -> (i32, Option<TableHScroll>) {
    let view = track.w();
    if view < 2 || content <= view || track.h() <= 0 {
        return (0, None);
    }
    let range = content - view;
    let offset = offset.clamp(0, range);
    let thumb_w = ((i64::from(view) * i64::from(view) / i64::from(content)) as i32).clamp(min_thumb.clamp(1, view - 1), view - 1);
    let x = track.l + (i64::from(view - thumb_w) * i64::from(offset) / i64::from(range)) as i32;
    (offset, Some(TableHScroll { track, thumb: R::new(x, track.t, x + thumb_w, track.b), range }))
}

fn column_edges(start: i32, widths: &[i32]) -> Vec<i32> {
    let mut edges = Vec::with_capacity(widths.len() + 1);
    edges.push(start);
    for &width in widths {
        edges.push(edges.last().unwrap() + width);
    }
    edges
}

fn column_at(edges: &[i32], x: i32) -> Option<usize> {
    edges.windows(2).position(|e| e[0] <= x && x < e[1])
}

impl App {
    // ================= раскладка =================
    pub fn compute_layout(&self, g: &G, ui: &Ui, d: &Data, w: i32, h: i32) -> Lay {
        let s = g.s;
        let px = |v: f64| (v * s).round() as i32;
        let nav_w = px(if ui.nav_open { NAV_W_OPEN } else { NAV_W });
        let nav = R::new(0, 0, nav_w, h);
        let nav_toggle = R::new(0, px(6.0), px(NAV_W), px(6.0 + 44.0));
        let nav_items: Vec<R> = (0..NAV.len()).map(|i| R::new(0, px(56.0 + i as f64 * 44.0), nav_w, px(56.0 + i as f64 * 44.0 + 44.0))).collect();
        // кнопки справа налево
        let routes = page_buttons(ui.page);
        let labels: Vec<_> = routes.iter().map(|&(_, label, _)| g.text_w(label, Font::Ui)).collect();
        let Header { band, title, search, actions } = header_layout(nav_w, w, s, g.text_w(page_title(ui.page), Font::Title), ui.page_has_search(), &labels);
        let buttons = actions.into_iter().zip(routes).map(|(r, (btn, label, glyph))| (r, btn, label, glyph)).collect();
        let body = R::new(nav_w, band.b, w, h);
        let mut lay = Lay {
            client: R::new(0, 0, w, h),
            nav,
            nav_toggle,
            nav_items,
            band,
            title,
            search,
            buttons,
            body,
            header: R::new(0, 0, 0, 0),
            rows_area: R::new(0, 0, 0, 0),
            col_x: vec![],
            vbar: R::new(0, 0, 0, 0),
            hbar: None,
            perf_list: R::new(0, 0, 0, 0),
            perf_items: vec![],
            perf_main: R::new(0, 0, 0, 0),
            perf_content_h: 0.0,
            perf_last_bottom: 0,
            setting_cards: vec![],
            run_panel: R::new(0, 0, 0, 0),
            run_label: R::new(0, 0, 0, 0),
            run_input: R::new(0, 0, 0, 0),
            run_ok: R::new(0, 0, 0, 0),
            run_cancel: R::new(0, 0, 0, 0),
            run_browse: R::new(0, 0, 0, 0),
        };
        if ui.has_table() {
            let cols = columns(ui.page);
            let hh = px(36.0);
            let top = if ui.page == Page::Processes { body.t + px(96.0) } else { body.t };
            // Reserve a narrow gutter for the vertical thumb rather than drawing it over the final cell.
            let right = (body.r - px(12.0)).max(body.l);
            let mut widths: Vec<_> = cols.iter().enumerate().map(|(i, c)| px(col_width(&d.cfg, ui.page, column_slot(ui.page, i), c.w))).collect();
            let rest = (right - body.l - widths.iter().sum::<i32>()).max(px(140.0));
            for (width, c) in widths.iter_mut().zip(&cols) {
                if c.w == 0.0 { *width = rest; }
            }
            let bottom = (body.b - px(16.0)).max(top + hh);
            let track = R::new(body.l, bottom, right, body.b);
            let (offset, hbar) = table_hscroll(track, widths.iter().sum(), ui.table_x, px(32.0));
            lay.col_x = column_edges(body.l - offset, &widths);
            lay.header = R::new(body.l, top, right, top + hh);
            lay.rows_area = R::new(body.l, top + hh, right, if hbar.is_some() { bottom } else { body.b });
            lay.vbar = R::new(body.l, lay.rows_area.t, body.r, lay.rows_area.b);
            lay.hbar = hbar;
        }
        match ui.page {
            Page::Performance => {
                // «Сводка графиков»: список ресурсов убран, график занимает всю страницу
                if d.cfg.summary {
                    lay.perf_list = R::new(body.l, body.t, body.l, body.b);
                    lay.perf_main = R::new(body.l + px(16.0), body.t + px(8.0), body.r - px(16.0), body.b - px(8.0));
                } else {
                    let list_w = px(268.0).min((body.w() / 3).max(px(200.0)));
                    lay.perf_list = R::new(body.l, body.t, body.l + list_w, body.b);
                    let n = perf_kinds(d).len().max(1) as i32;
                    let item_h = px(76.0).min((body.h() - px(16.0)) / n); // при множестве устройств пункты сжимаются
                    lay.perf_items = (0..n).map(|i| R::new(lay.perf_list.l + px(6.0), body.t + px(8.0) + i * item_h, lay.perf_list.r - px(6.0), body.t + px(8.0) + (i + 1) * item_h)).collect();
                    lay.perf_main = R::new(lay.perf_list.r + px(24.0), body.t + px(16.0), body.r - px(24.0), body.b - px(12.0));
                    lay.vbar = R::new(lay.perf_list.r + px(1.0), lay.perf_main.t, body.r, lay.perf_main.b);
                    let pl = perf_layout(lay.perf_main, s, perf_metrics(d, ui.perf_sel));
                    lay.perf_content_h = pl.content_h as f64;
                    lay.perf_last_bottom = pl.last_bottom;
                }
            }
            Page::Settings => {
                let ids = [SettingId::Theme, SettingId::Tray, SettingId::Autostart, SettingId::Etw, SettingId::GpuTemp];
                let cw = (body.w() - px(48.0)).min(px(900.0));
                lay.setting_cards = ids.iter().enumerate().map(|(i, id)| (R::new(body.l + px(24.0), body.t + px(16.0) + i as i32 * px(76.0), body.l + px(24.0) + cw, body.t + px(16.0) + i as i32 * px(76.0) + px(66.0)), *id)).collect();
            }
            _ => {}
        }
        // окно «Запустить новую задачу» — по центру рабочей области
        if ui.run {
            let w = px(560.0).min(body.w() - px(40.0));
            let h = px(196.0);
            let x = body.l + (body.w() - w) / 2;
            let y = body.t + ((body.h() - h) / 2 - px(56.0)).max(px(16.0));
            lay.run_panel = R::new(x, y, x + w, y + h);
            lay.run_label = R::new(x + px(24.0), y + px(56.0), x + px(24.0) + px(58.0), y + px(56.0) + px(30.0));
            lay.run_input = R::new(x + px(24.0) + px(66.0), y + px(56.0), x + w - px(24.0), y + px(56.0) + px(30.0));
            // кнопки справа налево: «Обзор…», «Отмена», «ОК» (как в «Выполнить»)
            let bw = px(96.0);
            let (bt, bb) = (y + h - px(26.0) - px(30.0), y + h - px(26.0));
            lay.run_browse = R::new(x + w - px(24.0) - bw, bt, x + w - px(24.0), bb);
            lay.run_cancel = R::new(lay.run_browse.l - px(12.0) - bw, bt, lay.run_browse.l - px(12.0), bb);
            lay.run_ok = R::new(lay.run_cancel.l - px(12.0) - bw, bt, lay.run_cancel.l - px(12.0), bb);
        }
        lay
    }

    fn scroll_area_h(&self, ui: &Ui, lay: &Lay) -> f64 {
        match ui.page {
            Page::Performance => lay.perf_main.h() as f64,
            _ if ui.has_table() => lay.rows_area.h() as f64,
            _ => lay.body.h() as f64,
        }
    }

    fn content_height(&self, g: &G, ui: &Ui, lay: &Lay, d: &Data) -> f64 {
        match ui.page {
            Page::Performance => lay.perf_content_h,
            Page::Insights => {
                let w = (lay.body.w() - g.px(48.0)).min(g.px(900.0));
                d.hints().iter().map(|h| (g.wrap_h(h, Font::Ui, w - g.px(32.0)) + g.px(34.0)) as f64).sum::<f64>() + g.px(32.0) as f64
            }
            _ => ui.rows.len() as f64 * g.px(ROW_H) as f64,
        }
    }

    // ================= рисование =================
    pub fn paint(&self, hwnd: HWND) {
        let (Ok(d), Ok(mut ui)) = (self.data.try_borrow(), self.ui.try_borrow_mut()) else {
            unsafe { InvalidateRect(hwnd, null(), 0) };
            return;
        };
        unsafe {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);
            let (w, h) = (rc.right, rc.bottom);
            if w > 0 && h > 0 {
                let mem = winapi::um::wingdi::CreateCompatibleDC(hdc);
                let bmp = winapi::um::wingdi::CreateCompatibleBitmap(hdc, w, h);
                let old = winapi::um::wingdi::SelectObject(mem, bmp as *mut _);
                let g = G { dc: mem, s: self.scale, th: ui.th, fonts: &self.fonts };
                let lay = self.compute_layout(&g, &ui, &d, w, h);
                ui.table_x = ui.table_x.clamp(0, lay.hbar.map_or(0, |bar| bar.range));
                // прокрутка не должна выходить за содержимое
                let area_h = self.scroll_area_h(&ui, &lay);
                let max_scroll = (self.content_height(&g, &ui, &lay, &d) - area_h).max(0.0);
                ui.scroll = ui.scroll.clamp(0.0, max_scroll);
                g.fill(lay.client, ui.th.bg);
                match ui.page {
                    Page::Performance => self.draw_performance(&g, &ui, &d, &lay),
                    Page::Insights => self.draw_insights(&g, &ui, &d, &lay),
                    Page::Settings => self.draw_settings(&g, &ui, &d, &lay),
                    _ => self.draw_table(&g, &ui, &d, &lay),
                }
                self.draw_band(&g, &ui, &d, &lay);
                self.draw_nav(&g, &ui, &lay);
                self.draw_overlay(&g, &ui, lay.client);
                self.draw_run_dialog(&g, &ui, &lay);
                winapi::um::wingdi::BitBlt(hdc, 0, 0, w, h, mem, 0, 0, winapi::um::wingdi::SRCCOPY);
                winapi::um::wingdi::SelectObject(mem, old);
                winapi::um::wingdi::DeleteObject(bmp as *mut _);
                winapi::um::wingdi::DeleteDC(mem);
                if let Some(path) = layout_log_path() {
                    // только для автотестов: где лежат кнопки, шапка и первая строка (физические пиксели клиентской области)
                    let mut t = format!("scale={}\nrow0={:?}\nheader={:?}\n", self.scale, (lay.rows_area.l, lay.rows_area.t, lay.rows_area.r, lay.rows_area.b), (lay.header.l, lay.header.t, lay.header.r, lay.header.b));
                    for (r, b, _, _) in &lay.buttons {
                        t += &format!("{:?}={},{},{},{}\n", b, r.l, r.t, r.r, r.b);
                    }
                    for (i, r) in lay.nav_items.iter().enumerate() {
                        t += &format!("nav{i}={},{},{},{}\n", r.l, r.t, r.r, r.b);
                    }
                    t += &format!("toggle={},{},{},{}\ncols={:?}\n", lay.nav_toggle.l, lay.nav_toggle.t, lay.nav_toggle.r, lay.nav_toggle.b, lay.col_x);
                    t += &format!("run={},{},{},{}\nrunok={},{},{},{}\n", lay.run_panel.l, lay.run_panel.t, lay.run_panel.r, lay.run_panel.b, lay.run_ok.l, lay.run_ok.t, lay.run_ok.r, lay.run_ok.b);
                    if ui.page == Page::Performance {
                        t += &format!(
                            "perf_main={},{},{},{}\nperf_vbar={},{},{},{}\nperf_content_h={:.0}\nperf_scroll={:.0}\nperf_max_scroll={:.0}\nperf_last_bottom={}\n",
                            lay.perf_main.l, lay.perf_main.t, lay.perf_main.r, lay.perf_main.b,
                            lay.vbar.l, lay.vbar.t, lay.vbar.r, lay.vbar.b,
                            lay.perf_content_h, ui.scroll, max_scroll, lay.perf_last_bottom
                        );
                    }
                    let _ = std::fs::write(path, t);
                }
                ui.lay = Some(lay);
            }
            EndPaint(hwnd, &ps);
        }
        drop(ui);
        self.place_search();
        self.place_run_input();
    }

    /// Ставит поле поиска в шапку (оно настоящее, а рамка вокруг нарисована).
    pub fn place_search(&self) {
        let ui = self.ui.borrow();
        let Some(lay) = &ui.lay else { return };
        let show = ui.page_has_search() && !ui.run; // окно «Запустить новую задачу» убирает поиск
        let s = self.scale;
        let r = lay.search;
        if self.search_rect.get() != r || self.search.visible() != show {
            self.search_rect.set(r);
            let lg = |v: i32| (v as f64 / s).round() as i32;
            self.search.set_position(lg(r.l) + 10, lg(r.t) + 7);
            self.search.set_size((lg(r.w()) - 44).max(40) as u32, 20);
            self.search.set_visible(show);
        }
    }

    pub fn invalidate(&self) {
        if let Some(h) = self.win.handle.hwnd() {
            unsafe { InvalidateRect(h, null(), 0) };
        }
    }

    // ================= окно «Запустить новую задачу» =================

    /// Открывает своё окно ввода вместо диалога «Выполнить» проводника: тот живёт в отдельном
    /// COM-процессе explorer.exe и висит ещё десятки секунд после закрытия.
    pub fn open_run_dialog(&self) {
        self.search.set_visible(false);
        {
            let mut ui = self.ui.borrow_mut();
            ui.run = true;
            ui.tip = None;
        }
        self.run_input.set_text("");
        self.invalidate();
        self.place_run_input();
        self.run_input.set_focus();
    }

    pub fn close_run_dialog(&self) {
        if !self.ui.borrow().run {
            return;
        }
        self.ui.borrow_mut().run = false;
        self.run_input.set_visible(false);
        // фокус возвращаем окну: иначе он остаётся на скрытом поле ввода
        if let Some(h) = self.win.handle.hwnd() {
            unsafe { SetFocus(h) };
        }
        self.invalidate();
    }

    /// «Обзор…»: обычный диалог открытия файла, путь подставляется в поле ввода.
    fn browse_file(&self) {
        let Some(path) = self.win.handle.hwnd().and_then(|h| sys::pick_file(h, &self.run_input.text())) else { return };
        // путь с пробелами — в кавычках, как это делает «Выполнить»
        let text = if path.contains(' ') { format!("\"{path}\"") } else { path };
        self.run_input.set_text(&text);
        self.run_input.set_focus();
    }

    pub fn run_command(&self) {
        if !self.ui.borrow().run {
            return;
        }
        let cmd = self.run_input.text();
        self.close_run_dialog();
        if cmd.trim().is_empty() {
            return;
        }
        if !sys::run_task(&cmd) {
            self.toast(&tf!("Не удалось запустить: {cmd}", "Could not start: {cmd}", ja: "起動できませんでした: {cmd}", pt: "Não foi possível iniciar: {cmd}", zh: "无法启动：{cmd}", tw: "無法啟動：{cmd}", ar: "تعذّر البدء: {cmd}", uk: "Не вдалося запустити: {cmd}", pl: "Nie udało się uruchomić: {cmd}"));
        }
    }

    /// Ставит поле ввода поверх нарисованной рамки (как `place_search` для панели поиска).
    pub fn place_run_input(&self) {
        let ui = self.ui.borrow();
        let Some(lay) = &ui.lay else { return };
        let show = ui.run;
        let s = self.scale;
        let r = lay.run_input;
        if self.run_rect.get() != r || self.run_input.visible() != show {
            self.run_rect.set(r);
            let lg = |v: i32| (v as f64 / s).round() as i32;
            self.run_input.set_position(lg(r.l) + 2, lg(r.t) + 4);
            self.run_input.set_size((lg(r.w()) - 4).max(40) as u32, 22);
            self.run_input.set_visible(show);
        }
    }

    // ================= проверка попаданий =================
    fn hit_test(&self, ui: &Ui, x: i32, y: i32) -> Hit {
        let Some(lay) = &ui.lay else { return Hit::None };
        // открытое окно «Запустить новую задачу» забирает ввод целиком
        if ui.run {
            return if lay.run_ok.contains(x, y) {
                Hit::RunOk
            } else if lay.run_cancel.contains(x, y) {
                Hit::RunCancel
            } else if lay.run_browse.contains(x, y) {
                Hit::RunBrowse
            } else if lay.run_panel.contains(x, y) || lay.run_input.contains(x, y) {
                Hit::RunPanel
            } else {
                Hit::RunCancel // клик мимо панели закрывает, как у модального окна
            };
        }
        if lay.nav_toggle.contains(x, y) {
            return Hit::NavToggle;
        }
        if let Some(i) = lay.nav_items.iter().position(|r| r.contains(x, y)) {
            return Hit::Nav(i);
        }
        if lay.band.contains(x, y) {
            return lay.buttons.iter().find(|b| b.0.contains(x, y)).map_or(Hit::None, |b| Hit::Button(b.1));
        }
        if lay.hbar.is_some_and(|bar| bar.track.contains(x, y)) {
            return Hit::HBar;
        }
        match ui.page {
            Page::Performance => {
                if lay.perf_content_h > lay.perf_main.h() as f64 && lay.vbar.contains(x, y) && x >= lay.vbar.r - (12.0 * self.scale) as i32 {
                    return Hit::VBar;
                }
                lay.perf_items.iter().position(|r| r.contains(x, y)).map_or(Hit::None, Hit::PerfItem)
            }
            Page::Settings => lay.setting_cards.iter().position(|c| c.0.contains(x, y)).map_or(Hit::None, Hit::Setting),
            _ if ui.has_table() => {
                if lay.header.contains(x, y) {
                    let cols = columns(ui.page);
                    // сначала границы колонок: попасть в них должно быть проще, чем в заголовок (сортировку)
                    let tol = (5.0 * self.scale) as i32;
                    for i in 1..lay.col_x.len() {
                        if cols[i - 1].w == 0.0 {
                            continue; // гибкая колонка занимает остаток — тянуть её границу нечего
                        }
                        if (x - lay.col_x[i]).abs() <= tol {
                            return Hit::ColResize(i);
                        }
                    }
                    return column_at(&lay.col_x, x).map_or(Hit::None, Hit::Header);
                }
                let content = ui.rows.len() as f64 * (ROW_H * self.scale).round();
                if content > lay.rows_area.h() as f64 && x >= lay.rows_area.r && lay.vbar.contains(x, y) {
                    return Hit::VBar;
                }
                if lay.rows_area.contains(x, y) {
                    let i = ((y - lay.rows_area.t) as f64 + ui.scroll) / (ROW_H * self.scale).round();
                    let i = i.floor() as usize;
                    if i < ui.rows.len() {
                        let r = &ui.rows[i];
                        if r.header {
                            return Hit::None; // a section heading is no row to select
                        }
                        let chev_x = lay.col_x[0] + (12.0 * self.scale) as i32 + r.depth as i32 * (22.0 * self.scale) as i32;
                        if matches!(ui.page, Page::Processes | Page::Users) && r.expandable && x >= chev_x - (4.0 * self.scale) as i32 && x < chev_x + (22.0 * self.scale) as i32 {
                            return Hit::Chevron(i);
                        }
                        return Hit::Row(i);
                    }
                }
                Hit::None
            }
            _ => Hit::None,
        }
    }

    pub fn btn_enabled(&self, ui: &Ui, d: &Data, b: Btn) -> bool {
        let has_sel = ui.sel.is_some();
        match b {
            Btn::RunTask | Btn::More => true,
            Btn::EndTask | Btn::Efficiency | Btn::SvcStart | Btn::SvcStop | Btn::StartEnable | Btn::StartDisable | Btn::RuleDelete | Btn::BoostOn | Btn::BoostOff => {
                let _ = d;
                has_sel
            }
        }
    }

    // ================= события мыши/клавиатуры =================
    pub fn on_mouse_move(&self, hwnd: HWND, x: i32, y: i32) {
        let mut ui = self.ui.borrow_mut();
        ui.mouse = (x, y);
        if let Some(grab) = ui.table_drag {
            if let Some(bar) = ui.lay.as_ref().and_then(|lay| lay.hbar) {
                ui.table_x = bar.offset_at(x - grab);
                drop(ui);
                return self.invalidate();
            }
            ui.table_drag = None;
            drop(ui);
            unsafe { ReleaseCapture() };
            return self.invalidate();
        }
        ui.hover_list = !ui.run && ui.has_table() && ui.lay.as_ref().is_some_and(|l| l.rows_area.contains(x, y));
        // тянем границу колонки: ширина = начальная + сдвиг мыши
        if let Some((i, x0, w0)) = ui.col_drag {
            if ui.lay.is_some() {
                let s = self.scale;
                let j = i - 1;
                // Scrolling makes wider columns reachable; keep the persisted bounds, not a viewport limit.
                let w = (w0 + (x - x0) as f64 / s).clamp(COL_MIN, COL_MAX);
                ui.hit = Hit::ColResize(i);
                let page = ui.page;
                drop(ui);
                {
                    let mut d = self.data.borrow_mut();
                    let slot = column_slot(page, j);
                    let v = d.cfg.colw.entry(page as usize).or_default();
                    if v.len() <= slot {
                        v.resize(slot + 1, 0.0);
                    }
                    v[slot] = w;
                }
                self.invalidate();
                return;
            }
        }
        let hit = self.hit_test(&ui, x, y);
        let mut redraw = hit != ui.hit;
        ui.hit = hit;
        if let Some((sy, s0)) = ui.drag {
            if let Some(lay) = ui.lay.clone() {
                let (content, area) = if ui.page == Page::Performance {
                    (lay.perf_content_h, lay.perf_main.h() as f64)
                } else {
                    (ui.rows.len() as f64 * (ROW_H * self.scale).round(), lay.rows_area.h() as f64)
                };
                if content > area && area > 0.0 {
                    let thumb = ((area / content) * area).max(24.0 * self.scale).min(area);
                    ui.scroll = (s0 + (y - sy) as f64 * (content - area) / (area - thumb).max(1.0)).clamp(0.0, content - area);
                    redraw = true;
                }
            }
        }
        // подсказка над ячейкой «Подозрительное»: появляется после короткой паузы
        let mut want_tip: Option<(String, (i32, i32))> = None;
        if let (Hit::Row(i), Some(lay)) = (hit, &ui.lay) {
            if ui.page == Page::Processes {
                let last = lay.col_x.len() - 2;
                if x >= lay.col_x[last] && x < lay.col_x[last + 1] {
                    if let Some(r) = ui.rows.get(i) {
                        if !r.tip.is_empty() {
                            want_tip = Some((r.tip.clone(), (x, y)));
                        }
                    }
                }
            }
        }
        if want_tip.is_none() && ui.tip.is_some() {
            ui.tip = None;
            redraw = true;
        }
        let pending = want_tip.is_some();
        drop(ui);
        unsafe {
            if pending {
                *self.pending_tip().borrow_mut() = want_tip;
                SetTimer(hwnd, 77, 350, None);
            } else {
                KillTimer(hwnd, 77);
            }
            let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            TrackMouseEvent(&mut t);
        }
        if redraw {
            self.invalidate();
        }
    }

    fn pending_tip(&self) -> &'static RefCell<Option<(String, (i32, i32))>> {
        thread_local! { static P: &'static RefCell<Option<(String, (i32, i32))>> = Box::leak(Box::new(RefCell::new(None))); }
        P.with(|p| *p)
    }

    pub fn on_tip_timer(&self, hwnd: HWND) {
        unsafe { KillTimer(hwnd, 77) };
        let Some(tip) = self.pending_tip().borrow_mut().take() else { return };
        if let Some(log) = std::env::var_os("RTASKMGR_TIP_LOG").filter(|_| !sys::is_admin()) {
            let _ = std::fs::write(log, &tip.0); // только для автотестов: какой текст показала бы подсказка
        }
        self.ui.borrow_mut().tip = Some(tip);
        self.invalidate();
    }

    pub fn on_mouse_leave(&self) {
        let mut ui = self.ui.borrow_mut();
        ui.hit = Hit::None;
        ui.hover_list = false;
        ui.tip = None;
        drop(ui);
        self.invalidate();
    }

    pub fn on_lbutton_down(&self, hwnd: HWND, x: i32, y: i32) {
        unsafe { SetFocus(hwnd) };
        let hit = {
            let mut ui = self.ui.borrow_mut();
            ui.tip = None;
            self.hit_test(&ui, x, y)
        };
        match hit {
            Hit::RunOk => self.run_command(),
            Hit::RunCancel => self.close_run_dialog(),
            Hit::RunBrowse => self.browse_file(),
            Hit::RunPanel => self.run_input.set_focus(), // клик по панели не должен отбирать ввод у поля
            Hit::NavToggle => {
                let mut ui = self.ui.borrow_mut();
                ui.nav_open = !ui.nav_open;
            }
            Hit::Nav(i) => self.go_page(NAV[i].0),
            Hit::Button(b) => self.on_button(hwnd, b),
            Hit::ColResize(i) => {
                {
                    let mut ui = self.ui.borrow_mut();
                    if let Some(lay) = &ui.lay {
                        let w0 = (lay.col_x[i] - lay.col_x[i - 1]) as f64 / self.scale;
                        ui.col_drag = Some((i, x, w0));
                    }
                }
                unsafe { SetCapture(hwnd) };
            }
            Hit::Header(i) => {
                {
                    let mut ui = self.ui.borrow_mut();
                    let cols = columns(ui.page);
                    let cur = ui.sort_of(ui.page);
                    let slot = column_slot(ui.page, i);
                    let numeric = (cols[i].align == Align::Right || cols[i].metric.is_some())
                        && !(ui.page == Page::Processes && slot == PROCESS_PID);
                    let ns = if cur.0 == slot { (slot, !cur.1) } else { (slot, numeric) };
                    let p = ui.page;
                    ui.sorts.insert(p, ns);
                    // an explicit sort click must apply at once, even though the pointer is in the header
                    ui.hold = None;
                    ui.rows.clear();
                }
                self.rebuild();
            }
            Hit::Chevron(i) => {
                let key = self.ui.borrow().rows.get(i).map(|r| r.key.clone());
                if let Some(k) = key {
                    self.toggle_expand(&k);
                }
            }
            Hit::Row(i) => {
                let mut dbl: Option<String> = None;
                {
                    let mut ui = self.ui.borrow_mut();
                    if let Some(r) = ui.rows.get(i) {
                        let key = r.key.clone();
                        let now = Instant::now();
                        if let Some((t, k)) = &ui.last_click {
                            if *k == key && now.duration_since(*t) < Duration::from_millis(450) {
                                dbl = Some(key.clone());
                            }
                        }
                        ui.last_click = Some((now, key.clone()));
                        ui.sel = Some(key);
                    }
                }
                if let Some(k) = dbl {
                    self.toggle_expand(&k);
                }
            }
            Hit::VBar => {
                let mut ui = self.ui.borrow_mut();
                ui.drag = Some((y, ui.scroll));
                unsafe { SetCapture(hwnd) };
            }
            Hit::HBar => {
                let mut ui = self.ui.borrow_mut();
                if let Some(bar) = ui.lay.as_ref().and_then(|lay| lay.hbar) {
                    let grip = if bar.thumb.contains(x, y) { x - bar.thumb.l } else { bar.thumb.w() / 2 };
                    if !bar.thumb.contains(x, y) {
                        ui.table_x = bar.offset_at(x - grip);
                    }
                    ui.table_drag = Some(grip);
                    drop(ui);
                    unsafe { SetCapture(hwnd) };
                }
            }
            Hit::PerfItem(i) => {
                let kind = perf_kinds(&self.data.borrow()).get(i).copied();
                if let Some(k) = kind {
                    let mut ui = self.ui.borrow_mut();
                    if ui.perf_sel != k {
                        ui.perf_sel = k;
                        ui.scroll = 0.0;
                        ui.drag = None;
                    }
                    drop(ui);
                    self.data.borrow_mut().want_gpu_temp = matches!(k, PerfKind::Gpu(_)); // температура сразу, не ждать следующего такта
                }
            }
            Hit::Setting(i) => self.on_setting(i, x),
            Hit::None => {
                // double-click on the Performance graph switches the graph summary view, as in Windows' Task Manager
                let toggle = {
                    let mut ui = self.ui.borrow_mut();
                    let on_graph = ui.page == Page::Performance && ui.lay.as_ref().is_some_and(|l| l.perf_main.contains(x, y));
                    let now = Instant::now();
                    let dbl = on_graph && ui.last_click.as_ref().is_some_and(|(t, k)| k == PERF_GRAPH && now.duration_since(*t) < Duration::from_millis(450));
                    ui.last_click = on_graph.then(|| (now, PERF_GRAPH.to_string())).filter(|_| !dbl);
                    dbl
                };
                if toggle {
                    return self.do_act(Act::ToggleSummary);
                }
                // clicking an empty spot in the list drops the selection and lets the auto-sort resume
                let mut ui = self.ui.borrow_mut();
                let in_rows = ui.lay.as_ref().is_some_and(|l| l.rows_area.contains(x, y));
                if in_rows {
                    ui.sel = None;
                    ui.hold = None;
                }
            }
        }
        self.invalidate();
    }

    pub fn on_lbutton_up(&self) {
        let mut ui = self.ui.borrow_mut();
        let resized = ui.col_drag.take().is_some();
        let horizontal = ui.table_drag.take().is_some();
        let vertical = ui.drag.take().is_some();
        drop(ui);
        if horizontal || vertical || resized {
            unsafe { ReleaseCapture() };
        }
        if resized {
            self.save_settings(); // ширины колонок переживают перезапуск
        }
        if horizontal {
            self.invalidate();
        }
    }

    pub fn on_horizontal_wheel(&self, delta: i32) -> bool {
        let mut ui = self.ui.borrow_mut();
        let Some(bar) = ui.lay.as_ref().and_then(|lay| lay.hbar).filter(|_| !ui.run) else { return false };
        let step = (delta as f64 / 120.0 * 96.0 * self.scale).round() as i32;
        ui.table_x = ui.table_x.saturating_add(step).clamp(0, bar.range);
        ui.tip = None;
        drop(ui);
        self.invalidate();
        true
    }

    pub fn on_capture_lost(&self) {
        if self.ui.try_borrow_mut().is_ok_and(|mut ui| ui.table_drag.take().is_some()) {
            self.invalidate();
        }
    }

    pub fn on_wheel(&self, delta: i16) {
        let mut ui = self.ui.borrow_mut();
        ui.scroll -= delta as f64 / 120.0 * 3.0 * (ROW_H * self.scale).round();
        ui.tip = None;
        drop(ui);
        self.invalidate();
    }

    pub fn on_rbutton_up(&self, hwnd: HWND, x: i32, y: i32) {
        let hit = {
            let ui = self.ui.borrow();
            self.hit_test(&ui, x, y)
        };
        if self.ui.borrow().page == Page::Performance {
            let inside = self.ui.borrow().lay.as_ref().is_some_and(|l| l.body.contains(x, y));
            if inside {
                if let Hit::PerfItem(i) = hit {
                    let kinds = perf_kinds(&self.data.borrow());
                    if let Some(k) = kinds.get(i) {
                        self.ui.borrow_mut().perf_sel = *k;
                    }
                    self.invalidate();
                }
                let items = self.perf_menu();
                let (px, py) = self.to_screen(hwnd, x, y);
                if let Some(a) = self.show_menu(hwnd, &items, px, py) {
                    self.do_act(a);
                }
            }
            return;
        }
        if let Hit::Row(i) | Hit::Chevron(i) = hit {
            {
                let mut ui = self.ui.borrow_mut();
                if let Some(r) = ui.rows.get(i) {
                    ui.sel = Some(r.key.clone());
                }
            }
            self.invalidate();
            let items = self.row_menu();
            let (px, py) = self.to_screen(hwnd, x, y);
            if let Some(a) = self.show_menu(hwnd, &items, px, py) {
                self.do_act(a);
            }
        }
    }

    fn to_screen(&self, hwnd: HWND, x: i32, y: i32) -> (i32, i32) {
        let mut p = winapi::shared::windef::POINT { x, y };
        unsafe { ClientToScreen(hwnd, &mut p) };
        (p.x, p.y)
    }

    pub fn on_key(&self, hwnd: HWND, vk: u32) {
        use winrust_common::shortcuts::{current_mods, get, Action, MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN};
        let mods = current_mods();
        let (page, n) = {
            let ui = self.ui.borrow();
            (ui.page, ui.rows.len())
        };
        // Ctrl+C на «Производительности» копирует выбранный ресурс, как в диспетчере задач Windows
        if mods == MOD_CONTROL && vk == 'C' as u32 && self.ui.borrow().page == Page::Performance {
            return self.do_act(Act::CopyPerf);
        }
        if get(Action::TaskmgrSearch).matches(mods, vk) && self.ui.borrow().page_has_search() {
            unsafe { SetFocus(self.search.handle.hwnd().unwrap_or(hwnd)) };
            return;
        }
        if self.ui.borrow().has_table() && n > 0 {
            if get(Action::TaskmgrEndTask).matches(mods, vk) {
                self.do_act(Act::EndTask);
                self.invalidate();
                return;
            }
            if get(Action::TaskmgrRefresh).matches(mods, vk) {
                {
                    let mut ui = self.ui.borrow_mut();
                    ui.hold = None;
                    ui.rows.clear();
                }
                self.tick();
                self.invalidate();
                return;
            }
        }
        if mods == MOD_SHIFT {
            let delta = match vk as i32 { VK_LEFT => -120, VK_RIGHT => 120, _ => 0 };
            if delta != 0 && self.on_horizontal_wheel(delta) { return; }
        }
        // type-ahead: a letter typed over the list narrows the search, as in the Windows Task Manager (#563)
        if mods & (MOD_CONTROL | MOD_ALT | MOD_WIN) == 0 && self.ui.borrow().page_has_search() {
            if let Some(ch) = typeahead::key_char(vk, unsafe { GetKeyState(VK_SHIFT) } < 0) {
                if let Some(text) = typeahead::typed(&self.search.text(), ch) {
                    self.search.set_text(&text);
                    self.on_search_changed();
                    return;
                }
            }
        }
        if page == Page::Performance {
            let step = (ROW_H * 2.0 * self.scale).round();
            let mut ui = self.ui.borrow_mut();
            let (area, max_scroll) = ui.lay.as_ref().map_or((0.0, 0.0), |l| (l.perf_main.h() as f64, (l.perf_content_h - l.perf_main.h() as f64).max(0.0)));
            let page_step = (area * 0.85).max(step);
            let moved = match vk as i32 {
                VK_DOWN => { ui.scroll = (ui.scroll + step).clamp(0.0, max_scroll); true }
                VK_UP => { ui.scroll = (ui.scroll - step).clamp(0.0, max_scroll); true }
                VK_NEXT => { ui.scroll = (ui.scroll + page_step).clamp(0.0, max_scroll); true }
                VK_PRIOR => { ui.scroll = (ui.scroll - page_step).clamp(0.0, max_scroll); true }
                VK_HOME => { ui.scroll = 0.0; true }
                VK_END => { ui.scroll = max_scroll; true }
                VK_F5 => { drop(ui); self.tick(); return; }
                _ => false,
            };
            if moved {
                drop(ui);
                self.invalidate();
            }
            return;
        }
        if !self.ui.borrow().has_table() || n == 0 {
            return;
        }
        let cur = {
            let ui = self.ui.borrow();
            ui.sel.as_ref().and_then(|k| ui.rows.iter().position(|r| &r.key == k))
        };
        let step = ((self.ui.borrow().lay.as_ref().map_or(10, |l| l.rows_area.h()) as f64 / (ROW_H * self.scale).round()) as usize).max(1);
        let target = match vk as i32 {
            VK_DOWN => Some(cur.map_or(0, |c| (c + 1).min(n - 1))),
            VK_UP => Some(cur.map_or(0, |c| c.saturating_sub(1))),
            VK_NEXT => Some(cur.map_or(0, |c| (c + step).min(n - 1))),
            VK_PRIOR => Some(cur.map_or(0, |c| c.saturating_sub(step))),
            VK_HOME => Some(0),
            VK_END => Some(n - 1),
            VK_RIGHT | VK_LEFT => {
                let key = self.ui.borrow().sel.clone();
                if let Some(k) = key {
                    let want_open = vk as i32 == VK_RIGHT;
                    let open = self.ui.borrow().expanded.contains(&k);
                    if want_open != open && matches!(page, Page::Processes | Page::Users) {
                        self.toggle_expand(&k);
                    }
                }
                None
            }
            _ => None,
        };
        if let Some(t) = target {
            let mut ui = self.ui.borrow_mut();
            let t = skip_header(&ui.rows, t, !matches!(vk as i32, VK_UP | VK_PRIOR)); // the section headings are no rows to land on
            ui.sel = Some(ui.rows[t].key.clone());
            // держим выбранную строку в видимой области
            if let Some(lay) = ui.lay.clone() {
                let rh = (ROW_H * self.scale).round();
                let (top, bot) = (t as f64 * rh, (t as f64 + 1.0) * rh);
                if top < ui.scroll {
                    ui.scroll = top;
                } else if bot > ui.scroll + lay.rows_area.h() as f64 {
                    ui.scroll = bot - lay.rows_area.h() as f64;
                }
            }
        }
        self.invalidate();
    }

    // ================= страницы, строки =================
    pub fn go_page(&self, p: Page) {
        let release_capture = {
            let mut ui = self.ui.borrow_mut();
            if ui.page == p {
                return;
            }
            ui.page = p;
            ui.scroll = 0.0;
            ui.table_x = 0;
            ui.lay = None; // the old page's column rectangles no longer identify actions on this page
            ui.hit = Hit::None;
            ui.sel = None;
            ui.search.clear();
            ui.rows.clear();
            ui.hold = None;
            ui.tip = None;
            // A keyboard shortcut can switch pages while the pointer has a drag captured.
            ui.table_drag.take().is_some() | ui.col_drag.take().is_some() | ui.drag.take().is_some()
        };
        if release_capture { unsafe { ReleaseCapture() }; }
        self.search.set_text("");
        {
            let mut d = self.data.borrow_mut();
            match p {
                Page::Startup => d.load_startup(),
                Page::History => d.load_history(),
                _ => {}
            }
        }
        self.rebuild();
        self.save_settings();
    }

    pub fn rebuild(&self) {
        let d = self.data.borrow();
        let mut ui = self.ui.borrow_mut();
        if !ui.has_table() {
            return;
        }
        let mut rows = {
            let ctx = BuildCtx { page: ui.page, search: &ui.search, expanded: &ui.expanded, sort: ui.sort_of(ui.page) };
            build_rows(&d, &ctx)
        };
        // While the pointer is over the list or a row is selected the order stays put; the numbers keep
        // refreshing in place, so a process cannot move away right as it is clicked.
        if ui.hover_list || ui.sel.is_some() {
            let prev = ui.hold.take().unwrap_or_else(|| ui.rows.iter().map(|r| r.key.clone()).collect());
            rows = keep_order(rows, &prev);
            ui.hold = Some(rows.iter().map(|r| r.key.clone()).collect());
        } else {
            ui.hold = None;
        }
        if let Some(k) = ui.sel.clone() {
            if !rows.iter().any(|r| r.key == k) {
                ui.sel = None;
            }
        }
        ui.rows = rows;
    }

    fn toggle_expand(&self, key: &str) {
        {
            let mut ui = self.ui.borrow_mut();
            if !ui.expanded.remove(key) {
                ui.expanded.insert(key.to_string());
            }
        }
        self.rebuild();
    }

    /// Из таймера: Windows-таймер может тикать чаще заданного, поэтому режем частоту.
    /// Hidden in the tray or minimized: nothing is drawn, so a look every 5 s (rules, history, notices) is enough.
    fn hidden(&self) -> bool {
        self.win.handle.hwnd().is_none_or(|h| unsafe { IsWindowVisible(h) == 0 || IsIconic(h) != 0 })
    }

    pub fn on_timer(&self) {
        // the window icon follows the style and the variant (a no-op while they are unchanged)
        if let Some(h) = self.win.handle.hwnd() {
            winrust_common::icons::apply(h as _, 1);
        }
        let every = if self.hidden() { 4900 } else { 900 };
        if self.last_tick.get().elapsed() >= Duration::from_millis(every) {
            self.last_tick.set(Instant::now());
            self.tick();
        }
    }

    pub fn tick(&self) {
        {
            let ui = self.ui.borrow();
            self.data.borrow_mut().want_gpu_temp = ui.page == Page::Performance && matches!(ui.perf_sel, PerfKind::Gpu(_));
        }
        let mut notes = self.data.borrow_mut().refresh();
        notes.extend(crate::boost::take_done()); // фоновые действия страницы «Ускорение»
        if !notes.is_empty() {
            let msg = notes.join("; ");
            self.toast(&msg);
            self.tray.show(&msg, Some(t!("Диспетчер задач", "Task Manager", ja: "タスク マネージャー", pt: "Gerenciador de Tarefas", zh: "任务管理器", es: "Administrador de tareas", de: "Task-Manager", fr: "Gestionnaire des tâches", tr: "Görev Yöneticisi", tw: "工作管理員", ar: "إدارة المهام", uk: "Диспетчер завдань", pl: "Menedżer zadań")), None, None);
        }
        if self.hidden() {
            return; // the table, the page lists and the repaint wait until the window is shown
        }
        {
            let page = self.ui.borrow().page;
            let mut d = self.data.borrow_mut();
            if page == Page::Startup && d.every(10) {
                d.load_startup();
            }
            if page == Page::History && d.every(30) {
                d.load_history();
            }
        }
        self.rebuild();
        {
            let mut ui = self.ui.borrow_mut();
            if ui.toast.as_ref().is_some_and(|t| t.1.elapsed() > Duration::from_secs(4)) {
                ui.toast = None;
            }
        }
        self.invalidate();
    }

    pub fn toast(&self, msg: &str) {
        self.ui.borrow_mut().toast = Some((msg.to_string(), Instant::now()));
        self.invalidate();
    }

    pub fn on_search_changed(&self) {
        let t = self.search.text();
        {
            let mut ui = self.ui.borrow_mut();
            ui.search = t;
            ui.scroll = 0.0;
            ui.hold = None;
            ui.rows.clear();
        }
        self.rebuild();
        self.invalidate();
    }

    // ================= кнопки, настройки =================
    fn on_button(&self, hwnd: HWND, b: Btn) {
        match b {
            Btn::RunTask => self.do_act(Act::RunTask),
            Btn::EndTask => self.do_act(Act::EndTask),
            Btn::Efficiency => self.do_act(Act::Efficiency),
            Btn::SvcStart => self.do_act(Act::SvcStart),
            Btn::SvcStop => self.do_act(Act::SvcStop),
            Btn::StartEnable => self.do_act(Act::StartEnable),
            Btn::StartDisable => self.do_act(Act::StartDisable),
            Btn::RuleDelete => self.do_act(Act::RuleDelete),
            Btn::BoostOn => self.do_act(Act::BoostOn),
            Btn::BoostOff => self.do_act(Act::BoostOff),
            Btn::More => {
                let items = self.more_menu();
                let r = self.ui.borrow().lay.as_ref().and_then(|l| l.buttons.iter().find(|x| x.1 == Btn::More).map(|x| x.0));
                if let Some(r) = r {
                    let (x, y) = self.to_screen(hwnd, r.r - 220, r.b + 2);
                    if let Some(a) = self.show_menu(hwnd, &items, x, y) {
                        self.do_act(a);
                    }
                }
            }
        }
    }

    fn on_setting(&self, i: usize, x: i32) {
        let id = self.ui.borrow().lay.as_ref().and_then(|l| l.setting_cards.get(i).map(|c| (c.1, c.0)));
        let Some((id, r)) = id else { return };
        match id {
            SettingId::Theme => {
                let ctl_l = r.r - (200.0 * self.scale) as i32;
                let seg = ((x - ctl_l) / (((200.0 * self.scale) as i32 - (16.0 * self.scale) as i32) / 3).max(1)).clamp(0, 2);
                self.do_act(Act::SetTheme(seg as u8));
            }
            SettingId::Tray => self.do_act(Act::ToggleTray),
            SettingId::Autostart => self.do_act(Act::ToggleAutostart),
            SettingId::Etw => self.do_act(Act::ToggleEtw),
            SettingId::GpuTemp => self.do_act(Act::ToggleGpuTemp),
        }
    }

    // ================= меню =================
    fn selected_row(&self) -> Option<Row> {
        let ui = self.ui.borrow();
        ui.sel.as_ref().and_then(|k| ui.rows.iter().find(|r| &r.key == k).cloned())
    }

    fn row_menu(&self) -> Vec<MI> {
        let page = self.ui.borrow().page;
        match page {
            Page::Processes | Page::Users | Page::Details => {
                let mut v = vec![];
                if let Some(r) = self.selected_row() {
                    if r.expandable {
                        v.push(MI::Item(if r.expanded { t!("Свернуть", "Collapse", ja: "折りたたむ", pt: "Recolher", zh: "折叠", es: "Contraer", de: "Zuklappen", fr: "Réduire", tr: "Daralt", tw: "摺疊", ar: "طيّ", uk: "Згорнути", pl: "Zwiń") } else { t!("Развернуть", "Expand", ja: "展開", pt: "Expandir", zh: "展开", es: "Expandir", de: "Aufklappen", fr: "Développer", tr: "Genişlet", tw: "展開", ar: "توسيع", uk: "Розгорнути", pl: "Rozwiń") }, Act::Toggle));
                        v.push(MI::Sep);
                    }
                }
                v.extend([
                    MI::Item(t!("Снять задачу", "End task", ja: "タスクの終了", pt: "Finalizar tarefa", zh: "结束任务", es: "Finalizar tarea", de: "Task beenden", fr: "Terminer la tâche", tr: "Görevi sonlandır", tw: "結束工作", ar: "إنهاء المهمة", uk: "Зняти завдання", pl: "Zakończ zadanie"), Act::EndTask),
                    MI::Item(t!("Завершить дерево процессов", "End process tree", ja: "プロセス ツリーの終了", pt: "Finalizar árvore de processos", zh: "结束进程树", es: "Finalizar árbol de procesos", de: "Prozessstruktur beenden", fr: "Terminer l’arborescence des processus", tr: "İşlem ağacını sonlandır", tw: "結束處理程序樹狀目錄", ar: "إنهاء شجرة العمليات", uk: "Завершити дерево процесів", pl: "Zakończ drzewo procesów"), Act::EndTree),
                    MI::Item(t!("Режим эффективности", "Efficiency mode", ja: "効率モード", pt: "Modo de eficiência", zh: "能效模式", es: "Modo de eficiencia", de: "Effizienzmodus", fr: "Mode d’efficacité", tr: "Verimlilik modu", tw: "效率模式", ar: "وضع الكفاءة", uk: "Режим ефективності", pl: "Tryb wydajności"), Act::Efficiency),
                    MI::Item(t!("Приостановить", "Suspend", ja: "中断", pt: "Suspender", zh: "挂起", es: "Suspender", de: "Anhalten", fr: "Suspendre", tr: "Askıya al", tw: "暫停", ar: "تعليق", uk: "Призупинити", pl: "Wstrzymaj"), Act::Suspend(true)),
                    MI::Item(t!("Возобновить", "Resume", ja: "再開", pt: "Retomar", zh: "继续", es: "Reanudar", de: "Fortsetzen", fr: "Reprendre", tr: "Devam ettir", tw: "繼續", ar: "استئناف", uk: "Продовжити", pl: "Wznów"), Act::Suspend(false)),
                    MI::Sep,
                    MI::Sub(t!("Приоритет", "Priority", ja: "優先度", pt: "Prioridade", zh: "优先级", es: "Prioridad", de: "Priorität", fr: "Priorité", tr: "Öncelik", tw: "優先順序", ar: "الأولوية", uk: "Пріоритет", pl: "Priorytet"), sys::PRIORITIES.iter().map(|p| MI::Item(p.0, Act::Prio(p.1))).collect()),
                    MI::Sub(t!("Ядра процессора", "CPU cores", ja: "CPU コア", pt: "Núcleos da CPU", zh: "CPU 核心", es: "Núcleos de CPU", de: "CPU-Kerne", fr: "Cœurs du processeur", tr: "CPU çekirdekleri", tw: "CPU 核心", ar: "أنوية CPU", uk: "Ядра процесора", pl: "Rdzenie procesora"), vec![MI::Item(t!("Все ядра", "All cores", ja: "すべてのコア", pt: "Todos os núcleos", zh: "所有核心", es: "Todos los núcleos", de: "Alle Kerne", fr: "Tous les cœurs", tr: "Tüm çekirdekler", tw: "所有核心", ar: "كل الأنوية", uk: "Усі ядра", pl: "Wszystkie rdzenie"), Act::Affinity(false)), MI::Item(t!("Только половина ядер", "Half of the cores only", ja: "コアの半分のみ", pt: "Apenas metade dos núcleos", zh: "仅一半核心", es: "Solo la mitad de los núcleos", de: "Nur die Hälfte der Kerne", fr: "La moitié des cœurs uniquement", tr: "Çekirdeklerin yalnızca yarısı", tw: "僅使用一半核心", ar: "نصف الأنوية فقط", uk: "Лише половина ядер", pl: "Tylko połowa rdzeni"), Act::Affinity(true))]),
                    MI::Sep,
                    MI::Item(t!("Открыть расположение файла", "Open file location", ja: "ファイルの場所を開く", pt: "Abrir local do arquivo", zh: "打开文件所在位置", es: "Abrir ubicación del archivo", de: "Dateispeicherort öffnen", fr: "Ouvrir l’emplacement du fichier", tr: "Dosya konumunu aç", tw: "開啟檔案位置", uk: "Відкрити розташування файлу", ar: "فتح موقع الملف", pl: "Otwórz lokalizację pliku"), Act::OpenDir),
                    MI::Item(t!("Копировать командную строку", "Copy command line", ja: "コマンド ラインをコピー", pt: "Copiar linha de comando", zh: "复制命令行", es: "Copiar línea de comandos", de: "Befehlszeile kopieren", fr: "Copier la ligne de commande", tr: "Komut satırını kopyala", tw: "複製命令列", ar: "نسخ سطر الأوامر", uk: "Копіювати командний рядок", pl: "Kopiuj wiersz polecenia"), Act::CopyCmd),
                    MI::Sep,
                    MI::Item(t!("Правило: понижать приоритет при ЦП > 25% дольше 60 с", "Rule: lower priority when CPU > 25% for over 60 s", ja: "ルール: CPU が 60 秒を超えて 25% を超えたら優先度を下げる", pt: "Regra: reduzir a prioridade quando a CPU > 25% por mais de 60 s", zh: "规则：CPU 超过 25% 持续 60 秒以上时降低优先级", es: "Regla: bajar la prioridad si la CPU supera el 25% durante más de 60 s", de: "Regel: Priorität senken, wenn CPU > 25 % länger als 60 s", fr: "Règle : réduire la priorité si le processeur dépasse 25 % pendant plus de 60 s", tr: "Kural: CPU 60 saniyeden uzun süre %25'i aşarsa önceliği düşür", tw: "規則：當 CPU > 25% 持續超過 60 秒時降低優先順序", ar: "قاعدة: خفض الأولوية عند CPU > 25% لأكثر من 60 s", uk: "Правило: знижувати пріоритет, якщо ЦП > 25% довше 60 с", pl: "Reguła: obniż priorytet, gdy CPU > 25% przez ponad 60 s"), Act::RuleLower),
                    MI::Item(t!("Правило: уведомлять при ЦП > 25% дольше 60 с", "Rule: notify when CPU > 25% for over 60 s", ja: "ルール: CPU が 60 秒を超えて 25% を超えたら通知する", pt: "Regra: avisar quando a CPU > 25% por mais de 60 s", zh: "规则：CPU 超过 25% 持续 60 秒以上时通知", es: "Regla: avisar si la CPU supera el 25% durante más de 60 s", de: "Regel: benachrichtigen, wenn CPU > 25 % länger als 60 s", fr: "Règle : avertir si le processeur dépasse 25 % pendant plus de 60 s", tr: "Kural: CPU 60 saniyeden uzun süre %25'i aşarsa bildir", tw: "規則：當 CPU > 25% 持續超過 60 秒時通知", ar: "قاعدة: الإشعار عند CPU > 25% لأكثر من 60 s", uk: "Правило: сповіщати, якщо ЦП > 25% довше 60 с", pl: "Reguła: powiadom, gdy CPU > 25% przez ponad 60 s"), Act::RuleNotify),
                ]);
                if self.selected_row().is_some_and(|r| priority_rule_name(&self.data.borrow().procs, &r.pids).is_some()) {
                    v.push(priority_rule_menu());
                }
                v
            }
            Page::Services => vec![MI::Item(t!("Запустить службу", "Start service", ja: "サービスを開始", pt: "Iniciar serviço", zh: "启动服务", es: "Iniciar servicio", de: "Dienst starten", fr: "Démarrer le service", tr: "Hizmeti başlat", tw: "啟動服務", ar: "بدء الخدمة", uk: "Запустити службу", pl: "Uruchom usługę"), Act::SvcStart), MI::Item(t!("Остановить службу", "Stop service", ja: "サービスを停止", pt: "Parar serviço", zh: "停止服务", es: "Detener servicio", de: "Dienst beenden", fr: "Arrêter le service", tr: "Hizmeti durdur", tw: "停止服務", ar: "إيقاف الخدمة", uk: "Зупинити службу", pl: "Zatrzymaj usługę"), Act::SvcStop)],
            Page::Startup => vec![MI::Item(t!("Включить", "Enable", ja: "有効にする", pt: "Ativar", zh: "启用", es: "Habilitar", de: "Aktivieren", fr: "Activer", tr: "Etkinleştir", tw: "啟用", ar: "تمكين", uk: "Увімкнути", pl: "Włącz"), Act::StartEnable), MI::Item(t!("Отключить", "Disable", ja: "無効にする", pt: "Desativar", zh: "禁用", es: "Deshabilitar", de: "Deaktivieren", fr: "Désactiver", tr: "Devre dışı bırak", tw: "停用", ar: "تعطيل", uk: "Вимкнути", pl: "Wyłącz"), Act::StartDisable), MI::Sep, MI::Item(t!("Открыть расположение файла", "Open file location", ja: "ファイルの場所を開く", pt: "Abrir local do arquivo", zh: "打开文件所在位置", es: "Abrir ubicación del archivo", de: "Dateispeicherort öffnen", fr: "Ouvrir l’emplacement du fichier", tr: "Dosya konumunu aç", tw: "開啟檔案位置", uk: "Відкрити розташування файлу", ar: "فتح موقع الملف", pl: "Otwórz lokalizację pliku"), Act::OpenDir)],
            Page::Rules => {
                let rule = self.selected_row().and_then(|r| r.key.parse::<usize>().ok())
                    .and_then(|i| self.data.borrow().rules.get(i).cloned());
                let enabled = rule.as_ref().is_some_and(|r| r.enabled);
                let mut items = vec![
                    MI::Check(t!("Включено", "Enabled", ja: "有効", pt: "Ativada", zh: "已启用", es: "Activada", de: "Aktiviert", fr: "Activée", tr: "Etkin", tw: "已啟用", ko: "사용", ar: "مفعّل", uk: "Увімкнено", pl: "Włączone"), Act::RuleToggle, enabled),
                    MI::Item(t!("Удалить правило", "Delete rule", ja: "ルールを削除", pt: "Excluir regra", zh: "删除规则", es: "Eliminar regla", de: "Regel löschen", fr: "Supprimer la règle", tr: "Kuralı sil", tw: "刪除規則", ar: "حذف القاعدة", uk: "Видалити правило", pl: "Usuń regułę"), Act::RuleDelete),
                ];
                if rule.is_some_and(|r| matches!(r.act, store::RuleAct::Priority(_))) {
                    items.insert(0, priority_rule_menu());
                }
                items
            }
            Page::Boost => vec![MI::Item(t!("Включить", "Enable", ja: "有効にする", pt: "Ativar", zh: "启用", es: "Habilitar", de: "Aktivieren", fr: "Activer", tr: "Etkinleştir", tw: "啟用", ar: "تمكين", uk: "Увімкнути", pl: "Włącz"), Act::BoostOn), MI::Item(t!("Выключить", "Disable", ja: "無効にする", pt: "Desativar", zh: "禁用", es: "Deshabilitar", de: "Deaktivieren", fr: "Désactiver", tr: "Devre dışı bırak", tw: "停用", ar: "تعطيل", uk: "Вимкнути", pl: "Wyłącz"), Act::BoostOff)],
            _ => vec![],
        }
    }

    fn more_menu(&self) -> Vec<MI> {
        let d = self.data.borrow();
        let mode = self.ui.borrow().theme_mode;
        vec![
            MI::Item(t!("Запустить новую задачу", "Run new task", ja: "新しいタスクの実行", pt: "Executar nova tarefa", zh: "运行新任务", es: "Ejecutar nueva tarea", de: "Neuen Task ausführen", fr: "Exécuter une nouvelle tâche", tr: "Yeni görev çalıştır", tw: "執行新工作", ar: "تشغيل مهمة جديدة", uk: "Запустити нове завдання", pl: "Uruchom nowe zadanie"), Act::RunTask),
            MI::Item(t!("Экспорт в CSV", "Export to CSV", ja: "CSV にエクスポート", pt: "Exportar para CSV", zh: "导出为 CSV", es: "Exportar a CSV", de: "Als CSV exportieren", fr: "Exporter au format CSV", tr: "CSV'ye aktar", tw: "匯出為 CSV", ar: "تصدير إلى CSV", uk: "Експорт у CSV", pl: "Eksportuj do CSV"), Act::Export),
            MI::Item(t!("Хранилище: анализ диска", "Storage: disk analysis"), Act::StoragePreview),
            MI::Sep,
            MI::Sub(shared_theme_label(), vec![MI::Check(t!("Светлая", "Light", ja: "ライト", pt: "Claro", zh: "浅色", es: "Claro", de: "Hell", fr: "Clair", tr: "Açık", tw: "淺色", uk: "Світла", ar: "فاتح", pl: "Jasny"), Act::SetTheme(0), mode == 0), MI::Check(t!("Тёмная", "Dark", ja: "ダーク", pt: "Escuro", zh: "深色", es: "Oscuro", de: "Dunkel", fr: "Sombre", tr: "Koyu", tw: "深色", uk: "Темна", ar: "داكن", pl: "Ciemny"), Act::SetTheme(1), mode == 1), MI::Check(t!("Системная", "System", ja: "システム", pt: "Sistema", zh: "系统", es: "Sistema", fr: "Système", tr: "Sistem", tw: "系統", ar: "النظام", uk: "Системна", pl: "Systemowy"), Act::SetTheme(2), mode == 2)]),
            MI::Item(t!("Параметры", "Settings", ja: "設定", pt: "Configurações", zh: "设置", es: "Configuración", de: "Einstellungen", fr: "Paramètres", tr: "Ayarlar", tw: "設定", ar: "الإعدادات", uk: "Параметри", pl: "Ustawienia"), Act::Go(Page::Settings)),
        ]
        .into_iter()
        .chain((!d.is_admin).then_some([MI::Sep, MI::Item(t!("Перезапустить от имени администратора", "Restart as administrator", ja: "管理者として再起動", pt: "Reiniciar como administrador", zh: "以管理员身份重启", es: "Reiniciar como administrador", de: "Als Administrator neu starten", fr: "Redémarrer en tant qu’administrateur", tr: "Yönetici olarak yeniden başlat", tw: "以系統管理員身分重新啟動", ar: "إعادة التشغيل كمسؤول", uk: "Перезапустити від імені адміністратора", pl: "Uruchom ponownie jako administrator"), Act::RelaunchAdmin)]).into_iter().flatten())
        .collect()
    }

    /// Меню по правой кнопке на странице «Производительность», как в диспетчере задач Windows.
    /// «Изменить график на» и «Показать время ядра» относятся только к ЦП.
    fn perf_menu(&self) -> Vec<MI> {
        let d = self.data.borrow();
        let cpu = self.ui.borrow().perf_sel == PerfKind::Cpu;
        let g = d.cfg.cpu_graph;
        let mut v: Vec<MI> = vec![];
        if cpu {
            v.push(MI::Sub(t!("Изменить график на", "Change graph to", ja: "グラフの変更", pt: "Alterar gráfico para", zh: "将图形更改为", es: "Cambiar gráfico a", de: "Diagramm ändern in", fr: "Modifier le graphique en", tr: "Grafiği şuna değiştir", tw: "變更圖表為", ar: "تغيير الرسم البياني إلى", uk: "Змінити графік на", pl: "Zmień wykres na"), vec![
                MI::Radio(t!("Общая загрузка", "Overall utilization", ja: "全体の使用率", pt: "Utilização geral", zh: "总体利用率", es: "Uso general", de: "Gesamtauslastung", fr: "Utilisation globale", tr: "Genel kullanım", tw: "整體使用率", ar: "الاستخدام الإجمالي", uk: "Загальне завантаження", pl: "Całkowite użycie"), Act::CpuGraph(0), g == 0),
                MI::Radio(t!("Логические процессоры", "Logical processors", ja: "論理プロセッサ", pt: "Processadores lógicos", zh: "逻辑处理器", es: "Procesadores lógicos", de: "Logische Prozessoren", fr: "Processeurs logiques", tr: "Mantıksal işlemciler", tw: "邏輯處理器", ar: "المعالجات المنطقية", uk: "Логічні процесори", pl: "Procesory logiczne"), Act::CpuGraph(1), g == 1),
                // вида по узлам NUMA пока нет: пункт серый на любой машине, а не включённый, но рисующий общую загрузку
                MI::Dim(t!("Узлы NUMA", "NUMA nodes", ja: "NUMA ノード", pt: "Nós NUMA", zh: "NUMA 节点", es: "Nodos NUMA", de: "NUMA-Knoten", fr: "Nœuds NUMA", tr: "NUMA düğümleri", tw: "NUMA 節點", ar: "عقد NUMA", uk: "Вузли NUMA", pl: "Węzły NUMA")),
            ]));
            v.push(MI::Check(t!("Показать время ядра", "Show kernel times", ja: "カーネル時間を表示", pt: "Mostrar tempos de kernel", zh: "显示内核时间", es: "Mostrar tiempos de kernel", de: "Kernelzeiten anzeigen", fr: "Afficher les temps du noyau", tr: "Çekirdek sürelerini göster", tw: "顯示核心時間", ar: "إظهار أوقات النواة", uk: "Показувати час ядра", pl: "Pokaż czasy jądra"), Act::ToggleKernelTimes, d.cfg.kernel_times));
            v.push(MI::Sep);
        }
        v.push(MI::Check(t!("Сводка графиков", "Graph summary view", ja: "グラフ概要ビュー", pt: "Exibição de resumo do gráfico", zh: "图表摘要视图", es: "Vista de resumen de gráficos", de: "Diagrammzusammenfassung", fr: "Vue résumée du graphique", tr: "Grafik özeti görünümü", tw: "圖表摘要檢視", ar: "عرض ملخص الرسم البياني", uk: "Зведений перегляд графіків", pl: "Podsumowanie wykresów"), Act::ToggleSummary, d.cfg.summary));
        v.push(MI::Sub(t!("Вид", "View", ja: "表示", pt: "Exibir", zh: "查看", es: "Ver", de: "Ansicht", fr: "Affichage", tr: "Görünüm", tw: "檢視", ar: "عرض", uk: "Вигляд", pl: "Widok"), vec![
            MI::Item(t!("Обновить сейчас", "Refresh now", ja: "今すぐ更新", pt: "Atualizar agora", zh: "立即刷新", es: "Actualizar ahora", de: "Jetzt aktualisieren", fr: "Actualiser maintenant", tr: "Şimdi yenile", tw: "立即重新整理", ar: "التحديث الآن", uk: "Оновити зараз", pl: "Odśwież teraz"), Act::RefreshNow),
            MI::Sub(t!("Частота обновления", "Update speed", ja: "更新頻度", pt: "Velocidade de atualização", zh: "更新速度", es: "Velocidad de actualización", de: "Aktualisierungsgeschwindigkeit", fr: "Vitesse de mise à jour", tr: "Güncelleme hızı", tw: "更新速度", ar: "سرعة التحديث", uk: "Частота оновлення", pl: "Szybkość aktualizacji"), vec![
                MI::Radio(t!("Высокая", "High", ja: "高", pt: "Alta", zh: "高", es: "Alta", de: "Hoch", fr: "Élevée", tr: "Yüksek", tw: "高", ar: "عالية", uk: "Висока"), Act::SetSpeed(0), d.cfg.speed == 0),
                MI::Radio(t!("Обычная", "Normal", ja: "標準", pt: "Normal", zh: "正常", es: "Normal", de: "Normal", fr: "Normale", tr: "Normal", tw: "一般", ar: "عادي", uk: "Звичайна"), Act::SetSpeed(1), d.cfg.speed == 1),
                MI::Radio(t!("Низкая", "Low", ja: "低", pt: "Baixa", zh: "低", es: "Baja", de: "Niedrig", fr: "Faible", tr: "Düşük", tw: "低", ar: "منخفضة", uk: "Низька"), Act::SetSpeed(2), d.cfg.speed == 2),
                MI::Radio(t!("Приостановлено", "Paused", ja: "一時停止", pt: "Pausado", zh: "已暂停", es: "En pausa", de: "Angehalten", fr: "Suspendu", tr: "Duraklatıldı", tw: "已暫停", ar: "متوقف مؤقتًا", uk: "Призупинено", pl: "Wstrzymane"), Act::SetSpeed(3), d.cfg.speed == 3),
            ]),
        ]));
        v.push(MI::Sep);
        v.push(MI::Item(t!("Копировать\tCtrl+C", "Copy\tCtrl+C", ja: "コピー\tCtrl+C", pt: "Copiar\tCtrl+C", zh: "复制\tCtrl+C", es: "Copiar\tCtrl+C", de: "Kopieren\tStrg+C", fr: "Copier\tCtrl+C", tr: "Kopyala\tCtrl+C", tw: "複製\tCtrl+C", uk: "Копіювати\tCtrl+C", ar: "نسخ\tCtrl+C", pl: "Kopiuj\tCtrl+C"), Act::CopyPerf));
        v
    }

    /// Текст выбранного ресурса для буфера обмена: заголовок, устройство, показатели и сведения.
    fn perf_text(&self) -> String {
        let d = self.data.borrow();
        let (sel, dark) = { let ui = self.ui.borrow(); (ui.perf_sel, ui.th.dark) };
        let items = perf_items(&d, dark);
        let Some(it) = items.iter().find(|i| i.kind == sel).or_else(|| items.first()) else { return String::new() };
        let mut out = it.big_title.clone();
        if !it.device.is_empty() {
            out += &format!("\t{}", it.device);
        }
        out.push('\n');
        for (k, v) in it.stats.iter().chain(it.facts.iter()) {
            // подписи кончаются на «:», «：» (китайский, японский) или « :» (французский)
            out += &format!("{}\t{}\n", k.trim_end_matches([':', '：']).trim_end(), v);
        }
        out
    }

    pub fn tray_menu(&self) -> Vec<MI> {
        let d = self.data.borrow();
        vec![
            MI::Item(t!("Показать окно", "Show window", ja: "ウィンドウを表示", pt: "Mostrar janela", zh: "显示窗口", es: "Mostrar ventana", de: "Fenster anzeigen", fr: "Afficher la fenêtre", tr: "Pencereyi göster", tw: "顯示視窗", ar: "إظهار النافذة", uk: "Показати вікно", pl: "Pokaż okno"), Act::ShowWindow),
            MI::Sep,
            MI::Check(t!("Закрытие окна сворачивает в трей", "Closing the window minimizes to tray", ja: "ウィンドウを閉じるとトレイに最小化", pt: "Fechar a janela minimiza para a bandeja", zh: "关闭窗口时最小化到托盘", es: "Cerrar la ventana la minimiza a la bandeja", de: "Beim Schließen des Fensters in den Infobereich minimieren", fr: "La fermeture de la fenêtre réduit l’application dans la zone de notification", tr: "Pencereyi kapatınca tepsiye küçült", tw: "關閉視窗時最小化至系統匣", ar: "إغلاق النافذة يصغّرها إلى علبة النظام", uk: "Закриття вікна згортає його в трей", pl: "Zamknięcie okna minimalizuje do zasobnika"), Act::ToggleTray, d.cfg.to_tray),
            MI::Check(t!("Запускать при входе в Windows", "Start with Windows", ja: "Windows と同時に起動", pt: "Iniciar com o Windows", zh: "随 Windows 启动", es: "Iniciar con Windows", de: "Mit Windows starten", fr: "Démarrer avec Windows", tr: "Windows ile başlat", tw: "隨 Windows 啟動", ar: "البدء مع Windows", uk: "Запускати під час входу в Windows", pl: "Uruchamiaj z Windows"), Act::ToggleAutostart, startup::self_autostart()),
            MI::Check(t!("Сеть по процессам (ETW, администратор)", "Per-process network (ETW, administrator)", ja: "プロセスごとのネットワーク (ETW、管理者)", pt: "Rede por processo (ETW, administrador)", zh: "按进程统计网络（ETW，管理员）", es: "Red por proceso (ETW, administrador)", de: "Netzwerk pro Prozess (ETW, Administrator)", fr: "Réseau par processus (ETW, administrateur)", tr: "İşlem başına ağ (ETW, yönetici)", tw: "個別處理程序網路流量（ETW，系統管理員）", ar: "شبكة كل عملية (ETW، المسؤول)", uk: "Мережа за процесами (ETW, адміністратор)", pl: "Sieć według procesów (ETW, administrator)"), Act::ToggleEtw, d.etw.is_some()),
            MI::Sep,
        ]
        .into_iter()
        .chain((!d.is_admin).then_some(MI::Item(t!("Перезапустить от имени администратора", "Restart as administrator", ja: "管理者として再起動", pt: "Reiniciar como administrador", zh: "以管理员身份重启", es: "Reiniciar como administrador", de: "Als Administrator neu starten", fr: "Redémarrer en tant qu’administrateur", tr: "Yönetici olarak yeniden başlat", tw: "以系統管理員身分重新啟動", ar: "إعادة التشغيل كمسؤول", uk: "Перезапустити від імені адміністратора", pl: "Uruchom ponownie jako administrator"), Act::RelaunchAdmin)))
        .chain([MI::Item(t!("Выход", "Exit", ja: "終了", pt: "Sair", zh: "退出", es: "Salir", de: "Beenden", fr: "Quitter", tr: "Çıkış", tw: "結束", ar: "خروج", pl: "Zakończ"), Act::Exit)])
        .collect()
    }

    pub fn show_menu(&self, hwnd: HWND, items: &[MI], x: i32, y: i32) -> Option<Act> {
        if items.is_empty() {
            return None;
        }
        set_menu_theme(self.ui.borrow().th.dark);
        let mut acts: Vec<Act> = vec![];
        let menu = build_menu(items, &mut acts);
        let id = unsafe {
            SetForegroundWindow(hwnd);
            TrackPopupMenuEx(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, x, y, hwnd, null_mut())
        };
        unsafe { DestroyMenu(menu) };
        (id > 0).then(|| acts[id as usize - 1])
    }

    // ================= действия =================
    pub fn do_act(&self, act: Act) {
        match act {
            Act::ShowWindow => return self.show_window(),
            Act::StoragePreview => {
                let launched = std::env::current_exe().and_then(|exe|
                    std::process::Command::new(exe.with_file_name("rs-du.exe")).arg("--storage-preview").spawn());
                if let Err(e) = launched {
                    self.toast(&tf!("Не удалось открыть анализ диска: {e}", "Could not open disk analysis: {e}"));
                }
                return;
            }
            Act::Exit => return self.quit(),
            Act::RelaunchAdmin => {
                self.save_settings(); // the new instance reads them at start: same page, same columns
                if sys::relaunch_as_admin("") {
                    return self.quit();
                }
                return self.toast(t!("Запуск от имени администратора отменён", "Running as administrator was cancelled", ja: "管理者としての実行がキャンセルされました", pt: "A execução como administrador foi cancelada", zh: "已取消以管理员身份运行", es: "Se canceló la ejecución como administrador", de: "Das Ausführen als Administrator wurde abgebrochen", fr: "Le lancement en tant qu’administrateur a été annulé", tr: "Yönetici olarak çalıştırma iptal edildi", tw: "已取消以系統管理員身分執行", ar: "أُلغي التشغيل كمسؤول", uk: "Запуск від імені адміністратора скасовано", pl: "Anulowano uruchamianie jako administrator"));
            }
            Act::Go(p) => return self.go_page(p),
            Act::RunTask => {
                // своё окно ввода: «Выполнить» проводника тянет за собой процесс explorer.exe,
                // который после закрытия диалога живёт ещё десятки секунд (время жизни COM-сервера)
                self.open_run_dialog();
                return;
            }
            Act::SetTheme(t) => {
                use winrust_common::style::{AppearanceMode, editor_appearance, try_set_appearance};
                let mut appearance = editor_appearance();
                appearance.mode = match t { 0 => AppearanceMode::Light, 1 => AppearanceMode::Dark, _ => AppearanceMode::System };
                if try_set_appearance(appearance).is_ok() { self.apply_theme(); } else {
                    self.toast(t!("Не удалось сохранить тему ElevenRust", "Could not save the ElevenRust theme", ja: "ElevenRust のテーマを保存できませんでした", pt: "Não foi possível salvar o tema ElevenRust", zh: "无法保存 ElevenRust 主题", cs: "Motiv ElevenRust se nepodařilo uložit", es: "No se pudo guardar el tema de ElevenRust", de: "ElevenRust-Design konnte nicht gespeichert werden", fr: "Impossible d’enregistrer le thème ElevenRust", tr: "ElevenRust teması kaydedilemedi", tw: "無法儲存 ElevenRust 佈景主題", ko: "ElevenRust 테마를 저장할 수 없습니다"));
                }
                return;
            }
            Act::ToggleTray => {
                let on = {
                    let mut d = self.data.borrow_mut();
                    d.cfg.to_tray = !d.cfg.to_tray;
                    d.cfg.tray_asked = true;
                    d.cfg.to_tray
                };
                self.toast(if on { t!("Закрытие окна будет сворачивать в трей", "Closing the window will minimize to tray", ja: "ウィンドウを閉じるとトレイに最小化されます", pt: "Fechar a janela vai minimizar para a bandeja", zh: "关闭窗口将最小化到托盘", es: "Cerrar la ventana la minimizará a la bandeja", de: "Beim Schließen wird das Fenster in den Infobereich minimiert", fr: "La fermeture de la fenêtre réduira l’application dans la zone de notification", tr: "Pencereyi kapatınca tepsiye küçülecek", tw: "關閉視窗時將最小化至系統匣", ar: "إغلاق النافذة سيصغّرها إلى علبة النظام", uk: "Закриття вікна згортатиме його в трей", pl: "Zamknięcie okna zminimalizuje program do zasobnika") } else { t!("Закрытие окна завершит программу", "Closing the window will quit the program", ja: "ウィンドウを閉じるとプログラムが終了します", pt: "Fechar a janela vai encerrar o programa", zh: "关闭窗口将退出程序", es: "Cerrar la ventana cerrará el programa", de: "Beim Schließen des Fensters wird das Programm beendet", fr: "La fermeture de la fenêtre quittera le programme", tr: "Pencereyi kapatınca programdan çıkılacak", tw: "關閉視窗時將結束程式", ar: "إغلاق النافذة سيُنهي البرنامج", uk: "Закриття вікна завершить роботу програми", pl: "Zamknięcie okna zakończy program") });
                self.save_settings();
                return;
            }
            Act::ToggleAutostart => {
                let want = !startup::self_autostart();
                let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
                let ok = startup::set_self_autostart(want, &exe);
                self.toast(match (ok, startup::self_autostart()) {
                    (true, true) => t!("Программа будет запускаться при входе в Windows (сразу в трей)", "The program will start with Windows (straight to the tray)", ja: "プログラムは Windows と同時に起動します (トレイに直接)", pt: "O programa vai iniciar com o Windows (direto na bandeja)", zh: "程序将随 Windows 启动（直接进托盘）", es: "El programa se iniciará con Windows (directo a la bandeja)", de: "Das Programm startet mit Windows (direkt im Infobereich)", fr: "Le programme démarrera avec Windows (directement dans la zone de notification)", tr: "Program Windows ile başlayacak (doğrudan tepsiye)", tw: "程式將隨 Windows 啟動（直接進入系統匣）", ar: "سيبدأ البرنامج مع Windows (مباشرة إلى علبة النظام)", uk: "Програма запускатиметься під час входу у Windows (одразу в трей)", pl: "Program będzie uruchamiał się z Windows (od razu w zasobniku)"),
                    (true, false) => t!("Автозапуск программы отключён", "Autostart is disabled", ja: "自動起動は無効です", pt: "A inicialização automática está desativada", zh: "已禁用自动启动", es: "El inicio automático está desactivado", de: "Autostart ist deaktiviert", fr: "Le démarrage automatique est désactivé", tr: "Otomatik başlatma kapalı", tw: "已停用自動啟動", ar: "بدء التشغيل التلقائي معطّل", uk: "Автозапуск програми вимкнено", pl: "Autostart jest wyłączony"),
                    _ => t!("Не удалось изменить автозапуск", "Could not change autostart", ja: "自動起動を変更できませんでした", pt: "Não foi possível alterar a inicialização automática", zh: "无法更改自动启动", es: "No se pudo cambiar el inicio automático", de: "Autostart konnte nicht geändert werden", fr: "Impossible de modifier le démarrage automatique", tr: "Otomatik başlatma değiştirilemedi", tw: "無法變更自動啟動設定", ar: "تعذّر تغيير بدء التشغيل التلقائي", uk: "Не вдалося змінити автозапуск", pl: "Nie udało się zmienić autostartu"),
                });
                return;
            }
            Act::ToggleEtw => {
                let msg = {
                    let mut d = self.data.borrow_mut();
                    if !d.is_admin {
                        t!("Сеть по процессам требует прав администратора — запустите программу от имени администратора", "Per-process network needs administrator rights - run the program as administrator", ja: "プロセスごとのネットワークには管理者権限が必要です。管理者として実行してください", pt: "A rede por processo exige direitos de administrador - execute o programa como administrador", zh: "按进程统计网络需要管理员权限——请以管理员身份运行程序", es: "La red por proceso necesita permisos de administrador: ejecuta el programa como administrador", de: "Netzwerk pro Prozess erfordert Administratorrechte - Programm als Administrator ausführen", fr: "Le réseau par processus nécessite les droits d’administrateur : exécutez le programme en tant qu’administrateur", tr: "İşlem başına ağ için yönetici izni gerekiyor; programı yönetici olarak aç", tw: "個別處理程序網路流量需要系統管理員權限——請以系統管理員身分執行程式", ar: "شبكة كل عملية تحتاج صلاحيات المسؤول - شغّل البرنامج كمسؤول", uk: "Мережа за процесами потребує прав адміністратора — запустіть програму від імені адміністратора", pl: "Sieć według procesów wymaga uprawnień administratora – uruchom program jako administrator").to_string()
                    } else if let Some(s) = d.etw.take() {
                        crate::net::stop(s);
                        d.net.clear();
                        d.cfg.etw = false;
                        t!("Сеть по процессам выключена", "Per-process network is off", ja: "プロセスごとのネットワークはオフです", pt: "A rede por processo está desligada", zh: "按进程统计网络已关闭", es: "La red por proceso está desactivada", de: "Netzwerk pro Prozess ist aus", fr: "Le réseau par processus est désactivé", tr: "İşlem başına ağ kapalı", tw: "已關閉個別處理程序網路流量", ar: "شبكة كل عملية متوقفة", uk: "Мережа за процесами вимкнена", pl: "Sieć według procesów jest wyłączona").into()
                    } else {
                        d.etw = crate::net::start();
                        d.cfg.etw = d.etw.is_some();
                        if d.etw.is_some() { t!("Сеть по процессам включена (колонка «Сеть»)", "Per-process network is on ('Network' column)", ja: "プロセスごとのネットワークはオンです (「ネットワーク」列)", pt: "A rede por processo está ligada (coluna 'Rede')", zh: "按进程统计网络已开启（「网络」列）", es: "La red por proceso está activada (columna «Red»)", de: "Netzwerk pro Prozess ist an (Spalte „Netzwerk“)", fr: "Le réseau par processus est activé (colonne « Réseau »)", tr: "İşlem başına ağ açık ('Ağ' sütunu)", tw: "已開啟個別處理程序網路流量（「網路」欄）", ar: "شبكة كل عملية تعمل (عمود 'الشبكة')", uk: "Мережа за процесами увімкнена (колонка «Мережа»)", pl: "Sieć według procesów jest włączona (kolumna „Sieć”)").into() } else { t!("Не удалось запустить ETW", "Could not start ETW", ja: "ETW を開始できませんでした", pt: "Não foi possível iniciar o ETW", zh: "无法启动 ETW", es: "No se pudo iniciar ETW", de: "ETW konnte nicht gestartet werden", fr: "Impossible de démarrer ETW", tr: "ETW başlatılamadı", tw: "無法啟動 ETW", ar: "تعذّر بدء ETW", uk: "Не вдалося запустити ETW", pl: "Nie udało się uruchomić ETW").into() }
                    }
                };
                self.toast(&msg);
                self.save_settings();
                return;
            }
            Act::ToggleGpuTemp => {
                let on = {
                    let mut d = self.data.borrow_mut();
                    d.cfg.gpu_temp_always = !d.cfg.gpu_temp_always;
                    d.cfg.gpu_temp_always
                };
                self.toast(if on { t!("Температура GPU читается постоянно", "GPU temperature is read continuously", ja: "GPU 温度を常時読み取ります", pt: "A temperatura da GPU é lida continuamente", zh: "正在持续读取 GPU 温度", es: "La temperatura de la GPU se lee todo el tiempo", de: "Die GPU-Temperatur wird fortlaufend gelesen", fr: "La température du GPU est lue en continu", tr: "GPU sıcaklığı sürekli okunuyor", tw: "正在持續讀取 GPU 溫度", ar: "تُقرأ حرارة GPU باستمرار", uk: "Температура GPU зчитується постійно", pl: "Temperatura GPU jest odczytywana stale") } else { t!("Температура GPU читается только на странице GPU", "GPU temperature is read only on the GPU page", ja: "GPU 温度は GPU ページでのみ読み取ります", pt: "A temperatura da GPU é lida só na página da GPU", zh: "仅在 GPU 页面读取 GPU 温度", es: "La temperatura de la GPU solo se lee en la página de la GPU", de: "Die GPU-Temperatur wird nur auf der GPU-Seite gelesen", fr: "La température du GPU est lue uniquement dans la page GPU", tr: "GPU sıcaklığı yalnızca GPU sayfasında okunuyor", tw: "僅在 GPU 頁面讀取 GPU 溫度", ar: "تُقرأ حرارة GPU في صفحة GPU فقط", uk: "Температура GPU зчитується лише на сторінці GPU", pl: "Temperatura GPU jest odczytywana tylko na stronie GPU") });
                self.save_settings();
                return;
            }
            Act::Export => return self.export(),
            Act::CpuGraph(v) => {
                self.data.borrow_mut().cfg.cpu_graph = v;
                let mut ui = self.ui.borrow_mut();
                ui.scroll = 0.0;
                ui.drag = None;
                drop(ui);
                self.save_settings();
                return self.invalidate();
            }
            Act::ToggleKernelTimes => {
                let mut d = self.data.borrow_mut();
                d.cfg.kernel_times = !d.cfg.kernel_times;
                drop(d);
                self.save_settings();
                return self.invalidate();
            }
            Act::ToggleSummary => {
                let mut d = self.data.borrow_mut();
                d.cfg.summary = !d.cfg.summary;
                drop(d);
                let mut ui = self.ui.borrow_mut();
                ui.lay = None; // раскладка другая: список ресурсов появляется или исчезает
                ui.scroll = 0.0;
                ui.drag = None;
                drop(ui);
                self.save_settings();
                return self.invalidate();
            }
            // целый такт, а не только сбор данных: и сообщения правил, и таблицы, и перерисовка (в том числе на паузе)
            Act::RefreshNow => return self.tick(),
            Act::SetSpeed(v) => {
                self.data.borrow_mut().cfg.speed = v;
                self.apply_speed();
                self.save_settings();
                return;
            }
            Act::CopyPerf => {
                let text = self.perf_text();
                nwg::Clipboard::set_data_text(&self.win, &text);
                return self.toast(t!("Скопировано", "Copied", ja: "コピーしました", pt: "Copiado", zh: "已复制", es: "Copiado", de: "Kopiert", fr: "Copié", tr: "Kopyalandı", tw: "已複製", ar: "نُسخ", uk: "Скопійовано", pl: "Skopiowano"));
            }
            _ => {}
        }
        let page = self.ui.borrow().page;
        let Some(row) = self.selected_row() else {
            self.toast(t!("Сначала выберите строку в списке", "Select a row in the list first", ja: "先にリストで行を選択してください", pt: "Selecione primeiro uma linha na lista", zh: "请先在列表中选择一行", es: "Primero selecciona una fila de la lista", de: "Wählen Sie zuerst eine Zeile in der Liste aus", fr: "Sélectionnez d’abord une ligne dans la liste", tr: "Önce listeden bir satır seç", tw: "請先在清單中選取一列", uk: "Спочатку виберіть рядок у списку", ar: "حدّد صفًا في القائمة أولًا", pl: "Najpierw zaznacz wiersz na liście"));
            return;
        };
        if act == Act::Toggle {
            return self.toggle_expand(&row.key);
        }
        match page {
            Page::Services => return self.act_service(&row, act),
            Page::Startup => return self.act_startup(&row, act),
            Page::Boost => return self.act_boost(&row, act),
            Page::Rules => {
                if let Ok(i) = row.key.parse::<usize>() {
                    let mut d = self.data.borrow_mut();
                    if i < d.rules.len() {
                        match act {
                            Act::RuleDelete => { d.rules.remove(i); }
                            Act::RuleToggle => { d.rules[i].enabled = !d.rules[i].enabled; }
                            Act::RulePriority(class) => {
                                let name = d.rules[i].proc.clone();
                                if !matches!(d.rules[i].act, store::RuleAct::Priority(_)) { return; }
                                let enabled = d.rules[i].enabled;
                                store::set_priority_rule(&mut d.rules, &name, class);
                                d.rules[i].enabled = enabled;
                            }
                            _ => return,
                        }
                        d.reset_rule_timers();
                    }
                }
                self.save_settings();
                self.rebuild();
                return;
            }
            _ => {}
        }
        self.act_process(&row, act);
    }

    fn act_process(&self, row: &Row, act: Act) {
        let mut pids: Vec<u32> = row.pids.iter().copied().filter(|&p| p != 0).collect();
        if pids.is_empty() {
            return;
        }
        if matches!(act, Act::EndTask | Act::EndTree | Act::Suspend(true)) {
            let d = self.data.borrow();
            let total = pids.len();
            pids.retain(|&p| d.sys.process(sysinfo::Pid::from_u32(p)).is_none_or(|x| !CRITICAL.contains(&x.name().to_string_lossy().to_lowercase().as_str())));
            if pids.len() < total {
                drop(d);
                self.toast(t!("Критичные системные процессы (csrss, lsass, smss и т.п.) защищены и пропущены", "Critical system processes (csrss, lsass, smss, etc.) are protected and skipped", ja: "重要なシステム プロセス (csrss、lsass、smss など) は保護されているためスキップされます", pt: "Processos críticos do sistema (csrss, lsass, smss etc.) são protegidos e ignorados", zh: "关键系统进程（csrss、lsass、smss 等）受保护，将被跳过", es: "Los procesos críticos del sistema (csrss, lsass, smss, etc.) están protegidos y se omiten", de: "Kritische Systemprozesse (csrss, lsass, smss usw.) sind geschützt und werden übersprungen", fr: "Les processus système critiques (csrss, lsass, smss, etc.) sont protégés et ignorés", tr: "Kritik sistem işlemleri (csrss, lsass, smss vb.) korunur ve atlanır", tw: "關鍵系統處理程序（csrss、lsass、smss 等）受到保護，已予略過", ar: "عمليات النظام الحرجة (csrss, lsass, smss، إلخ) محمية ويُتخطاها", uk: "Критичні системні процеси (csrss, lsass, smss тощо) захищено та пропущено", pl: "Krytyczne procesy systemowe (csrss, lsass, smss itd.) są chronione i pomijane"));
                if pids.is_empty() {
                    return;
                }
            }
        }
        if (act == Act::EndTask && pids.len() > 1 || act == Act::EndTree) && !self.confirm(&tf!("Завершить процессов: {} (для дерева — вместе с потомками)?", "End {} processes (for a tree, together with their children)?", ja: "{} 個のプロセスを終了しますか (ツリーの場合は子プロセスも含む)?", pt: "Finalizar {} processos (no caso de árvore, junto com os filhos)?", zh: "结束 {} 个进程（若是进程树，将连同子进程一起结束）？", es: "¿Finalizar {} procesos (en un árbol, junto con sus procesos hijos)?", de: "{} Prozesse beenden (bei einer Struktur zusammen mit ihren untergeordneten Prozessen)?", fr: "Terminer {} processus (avec leurs enfants pour une arborescence) ?", tr: "{} işlem sonlandırılsın mı (ağaçsa alt işlemleriyle birlikte)?", tw: "確定要結束 {} 個處理程序（若為樹狀目錄，將連同子處理程序一併結束）？", ar: "إنهاء {} عملية (للشجرة، مع عملياتها الفرعية)؟", uk: "Завершити процесів: {} (для дерева — разом із дочірніми)?", pl: "Zakończyć procesy ({}) (w przypadku drzewa razem z procesami podrzędnymi)?", pids.len())) {
            return;
        }
        let report = |what: &str, ok: usize| {
            self.toast(&if ok == pids.len() { tf!("{what}: готово ({ok})", "{what}: done ({ok})", ja: "{what}: 完了 ({ok})", pt: "{what}: concluído ({ok})", zh: "{what}：完成（{ok}）", es: "{what}: listo ({ok})", de: "{what}: erledigt ({ok})", fr: "{what} : terminé ({ok})", tr: "{what}: tamamlandı ({ok})", tw: "{what}：已完成（{ok}）", ar: "{what}: تم ({ok})", uk: "{what}: готово ({ok})", pl: "{what}: gotowe ({ok})") } else { tf!("{what}: удалось {ok} из {} — для остальных нужны права администратора{}", "{what}: {ok} of {} succeeded - the rest need administrator rights{}", ja: "{what}: {} 件中 {ok} 件が成功しました。残りは管理者権限が必要です{}", pt: "{what}: {ok} de {} concluídos - o restante exige direitos de administrador{}", zh: "{what}：{ok} 个成功，共 {} 个——其余需要管理员权限{}", es: "{what}: {ok} de {} correctos; el resto necesita permisos de administrador{}", de: "{what}: {ok} von {} erfolgreich - für den Rest sind Administratorrechte nötig{}", fr: "{what} : {ok} sur {} ont réussi ; les autres nécessitent les droits d’administrateur{}", tr: "{what}: {ok} / {} başarılı; kalanlar için yönetici izni gerekiyor{}", tw: "{what}：已完成 {ok}/{} 個——其餘需要系統管理員權限{}", pids.len(), if self.data.borrow().is_admin { "" } else { t!(" (меню «…» → «Перезапустить от имени администратора»)", " (menu '…' → 'Restart as administrator')", ja: " (メニュー「…」→「管理者として再起動」)", pt: " (menu '…' → 'Reiniciar como administrador')", zh: " （菜单「…」→「以管理员身份重启」）", es: " (menú «…» → «Reiniciar como administrador»)", de: " (Menü „…“ → „Als Administrator neu starten“)", fr: " (menu « … » → « Redémarrer en tant qu’administrateur »)", tr: " (menü '…' → 'Yönetici olarak yeniden başlat')", tw: " （選單「…」→「以系統管理員身分重新啟動」）") }) });
        };
        match act {
            Act::EndTask => {
                let d = self.data.borrow();
                let ok = pids.iter().filter(|&&p| d.sys.process(sysinfo::Pid::from_u32(p)).is_some_and(|x| x.kill())).count();
                drop(d);
                report(t!("Завершение", "Ending", ja: "終了中", pt: "Finalizando", zh: "正在结束", es: "Finalizando", de: "Beenden", fr: "Arrêt en cours", tr: "Sonlandırılıyor", tw: "正在結束", uk: "Завершення", ar: "جارٍ الإنهاء", pl: "Kończenie"), ok);
            }
            Act::EndTree => {
                let d = self.data.borrow();
                let start = |p: u32| d.sys.process(sysinfo::Pid::from_u32(p)).map_or(0, |x| x.start_time());
                let parents = tree_parents(d.procs.iter().map(|p| (p.pid, p.ppid, p.name.as_str())), start);
                let all = descendants(&parents, &pids);
                let ok = all.iter().filter(|&&p| d.sys.process(sysinfo::Pid::from_u32(p)).is_some_and(|x| x.kill())).count();
                drop(d);
                self.toast(&tf!("Завершено {ok} из {} (с потомками)", "Ended {ok} of {} (with children)", ja: "{} 件中 {ok} 件を終了しました (子プロセス含む)", pt: "Finalizados {ok} de {} (com os filhos)", zh: "已结束 {ok} 个，共 {} 个（含子进程）", es: "Finalizados {ok} de {} (con sus hijos)", de: "{ok} von {} beendet (mit untergeordneten Prozessen)", fr: "{ok} sur {} terminés (avec les enfants)", tr: "{ok} / {} işlem sonlandırıldı (alt işlemleriyle)", tw: "已結束 {ok}/{} 個（含子處理程序）", uk: "Завершено {ok} із {} (із дочірніми)", ar: "أُنهيت {ok} من {} (مع الفرعية)", pl: "Zakończono {ok} z {} (z podrzędnymi)", all.len()));
            }
            Act::Prio(c) => report(t!("Приоритет", "Priority", ja: "優先度", pt: "Prioridade", zh: "优先级", es: "Prioridad", de: "Priorität", fr: "Priorité", tr: "Öncelik", tw: "優先順序", ar: "الأولوية", uk: "Пріоритет", pl: "Priorytet"), pids.iter().filter(|&&p| sys::set_priority(p, c)).count()),
            Act::Suspend(on) => {
                let ok: Vec<u32> = pids.iter().copied().filter(|&p| sys::suspend(p, on)).collect();
                {
                    let mut d = self.data.borrow_mut();
                    for p in &ok {
                        if on { d.suspended.insert(*p) } else { d.suspended.remove(p) };
                    }
                }
                report(if on { t!("Приостановка", "Suspending", ja: "中断中", pt: "Suspendendo", zh: "正在挂起", es: "Suspendiendo", de: "Anhalten", fr: "Suspension en cours", tr: "Askıya alınıyor", tw: "正在暫停", ar: "جارٍ التعليق", uk: "Призупинення", pl: "Wstrzymywanie") } else { t!("Возобновление", "Resuming", ja: "再開中", pt: "Retomando", zh: "正在继续", es: "Reanudando", de: "Fortsetzen", fr: "Reprise en cours", tr: "Devam ettiriliyor", tw: "正在繼續", ar: "جارٍ الاستئناف", uk: "Продовження", pl: "Wznawianie") }, ok.len());
            }
            Act::Efficiency => {
                let on = !pids.iter().all(|p| self.data.borrow().efficiency.contains(p));
                let ok: Vec<u32> = pids.iter().copied().filter(|&p| sys::set_efficiency(p, on)).collect();
                {
                    let mut d = self.data.borrow_mut();
                    for p in &ok {
                        if on { d.efficiency.insert(*p) } else { d.efficiency.remove(p) };
                    }
                }
                report(if on { t!("Режим эффективности включён", "Efficiency mode on", ja: "効率モードをオンにしました", pt: "Modo de eficiência ligado", zh: "能效模式已开启", es: "Modo de eficiencia activado", de: "Effizienzmodus an", fr: "Mode d’efficacité activé", tr: "Verimlilik modu açık", tw: "已開啟效率模式", ar: "وضع الكفاءة يعمل", uk: "Режим ефективності увімкнено", pl: "Tryb wydajności włączony") } else { t!("Режим эффективности выключен", "Efficiency mode off", ja: "効率モードをオフにしました", pt: "Modo de eficiência desligado", zh: "能效模式已关闭", es: "Modo de eficiencia desactivado", de: "Effizienzmodus aus", fr: "Mode d’efficacité désactivé", tr: "Verimlilik modu kapalı", tw: "已關閉效率模式", ar: "وضع الكفاءة متوقف", uk: "Режим ефективності вимкнено", pl: "Tryb wydajności wyłączony") }, ok.len());
            }
            Act::Affinity(half) => report(t!("Привязка к ядрам", "Core affinity", ja: "コア アフィニティ", pt: "Afinidade de núcleos", zh: "CPU 相关性", es: "Afinidad de núcleos", de: "Kernaffinität", fr: "Affinité des cœurs", tr: "Çekirdek ataması", tw: "核心親和性", ar: "تقارب الأنوية", uk: "Прив'язка до ядер", pl: "Koligacja rdzeni"), pids.iter().filter(|&&p| sys::set_affinity(p, half)).count()),
            Act::OpenDir => {
                let d = self.data.borrow();
                let path = pids.iter().find_map(|&p| d.procs.iter().find(|x| x.pid == p).and_then(|x| x.exe.clone()));
                drop(d);
                match path {
                    Some(p) => winrust_common::reveal(&p.replace("\\..\\", "\\")),
                    None => self.toast(t!("Путь к файлу недоступен (системный или защищённый процесс)", "File path unavailable (system or protected process)", ja: "ファイルのパスを取得できません (システムまたは保護されたプロセス)", pt: "Caminho do arquivo indisponível (processo do sistema ou protegido)", zh: "无法获取文件路径（系统进程或受保护进程）", es: "Ruta del archivo no disponible (proceso del sistema o protegido)", de: "Dateipfad nicht verfügbar (System- oder geschützter Prozess)", fr: "Chemin du fichier indisponible (processus système ou protégé)", tr: "Dosya yolu yok (sistem veya korumalı işlem)", tw: "無法取得檔案路徑（系統或受保護的處理程序）", ar: "مسار الملف غير متاح (عملية نظام أو محمية)", uk: "Шлях до файлу недоступний (системний або захищений процес)", pl: "Ścieżka pliku niedostępna (proces systemowy lub chroniony)")),
                }
            }
            Act::CopyCmd => {
                let d = self.data.borrow();
                let cmd = process_cmd(&d, pids[0]);
                drop(d);
                if cmd.is_empty() {
                    self.toast(t!("Командная строка недоступна для этого процесса", "Command line unavailable for this process", ja: "このプロセスのコマンド ラインを取得できません", pt: "Linha de comando indisponível para este processo", zh: "此进程无法获取命令行", es: "Línea de comandos no disponible para este proceso", de: "Befehlszeile für diesen Prozess nicht verfügbar", fr: "Ligne de commande indisponible pour ce processus", tr: "Bu işlemin komut satırı alınamıyor", tw: "無法取得此處理程序的命令列", ar: "سطر الأوامر غير متاح لهذه العملية", uk: "Командний рядок недоступний для цього процесу", pl: "Wiersz polecenia niedostępny dla tego procesu"));
                } else {
                    nwg::Clipboard::set_data_text(&self.win, &cmd);
                    self.toast(t!("Командная строка скопирована", "Command line copied", ja: "コマンド ラインをコピーしました", pt: "Linha de comando copiada", zh: "已复制命令行", es: "Línea de comandos copiada", de: "Befehlszeile kopiert", fr: "Ligne de commande copiée", tr: "Komut satırı kopyalandı", tw: "已複製命令列", ar: "نُسخ سطر الأوامر", uk: "Командний рядок скопійовано", pl: "Skopiowano wiersz polecenia"));
                }
            }
            Act::RulePriority(class) => {
                let mut d = self.data.borrow_mut();
                let Some(name) = priority_rule_name(&d.procs, &pids) else { return };
                store::set_priority_rule(&mut d.rules, &name, class);
                d.reset_rule_timers();
                drop(d);
                self.save_settings();
                self.toast(t!("Всегда использовать приоритет", "Always use priority", ja: "常に使用する優先度", pt: "Sempre usar prioridade", zh: "始终使用优先级", es: "Usar siempre la prioridad", de: "Priorität immer verwenden", fr: "Toujours utiliser la priorité", tr: "Her zaman bu önceliği kullan", tw: "一律使用優先順序", ko: "항상 우선순위 사용", ar: "استخدام الأولوية دائمًا", uk: "Завжди використовувати пріоритет", pl: "Zawsze używaj priorytetu"));
            }
            Act::RuleLower | Act::RuleNotify => {
                let name = {
                    let d = self.data.borrow();
                    d.procs.iter().find(|p| p.pid == pids[0]).map(|p| p.name.to_lowercase())
                };
                let Some(name) = name else { return };
                let act = if act == Act::RuleLower { store::RuleAct::Lower } else { store::RuleAct::Notify };
                let msg = {
                    let mut d = self.data.borrow_mut();
                    if d.rules.iter().any(|r| r.proc == name && r.act == act) {
                        t!("Такое правило уже есть (страница «Правила»)", "This rule already exists ('Rules' page)", ja: "このルールはすでに存在します (「ルール」ページ)", pt: "Esta regra já existe (página 'Regras')", zh: "该规则已存在（「规则」页面）", es: "Esta regla ya existe (página «Reglas»)", de: "Diese Regel gibt es bereits (Seite „Regeln“)", fr: "Cette règle existe déjà (page « Règles »)", tr: "Bu kural zaten var ('Kurallar' sayfası)", tw: "此規則已存在（「規則」頁面）", ar: "هذه القاعدة موجودة بالفعل (صفحة 'القواعد')", uk: "Таке правило вже існує (сторінка «Правила»)", pl: "Taka reguła już istnieje (strona „Reguły”)").to_string()
                    } else {
                        d.rules.push(store::Rule { proc: name.clone(), cpu: 25.0, secs: 60, act, hits: 0, enabled: true });
                        tf!("Правило добавлено: «{name}» — ЦП > 25% дольше 60 с", "Rule added: '{name}' - CPU > 25% for over 60 s", ja: "ルールを追加しました: '{name}' - CPU が 60 秒を超えて 25% 超", pt: "Regra adicionada: '{name}' - CPU > 25% por mais de 60 s", zh: "已添加规则：「{name}」——CPU 超过 25% 持续 60 秒以上", es: "Regla añadida: «{name}»: CPU > 25% durante más de 60 s", de: "Regel hinzugefügt: „{name}“ - CPU > 25 % länger als 60 s", fr: "Règle ajoutée : « {name} » — processeur > 25 % pendant plus de 60 s", tr: "Kural eklendi: '{name}' - CPU 60 saniyeden uzun süre %25'i aştı", tw: "已新增規則：「{name}」——CPU > 25% 持續超過 60 秒", ar: "أُضيفت القاعدة: '{name}' - CPU > 25% لأكثر من 60 s", uk: "Правило додано: «{name}» — ЦП > 25% довше 60 с", pl: "Dodano regułę: „{name}” – CPU > 25% przez ponad 60 s")
                    }
                };
                self.save_settings();
                self.toast(&msg);
            }
            _ => {}
        }
    }

    fn act_service(&self, row: &Row, act: Act) {
        let start = match act {
            Act::SvcStart => true,
            Act::SvcStop => false,
            _ => return,
        };
        let n = row.aux.clone();
        self.toast(&match sys::service_ctl(&n, start) {
            Ok(()) => tf!("Служба {n}: команда отправлена", "Service {n}: command sent", ja: "サービス {n}: コマンドを送信しました", pt: "Serviço {n}: comando enviado", zh: "服务 {n}：命令已发送", es: "Servicio {n}: orden enviada", de: "Dienst {n}: Befehl gesendet", fr: "Service {n} : commande envoyée", tr: "Hizmet {n}: komut gönderildi", tw: "服務 {n}：已傳送命令", ar: "الخدمة {n}: أُرسل الأمر", uk: "Служба {n}: команду надіслано", pl: "Usługa {n}: wysłano polecenie"),
            Err(5) => tf!("Служба {n}: отказано в доступе — запустите от администратора", "Service {n}: access denied - run as administrator", ja: "サービス {n}: アクセスが拒否されました。管理者として実行してください", pt: "Serviço {n}: acesso negado - execute como administrador", zh: "服务 {n}：拒绝访问——请以管理员身份运行", es: "Servicio {n}: acceso denegado; ejecuta como administrador", de: "Dienst {n}: Zugriff verweigert - als Administrator ausführen", fr: "Service {n} : accès refusé — exécutez en tant qu’administrateur", tr: "Hizmet {n}: erişim reddedildi; yönetici olarak aç", tw: "服務 {n}：存取被拒——請以系統管理員身分執行", ar: "الخدمة {n}: رُفض الوصول - شغّله كمسؤول", uk: "Служба {n}: відмовлено в доступі — запустіть від імені адміністратора", pl: "Usługa {n}: odmowa dostępu – uruchom jako administrator"),
            Err(e) => tf!("Служба {n}: ошибка Win32 {e}", "Service {n}: Win32 error {e}", ja: "サービス {n}: Win32 エラー {e}", pt: "Serviço {n}: erro Win32 {e}", zh: "服务 {n}：Win32 错误 {e}", es: "Servicio {n}: error de Win32 {e}", de: "Dienst {n}: Win32-Fehler {e}", fr: "Service {n} : erreur Win32 {e}", tr: "Hizmet {n}: Win32 hatası {e}", tw: "服務 {n}：Win32 錯誤 {e}", ar: "الخدمة {n}: خطأ Win32 {e}", uk: "Служба {n}: помилка Win32 {e}", pl: "Usługa {n}: błąd Win32 {e}"),
        });
    }

    fn act_startup(&self, row: &Row, act: Act) {
        let on = match act {
            Act::StartEnable => true,
            Act::StartDisable => false,
            Act::OpenDir => {
                if let Some(p) = &row.icon_path { winrust_common::reveal(p); }
                return;
            }
            _ => return,
        };
        let msg = {
            let d = self.data.borrow();
            match d.startup.iter().find(|s| s.key() == row.key) {
                Some(it) => match startup::set_enabled(it, on) {
                    Ok(()) => format!("«{}»: {}", it.name, if on { t!("включено", "enabled", ja: "有効", pt: "ativado", zh: "已启用", es: "habilitado", de: "aktiviert", fr: "activé", tr: "etkin", tw: "已啟用", ar: "مفعّل", uk: "увімкнено", pl: "włączone") } else { t!("отключено — не будет запускаться при входе в Windows", "disabled - will not start with Windows", ja: "無効 - Windows と同時に起動しません", pt: "desativado - não vai iniciar com o Windows", zh: "已禁用——不会随 Windows 启动", es: "deshabilitado: no se iniciará con Windows", de: "deaktiviert - startet nicht mit Windows", fr: "désactivé — ne démarrera pas avec Windows", tr: "devre dışı; Windows ile başlamayacak", tw: "已停用——不會隨 Windows 啟動", ar: "معطّل - لن يبدأ مع Windows", uk: "вимкнено — не запускатиметься під час входу до Windows", pl: "wyłączone – nie uruchomi się z Windows") }),
                    Err(5) => tf!("«{}»: нужны права администратора", "'{}': administrator rights needed", ja: "'{}': 管理者権限が必要です", pt: "'{}': direitos de administrador necessários", zh: "「{}」：需要管理员权限", es: "«{}»: se necesitan permisos de administrador", de: "„{}“: Administratorrechte erforderlich", fr: "« {} » : droits d’administrateur requis", tr: "'{}': yönetici izni gerekiyor", tw: "「{}」：需要系統管理員權限", ar: "'{}': يلزم صلاحيات المسؤول", uk: "«{}»: потрібні права адміністратора", pl: "„{}”: wymagane uprawnienia administratora", it.name),
                    Err(e) => tf!("«{}»: ошибка Win32 {e}", "'{}': Win32 error {e}", ja: "'{}': Win32 エラー {e}", pt: "'{}': erro Win32 {e}", zh: "「{}」：Win32 错误 {e}", es: "«{}»: error de Win32 {e}", de: "„{}“: Win32-Fehler {e}", fr: "« {} » : erreur Win32 {e}", tr: "'{}': Win32 hatası {e}", tw: "「{}」：Win32 錯誤 {e}", ar: "'{}': خطأ Win32 {e}", uk: "«{}»: помилка Win32 {e}", pl: "„{}”: błąd Win32 {e}", it.name),
                },
                None => return,
            }
        };
        self.data.borrow_mut().load_startup();
        self.rebuild();
        self.toast(&msg);
    }

    fn act_boost(&self, row: &Row, act: Act) {
        let on = match act {
            Act::BoostOn => true,
            Act::BoostOff => false,
            _ => return,
        };
        let Some(id) = crate::boost::Id::from_key(&row.key) else { return };
        if on && id == crate::boost::Id::Defender && !self.confirm(t!("Defender перестанет проверять кэши сборки и библиотеки игр (cargo, npm, pip, Steam, Epic…). Вредоносный файл в этих папках не будет найден при открытии. Включить?", "Defender will stop scanning build caches and game libraries (cargo, npm, pip, Steam, Epic…). A malicious file in those folders will not be caught when opened. Enable?", ja: "Defender はビルド キャッシュとゲーム ライブラリ (cargo、npm、pip、Steam、Epic…) のスキャンを停止します。これらのフォルダー内の悪意のあるファイルは、開いても検出されません。有効にしますか?", pt: "O Defender vai deixar de verificar caches de compilação e bibliotecas de jogos (cargo, npm, pip, Steam, Epic…). Um arquivo malicioso nessas pastas não será detectado ao ser aberto. Ativar?", zh: "Defender 将不再扫描编译缓存和游戏库（cargo、npm、pip、Steam、Epic…）。这些文件夹中的恶意文件在被打开时不会被拦截。要启用吗？", es: "Defender dejará de analizar las cachés de compilación y las bibliotecas de juegos (cargo, npm, pip, Steam, Epic…). Un archivo malicioso en esas carpetas no se detectará al abrirlo. ¿Activar?", de: "Defender prüft die Caches von Builds und Spielebibliotheken (cargo, npm, pip, Steam, Epic …) nicht mehr. Eine schädliche Datei in diesen Ordnern wird beim Öffnen nicht erkannt. Aktivieren?", fr: "Defender cessera d’analyser les caches de compilation et les bibliothèques de jeux (cargo, npm, pip, Steam, Epic…). Les fichiers malveillants présents dans ces dossiers ne seront pas détectés à leur ouverture. Activer ?", tr: "Defender derleme önbelleklerini ve oyun kitaplıklarını (cargo, npm, pip, Steam, Epic…) taramayı bırakacak. Bu klasörlerdeki kötü amaçlı dosyalar açıldığında yakalanmayabilir. Etkinleştirilsin mi?", tw: "Defender 將停止掃描建置快取與遊戲庫（cargo、npm、pip、Steam、Epic…）。開啟這些資料夾中的惡意檔案時將不會被攔截。確定要啟用嗎？")) {
            return;
        }
        if on && id == crate::boost::Id::Vbs && !self.confirm(t!("Безопасность на основе виртуализации и целостность памяти выключатся после перезагрузки: вредоносному драйверу будет проще попасть в ядро. Включить?", "Virtualization-based security and memory integrity turn off after a reboot: a malicious driver gets into the kernel more easily. Turn on?", ja: "再起動後に仮想化ベースのセキュリティとメモリ整合性がオフになり、悪意のあるドライバーがカーネルに入り込みやすくなります。有効にしますか?", pt: "A segurança baseada em virtualização e a integridade de memória serão desligadas após reiniciar: um driver malicioso entra no kernel com mais facilidade. Ativar?", zh: "重启后将关闭基于虚拟化的安全性和内存完整性：恶意驱动更容易进入内核。要开启吗？", es: "La seguridad basada en virtualización y la integridad de memoria se desactivan tras reiniciar: un controlador malicioso entra en el kernel con más facilidad. ¿Activar?", de: "Die virtualisierungsbasierte Sicherheit und die Speicherintegrität werden nach einem Neustart ausgeschaltet: Ein schädlicher Treiber gelangt leichter in den Kernel. Einschalten?", fr: "La sécurité basée sur la virtualisation et l’intégrité de la mémoire seront désactivées après un redémarrage : un pilote malveillant pourra plus facilement accéder au noyau. Activer ?", tr: "Sanallaştırma tabanlı güvenlik ve bellek bütünlüğü yeniden başlatınca kapanır; kötü amaçlı sürücülerin çekirdeğe erişmesi kolaylaşır. Etkinleştirilsin mi?", tw: "重新啟動後將關閉虛擬化型安全性與記憶體完整性：惡意驅動程式將更容易進入核心。確定要開啟嗎？", ar: "ينطفئ الأمان المستند إلى المحاكاة الافتراضية وسلامة الذاكرة بعد إعادة التشغيل: فيدخل برنامج تشغيل ضار إلى النواة بسهولة أكبر. التشغيل؟", uk: "Безпека на основі віртуалізації та цілісність пам'яті вимкнуться після перезавантаження: шкідливому драйверу буде простіше потрапити в ядро. Увімкнути?", pl: "Zabezpieczenia oparte na wirtualizacji i integralność pamięci wyłączą się po ponownym uruchomieniu: złośliwy sterownik łatwiej dostanie się do jądra. Włączyć?")) {
            return;
        }
        // донор токена для программ, которые профиль запустит обратно: sihost.exe работает в каждом сеансе без повышения
        let donors: Vec<u32> = self.data.borrow().procs.iter().filter(|p| p.name.eq_ignore_ascii_case("sihost.exe")).map(|p| p.pid).collect();
        match crate::boost::start(id, on, donors) {
            Ok(()) => self.toast(&tf!("{}: выполняется…", "{}: running…", ja: "{}: 実行中…", pt: "{}: executando…", zh: "{}：正在运行…", es: "{}: en curso…", de: "{}: wird ausgeführt …", fr: "{} : en cours d’exécution…", tr: "{}: çalışıyor…", tw: "{}：正在執行…", ar: "{}: يعمل…", uk: "{}: виконується…", pl: "{}: w toku…", id.title())),
            Err(e) => self.toast(&format!("{}: {e}", id.title())),
        }
        self.rebuild();
    }

    fn confirm(&self, text: &str) -> bool {
        let p = nwg::MessageParams { title: t!("Подтверждение", "Confirmation", ja: "確認", pt: "Confirmação", zh: "确认", es: "Confirmación", de: "Bestätigung", tr: "Onay", tw: "確認", ar: "التأكيد", uk: "Підтвердження", pl: "Potwierdzenie"), content: text, buttons: nwg::MessageButtons::YesNo, icons: nwg::MessageIcons::Warning };
        nwg::modal_message(&self.win, &p) == nwg::MessageChoice::Yes
    }

    fn export(&self) {
        let ui = self.ui.borrow();
        if !ui.has_table() {
            drop(ui);
            return self.toast(t!("На этой странице нечего экспортировать", "Nothing to export on this page", ja: "このページにはエクスポートするものがありません", pt: "Nada para exportar nesta página", zh: "此页面没有可导出的内容", es: "No hay nada que exportar en esta página", de: "Auf dieser Seite gibt es nichts zu exportieren", fr: "Rien à exporter sur cette page", tr: "Bu sayfada dışa aktarılacak bir şey yok", tw: "此頁面沒有可匯出的內容", ar: "لا شيء لتصديره في هذه الصفحة", uk: "На цій сторінці нічого експортувати", pl: "Na tej stronie nie ma czego eksportować"));
        }
        let esc = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
        let mut out = String::from("\u{feff}");
        let mut titles: Vec<_> = columns(ui.page).into_iter().enumerate().map(|(visual, c)| (column_slot(ui.page, visual), c.title)).collect();
        titles.sort_by_key(|(slot, _)| *slot);
        out += &titles.into_iter().map(|(_, title)| esc(title)).collect::<Vec<_>>().join(";");
        for r in ui.rows.iter().filter(|r| !r.header) {
            out += "\r\n";
            out += &r.cells.iter().map(|c| esc(c)).collect::<Vec<_>>().join(";");
        }
        let (y, mo, d, h, mi, s) = sys::local_time();
        let dir = std::env::var_os("USERPROFILE").map(std::path::PathBuf::from).unwrap_or_default().join("Desktop");
        let name = format!("rtaskmgr-{}-{y:04}{mo:02}{d:02}-{h:02}{mi:02}{s:02}.csv", page_title(ui.page));
        drop(ui); // the dialog pumps messages: nothing may stay borrowed
        let Some(path) = save_csv_as(self.win.handle.hwnd().unwrap_or(std::ptr::null_mut()) as _, &dir, &name) else { return };
        match std::fs::write(&path, out) {
            Ok(()) => self.toast(&tf!("Сохранено: {}", "Saved: {}", ja: "保存しました: {}", pt: "Salvo: {}", zh: "已保存：{}", es: "Guardado: {}", de: "Gespeichert: {}", fr: "Enregistré : {}", tr: "Kaydedildi: {}", tw: "已儲存：{}", ar: "حُفظ: {}", uk: "Збережено: {}", pl: "Zapisano: {}", path.display())),
            Err(e) => self.toast(&tf!("Не удалось сохранить CSV: {e}", "Could not save CSV: {e}", ja: "CSV を保存できませんでした: {e}", pt: "Não foi possível salvar o CSV: {e}", zh: "无法保存 CSV：{e}", es: "No se pudo guardar el CSV: {e}", de: "CSV konnte nicht gespeichert werden: {e}", fr: "Impossible d’enregistrer le CSV : {e}", tr: "CSV kaydedilemedi: {e}", tw: "無法儲存 CSV：{e}", ar: "تعذّر حفظ CSV: {e}", uk: "Не вдалося зберегти CSV: {e}", pl: "Nie udało się zapisać pliku CSV: {e}")),
        }
    }

    // ================= окно, тема, настройки =================
    pub fn apply_theme(&self) {
        use winrust_common::style::{self, AppearanceMode};
        let Ok(mut ui) = self.ui.try_borrow_mut() else {
            self.theme_refresh_pending.set(true);
            return;
        };
        // Old settings files can still contain a local theme; only the shared choice drives the UI.
        ui.theme_mode = match style::editor_appearance().mode { AppearanceMode::Light => 0, AppearanceMode::Dark => 1, _ => 2 };
        let th = palette_theme(!style::style().light(), style::pal());
        self.theme_refresh_pending.set(false);
        if self.edit_brush.get() != 0 && ui.th == th { return }
        ui.th = th;
        drop(ui);
        if let Some(h) = self.win.handle.hwnd() {
            sys::set_titlebar(h, th);
        }
        unsafe {
            let old = self.edit_brush.replace(winapi::um::wingdi::CreateSolidBrush(th.panel.c()) as isize);
            if old != 0 {
                winapi::um::wingdi::DeleteObject(old as _);
            }
        }
        set_menu_theme(th.dark);
        self.invalidate();
        for h in [self.search.handle.hwnd(), self.run_input.handle.hwnd()].into_iter().flatten() {
            unsafe { InvalidateRect(h, null(), 1) };
        }
    }

    /// Частота обновления из параметров — в таймер окна; «Приостановлено» просто останавливает его.
    #[allow(deprecated)]
    pub fn apply_speed(&self) {
        let speed = self.data.borrow().cfg.speed;
        self.timer.stop();
        if let Some(ms) = Self::speed_ms(speed) {
            self.data.borrow_mut().tick_ms = ms; // на паузе графики остаются в шаге последней частоты
            self.timer.set_interval(ms);
            self.timer.start();
        }
    }

    /// Период такта для частоты обновления; None — приостановлено.
    pub fn speed_ms(speed: u8) -> Option<u32> {
        match speed {
            0 => Some(500),
            2 => Some(4000),
            3 => None,
            _ => Some(1000),
        }
    }

    pub fn save_settings(&self) {
        let ui = self.ui.borrow();
        let mut d = self.data.borrow_mut();
        d.cfg.view = NAV.iter().position(|n| n.0 == ui.page).unwrap_or(0);
        let (sc, sd) = ui.sort_of(Page::Processes);
        d.cfg.sort = sc;
        d.cfg.desc = sd;
        d.cfg.rules = d.rules.clone();
        let (p, s) = (self.win.position(), self.win.size());
        if p.0 > -10000 && s.0 > 100 {
            d.cfg.pos = p;
            d.cfg.size = s;
        }
        store::save(&d.cfg);
    }

    pub fn show_window(&self) {
        self.apply_theme();
        self.win.set_visible(true);
        if let Some(h) = self.win.handle.hwnd() {
            unsafe {
                ShowWindow(h, SW_RESTORE);
                crate::single::ensure_on_screen(h);
                winrust_common::fg::force(h as _);
            }
        }
        // Show the last snapshot immediately. Duplicate activation does not need
        // a second full scan; the running timer services fresh visible windows.
        if self.last_tick.get().elapsed() >= Duration::from_millis(900)
            && let Some(h) = self.win.handle.hwnd()
        {
            crate::sample_after_frame(h, || self.tick());
            self.last_tick.set(Instant::now());
        }
    }

    /// The first close: keep running in the tray, or quit? `None` = cancelled, the window stays.
    pub fn ask_tray(&self) -> Option<bool> {
        let text = t!(
            "Оставить диспетчер задач работать в трее при закрытии окна?\n\nВ трее он продолжает собирать историю и применять правила. Изменить это можно в настройках или в меню значка в трее.",
            "Keep Task Manager running in the tray when you close the window?\n\nIn the tray it keeps collecting history and applying rules. You can change this later in Settings or in the tray icon's menu.",
            ja: "ウィンドウを閉じたときにタスク マネージャーをトレイで動作させたままにしますか?\n\nトレイでは履歴の収集とルールの適用を続けます。この設定は後で [設定] またはトレイ アイコンのメニューで変更できます。",
            pt: "Manter o Gerenciador de Tarefas em execução na bandeja ao fechar a janela?\n\nNa bandeja ele continua coletando o histórico e aplicando as regras. Você pode mudar isso depois em Configurações ou no menu do ícone da bandeja.",
            zh: "关闭窗口时让任务管理器继续在托盘中运行吗？\n\n在托盘中它会继续收集历史记录并执行规则。以后可以在设置或托盘图标的菜单中更改。", es: "¿Mantener el Administrador de tareas en la bandeja al cerrar la ventana?\n\nEn la bandeja sigue guardando el historial y aplicando las reglas. Puedes cambiarlo después en Configuración o en el menú del icono de la bandeja.", de: "Task-Manager im Infobereich weiterlaufen lassen, wenn Sie das Fenster schließen?\n\nIm Infobereich sammelt er weiter den Verlauf und wendet Regeln an. Sie können das später in den Einstellungen oder im Menü des Symbols im Infobereich ändern.", fr: "Garder le Gestionnaire des tâches actif dans la zone de notification après la fermeture de la fenêtre ?\n\nDans la zone de notification, il continue à collecter l’historique et à appliquer les règles. Vous pourrez modifier ce choix plus tard dans Paramètres ou dans le menu de l’icône de notification.", tr: "Pencereyi kapattığında Görev Yöneticisi tepside çalışmaya devam etsin mi?\n\nTepside geçmiş toplamayı ve kuralları uygulamayı sürdürür. Bunu sonra Ayarlar'dan veya tepsi simgesinin menüsünden değiştirebilirsin.", tw: "關閉視窗時，讓工作管理員繼續在系統匣中執行嗎？\n\n在系統匣中它會持續收集歷程記錄並套用規則。您之後可於「設定」或系統匣圖示的右鍵選單中變更此選項。", ar: "هل تبقي إدارة المهام تعمل في علبة النظام عند إغلاق النافذة؟\n\nفي علبة النظام تواصل جمع السجل وتطبيق القواعد. يمكنك تغيير هذا لاحقًا في الإعدادات أو في قائمة أيقونة علبة النظام.", uk: "Залишити Диспетчер завдань працювати в треї після закриття вікна?\n\nУ треї він продовжує збирати історію та застосовувати правила. Змінити це можна в параметрах або в меню значка в треї.", pl: "Czy po zamknięciu okna Menedżer zadań ma dalej działać w zasobniku?\n\nW zasobniku nadal zbiera historię i stosuje reguły. Możesz to później zmienić w Ustawieniach lub w menu ikony w zasobniku."
        );
        let title = t!("Диспетчер задач", "Task Manager", ja: "タスク マネージャー", pt: "Gerenciador de Tarefas", zh: "任务管理器", es: "Administrador de tareas", de: "Task-Manager", fr: "Gestionnaire des tâches", tr: "Görev Yöneticisi", tw: "工作管理員", ar: "إدارة المهام", uk: "Диспетчер завдань", pl: "Menedżer zadań");
        let w = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let h = self.win.handle.hwnd().unwrap_or(std::ptr::null_mut());
        let to_tray = match unsafe { MessageBoxW(h, w(text).as_ptr(), w(title).as_ptr(), MB_YESNOCANCEL | MB_ICONQUESTION) } {
            IDYES => true,
            IDNO => false,
            _ => return None,
        };
        {
            let mut d = self.data.borrow_mut();
            d.cfg.to_tray = to_tray;
            d.cfg.tray_asked = true;
        }
        Some(to_tray)
    }

    pub fn quit(&self) {
        self.save_settings();
        if let Some(s) = self.data.borrow_mut().etw.take() {
            crate::net::stop(s);
        }
        self.tray.set_visibility(false);
        nwg::stop_thread_dispatch();
    }
}

/// pid -> родитель только для настоящих и не критичных потомков: Windows переиспользует PID, поэтому «родитель»,
/// стартовавший позже процесса (или с неизвестным временем), ему не родитель. Завершать csrss и т.п. нельзя (BSOD).
fn tree_parents<'a>(procs: impl Iterator<Item = (u32, u32, &'a str)>, start: impl Fn(u32) -> u64) -> HashMap<u32, u32> {
    procs
        .filter(|&(pid, ppid, name)| start(ppid) != 0 && start(pid) >= start(ppid) && !CRITICAL.contains(&name.to_lowercase().as_str()))
        .map(|(pid, ppid, _)| (pid, ppid))
        .collect()
}

/// pid + все его потомки (по таблице pid -> родитель).
pub fn descendants(parent_of: &HashMap<u32, u32>, roots: &[u32]) -> Vec<u32> {
    let mut out: Vec<u32> = roots.to_vec();
    let mut i = 0;
    while i < out.len() {
        let cur = out[i];
        for (&pid, &par) in parent_of {
            if par == cur && !out.contains(&pid) {
                out.push(pid);
            }
        }
        i += 1;
    }
    out
}

fn build_menu(items: &[MI], acts: &mut Vec<Act>) -> HMENU {
    unsafe {
        let m = CreatePopupMenu();
        for it in items {
            match it {
                MI::Item(t, a) => {
                    acts.push(*a);
                    AppendMenuW(m, MF_STRING, acts.len(), wide(t).as_ptr());
                }
                MI::Check(t, a, on) => {
                    acts.push(*a);
                    AppendMenuW(m, MF_STRING | if *on { MF_CHECKED } else { 0 }, acts.len(), wide(t).as_ptr());
                }
                MI::Radio(t, a, on) => {
                    acts.push(*a);
                    let mut text = wide(t);
                    let mut mii: MENUITEMINFOW = std::mem::zeroed();
                    mii.cbSize = size_of::<MENUITEMINFOW>() as u32;
                    mii.fMask = MIIM_FTYPE | MIIM_STATE | MIIM_ID | MIIM_STRING;
                    mii.fType = MFT_STRING | MFT_RADIOCHECK;
                    mii.fState = if *on { MFS_CHECKED } else { 0 };
                    mii.wID = acts.len() as u32;
                    mii.dwTypeData = text.as_mut_ptr();
                    InsertMenuItemW(m, GetMenuItemCount(m) as u32, 1, &mii);
                }
                MI::Dim(t) => {
                    AppendMenuW(m, MF_STRING | MF_GRAYED, 0, wide(t).as_ptr());
                }
                MI::Sep => {
                    AppendMenuW(m, MF_SEPARATOR, 0, null());
                }
                MI::Sub(t, sub) => {
                    let h = build_menu(sub, acts);
                    AppendMenuW(m, MF_POPUP, h as usize, wide(t).as_ptr());
                }
            }
        }
        m
    }
}

/// Тёмные/светлые системные меню (недокументированные функции uxtheme: 135 — SetPreferredAppMode, 136 — FlushMenuThemes).
pub fn set_menu_theme(dark: bool) {
    use winapi::um::libloaderapi::{GetProcAddress, LoadLibraryW};
    unsafe {
        let lib = LoadLibraryW(wide("uxtheme.dll").as_ptr());
        if lib.is_null() {
            return;
        }
        let set = GetProcAddress(lib, 135 as *const i8);
        let flush = GetProcAddress(lib, 136 as *const i8);
        if !set.is_null() {
            let f: extern "system" fn(i32) -> i32 = std::mem::transmute(set);
            f(if dark { 2 } else { 3 }); // ForceDark / ForceLight
        }
        if !flush.is_null() {
            let f: extern "system" fn() = std::mem::transmute(flush);
            f();
        }
    }
}

// A process tree or user group can contain different executables. Such a
// selection must not silently create a rule for just its first process.
fn priority_rule_name(procs: &[Proc], pids: &[u32]) -> Option<String> {
    let names: HashSet<String> = pids.iter().map(|pid|
        procs.iter().find(|p| p.pid == *pid).map(|p| p.name.to_lowercase())
    ).collect::<Option<_>>()?;
    if names.len() != 1 { return None; }
    let name = names.into_iter().next()?;
    (!CRITICAL.contains(&name.as_str())).then_some(name)
}

fn priority_rule_menu() -> MI {
    MI::Sub(t!("Всегда использовать приоритет", "Always use priority", ja: "常に使用する優先度", pt: "Sempre usar prioridade", zh: "始终使用优先级", es: "Usar siempre la prioridad", de: "Priorität immer verwenden", fr: "Toujours utiliser la priorité", tr: "Her zaman bu önceliği kullan", tw: "一律使用優先順序", ko: "항상 우선순위 사용", ar: "استخدام الأولوية دائمًا", uk: "Завжди використовувати пріоритет", pl: "Zawsze używaj priorytetu"), sys::PRIORITIES.iter().map(|p| MI::Item(p.0, Act::RulePriority(p.1))).collect())
}

/// "Save as" for a CSV export, starting on the Desktop; None when cancelled.
fn save_csv_as(owner: windows_sys::Win32::Foundation::HWND, dir: &std::path::Path, name: &str) -> Option<std::path::PathBuf> {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows_sys::Win32::UI::Controls::Dialogs::{GetSaveFileNameW, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW};
    let wide = |s: &std::ffi::OsStr| s.encode_wide().chain([0]).collect::<Vec<u16>>();
    let mut file = [0u16; 1024];
    for (to, c) in file.iter_mut().zip(name.encode_utf16().take(1023)) {
        *to = c;
    }
    let (dir, filter, ext) = (wide(dir.as_os_str()), wide("CSV\0*.csv\0".as_ref()), wide("csv".as_ref()));
    let mut o: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    o.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    (o.hwndOwner, o.lpstrFile, o.nMaxFile) = (owner, file.as_mut_ptr(), file.len() as u32);
    (o.lpstrInitialDir, o.lpstrFilter, o.lpstrDefExt) = (dir.as_ptr(), filter.as_ptr(), ext.as_ptr());
    o.Flags = OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
    if unsafe { GetSaveFileNameW(&mut o) } == 0 {
        return None;
    }
    let n = file.iter().position(|&c| c == 0).unwrap_or(0);
    Some(std::ffi::OsString::from_wide(&file[..n]).into())
}

#[cfg(test)]
mod tests {
    #[test]
    fn update_speed_matches_the_windows_choices() {
        use super::App;
        assert_eq!(App::speed_ms(0), Some(500)); // высокая
        assert_eq!(App::speed_ms(1), Some(1000)); // обычная
        assert_eq!(App::speed_ms(2), Some(4000)); // низкая
        assert_eq!(App::speed_ms(3), None); // приостановлено: такта нет вовсе
    }

    use super::*;

    #[test]
    fn process_header_reserves_distinct_hit_areas_at_every_width() {
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
            let px = |v: f64| (v * scale).round() as i32;
            for nav in [NAV_W, NAV_W_OPEN] {
                for width in [430.0, 620.0, 843.0, 900.0, 1000.0, 1100.0, 1500.0] {
                    // Russian-width labels and an intentionally longer localization. Zero is the More icon.
                    for labels in [[136.0, 92.0, 162.0, 0.0], [211.0, 171.0, 226.0, 0.0]] {
                        let labels = labels.map(px);
                        let layout = header_layout(px(nav), px(width), scale, px(157.0), true, &labels);
                        assert_eq!(layout.actions.len(), labels.len());
                        assert!(layout.search.w() >= px(160.0), "unusable search at {scale}x / {width}");
                        let items = [layout.title, layout.search].into_iter().chain(layout.actions).collect::<Vec<_>>();
                        for (i, r) in items.iter().enumerate() {
                            assert!(r.l >= layout.band.l && r.r <= layout.band.r && r.b <= layout.band.b, "item {i} outside header at {scale}x / {width}");
                            assert!(r.w() > 0 && r.h() > 0);
                            for (j, s) in items[..i].iter().enumerate() {
                                let gap = px(8.0);
                                assert!(r.r + gap <= s.l || s.r + gap <= r.l || r.b + gap <= s.t || s.b + gap <= r.t,
                                    "item {i} overlaps item {j} at {scale}x / {width} with nav={nav}");
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn header_uses_one_row_when_content_fits_and_wraps_in_action_order_when_it_does_not() {
        let widths = [130, 90, 170, 0];
        let compact = header_layout(220, 530, 1.0, 142, true, &widths);
        let normal = header_layout(220, 1680, 1.0, 142, true, &widths);
        assert_eq!(normal.band.h(), BAND_H as i32);
        assert!(normal.actions.iter().all(|a| a.t == normal.search.t));
        assert!(compact.band.h() > normal.band.h());
        assert!(compact.actions.iter().all(|a| a.t >= compact.search.b + 8));
        assert!(compact.actions.windows(2).all(|a| (a[0].t, a[0].l) < (a[1].t, a[1].l)));

        let no_search = header_layout(220, 843, 1.0, 192, false, &[134, 142]);
        assert_eq!(no_search.band.h(), BAND_H as i32);
        assert_eq!(no_search.search.w(), 0);
        assert!(no_search.title.r + 8 <= no_search.actions[0].l);
    }

    #[test]
    fn process_table_can_reach_its_final_column_and_clamps_on_resize() {
        let widths = [270, 112, 72, 84, 84, 84, 120, 84, 140];
        let content = widths.iter().sum::<i32>();
        for viewport in [624, 800, 1000, 1300] {
            let left = 220;
            let right = left + viewport;
            let bottom = R::new(left, 486, right, 500);
            let (start, initial) = table_hscroll(bottom, content, 0, 32);
            assert_eq!(start, 0);
            let (offset, at_end) = table_hscroll(bottom, content, i32::MAX, 32);
            assert_eq!(offset, (content - viewport).max(0));
            let columns = column_edges(left - offset, &widths);
            assert!(columns.last().copied().unwrap() <= right);
            if viewport < content {
                let initial = initial.unwrap();
                let at_end = at_end.unwrap();
                assert_eq!(initial.thumb.l, left);
                assert_eq!(at_end.thumb.r, right);
                assert_eq!(at_end.offset_at(i32::MIN), 0);
                assert_eq!(initial.offset_at(i32::MAX), offset);
                assert_eq!(column_at(&columns, right - 1), Some(widths.len() - 1));
            } else {
                assert!(initial.is_none() && at_end.is_none());
                assert_eq!(offset, 0);
            }
            assert!(columns.windows(2).zip(widths).all(|(edges, width)| edges[1] - edges[0] == width));
        }
    }

    #[test]
    fn priority_rule_selection_requires_one_noncritical_executable() {
        let proc = |pid, name: &str| Proc {
            pid, ppid: 0, name: name.into(), exe: None, cpu: 0.0, avg: 0.0,
            mem: 0, commit: 0, disk: 0.0, net: 0.0, gpu: 0.0,
            reasons: vec![], title: None, user: String::new(),
        };
        let procs = vec![proc(1, "App.EXE"), proc(2, "app.exe"), proc(3, "other.exe"), proc(4, "LSASS.EXE")];
        assert_eq!(priority_rule_name(&procs, &[1, 2]).as_deref(), Some("app.exe"));
        assert_eq!(priority_rule_name(&procs, &[1, 3]), None);
        assert_eq!(priority_rule_name(&procs, &[1, 99]), None);
        assert_eq!(priority_rule_name(&procs, &[4]), None);
        assert_eq!(priority_rule_name(&procs, &[]), None);
    }

    #[test]
    fn end_tree_skips_critical_and_reused_parent_pids() {
        // 2 настоящий ребёнок 1; 3 старше «родителя» (PID переиспользован); 4 критичный, 5 под ним
        let procs = [(2, 1, "a.exe"), (3, 1, "old.exe"), (4, 1, "CSRSS.EXE"), (5, 4, "b.exe")];
        let start = |p: u32| match p { 1 => 100, 3 => 50, _ => 200 + p as u64 };
        let mut got = descendants(&tree_parents(procs.into_iter(), start), &[1]);
        got.sort();
        assert_eq!(got, vec![1, 2]);
    }

    #[test]
    fn descendants_collects_all_once() {
        let parents = HashMap::from([(2, 1), (3, 2), (4, 1), (9, 8)]);
        let mut got = descendants(&parents, &[1]);
        got.sort();
        assert_eq!(got, vec![1, 2, 3, 4]);
        assert_eq!(descendants(&parents, &[9]), vec![9]);
    }
}
