//! The newest events of any channel, filtered by level and text; the message of the selected one below.
//! A channel can be exported to .evtx, and cleared once its copy is saved.
use crate::{gui::*, utility_labels as labels};
#[path = "events_surface.rs"]
mod surface;
use std::cell::OnceCell;
use std::cell::{Cell, RefCell};
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::{FILETIME, SYSTEMTIME},
    System::{EventLog::*, Time::*},
};
use winrust_common::{t, tf};

const COUNT: usize = 1000; // shortcut: newest 1000 per log, add paging when someone needs older ones
const LOGS: [&str; 4] = ["System", "Application", "Security", "Setup"]; // first in the list, then every other channel
/// (label, the query) of the level box.
fn levels() -> [(&'static str, &'static str); 5] {
    [
        (labels::all_levels(), "*"),
        (labels::critical_errors(), "*[System[(Level=1 or Level=2)]]"),
        (labels::warnings(), "*[System[(Level=3)]]"),
        (labels::information(), "*[System[(Level=4 or Level=0)]]"),
        (labels::verbose(), "*[System[(Level=5)]]"),
    ]
}

struct Evt {
    h: EVT_HANDLE,
    provider: String,
    xml: String,
    severity: String,
    when: String,
    id: String,
    searchable: OnceCell<String>,
    readable: OnceCell<String>,
}

impl Evt {
    fn from_xml(h: EVT_HANDLE, xml: String) -> Self {
        let provider = field(&xml, "Provider", Some("Name")).unwrap_or("").to_owned();
        let severity = field(&xml, "Level", None).unwrap_or("0").to_owned();
        let when = local_time(field(&xml, "TimeCreated", Some("SystemTime")).unwrap_or(""));
        let id = field(&xml, "EventID", None).unwrap_or("").to_owned();
        Self { h, xml, provider, severity, when, id, searchable: OnceCell::new(), readable: OnceCell::new() }
    }

    fn name(&self) -> String {
        format!("{} · {} · {} · #{}", self.provider, level(&self.severity), self.when, self.id)
    }
}

impl Drop for Evt {
    fn drop(&mut self) {
        if self.h != 0 { unsafe { EvtClose(self.h) }; }
    }
}

thread_local! {
    static EVENTS: RefCell<Vec<Evt>> = const { RefCell::new(Vec::new()) };
    static CTL: Cell<[isize; 7]> = const { Cell::new([0; 7]) }; // channel, feed, detail, level, search, copy, XML
    static RAW: Cell<bool> = const { Cell::new(false) };
    static ROWS: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) }; // list row -> event
}

fn channels() -> Vec<String> {
    let mut all: Vec<String> = LOGS.iter().map(|s| s.to_string()).collect();
    let e = unsafe { EvtOpenChannelEnum(0, 0) };
    if e == 0 {
        return all;
    }
    let mut more = vec![];
    let mut b = [0u16; 512];
    let mut used = 0;
    while unsafe { EvtNextChannelPath(e, b.len() as u32, b.as_mut_ptr(), &mut used) } != 0 {
        let name = from_w(&b);
        if !LOGS.contains(&name.as_str()) {
            more.push(name);
        }
    }
    unsafe { EvtClose(e) };
    more.sort_by_key(|n| n.to_lowercase());
    all.extend(more);
    all
}

fn channel() -> String {
    text(ctl_h(0))
}

fn query() -> &'static str {
    levels()[send(ctl_h(3), CB_GETCURSEL, 0, 0).max(0) as usize].1
}

/// Fills the list with the loaded events that contain the search text in their source, id or data.
fn show() {
    let list = ctl_h(1);
    let needle = text(ctl_h(4)).to_lowercase();
    let previous = selection();
    let keys: Vec<(usize, String)> = EVENTS.with_borrow(|v| v.iter().enumerate()
        .filter(|(_, e)| needle.is_empty() || e.searchable.get_or_init(|| e.xml.to_lowercase()).contains(&needle))
        .map(|(i,e)| (i, e.name())).collect());
    send(list, WM_SETREDRAW, 0, 0);
    ROWS.set(Vec::new());
    send(list, LB_RESETCONTENT, 0, 0);
    let mut indices = Vec::with_capacity(keys.len());
    for (index, name) in keys {
        // Native strings are retained for UI Automation and type-to-select.
        if send(list, LB_ADDSTRING, 0, w(&name).as_ptr() as isize) >= 0 {
            indices.push(index);
        }
    }
    let sel = previous.and_then(|i| indices.iter().position(|&p| p == i)).unwrap_or(0);
    let empty = indices.is_empty();
    ROWS.set(indices);
    if !empty { send(list, LB_SETCURSEL, sel, 0); }
    send(list, WM_SETREDRAW, 1, 0);
    show_detail();
    surface::refresh_panels(unsafe { GetParent(list) });
}

fn selection() -> Option<usize> {
    let row = usize::try_from(send(ctl_h(1), LB_GETCURSEL, 0, 0)).ok()?;
    ROWS.with_borrow(|r| r.get(row).copied())
}

fn show_detail() {
    let item = selection().and_then(|i| EVENTS.with_borrow(|v| v.get(i).map(|e| {
        if RAW.get() { e.xml.clone() } else { e.readable.get_or_init(|| message(e)).clone() }
    })));
    let has = item.is_some();
    let txt = item.unwrap_or_else(|| labels::select_event_hint().to_owned());
    set_text(ctl_h(2), &txt.replace("\r\n", "\n").replace('\n', "\r\n"));
    send(ctl_h(2), EM_SETSEL, 0, 0);
    send(ctl_h(2), EM_LINESCROLL, 0, -send(ctl_h(2), EM_GETFIRSTVISIBLELINE, 0, 0));
    unsafe { EnableWindow(ctl_h(5), has as i32); EnableWindow(ctl_h(6), has as i32); }
    set_text(ctl_h(6), if RAW.get() { labels::text_label() } else { "XML" });
    surface::detail_scroll();
    unsafe { windows_sys::Win32::Graphics::Gdi::InvalidateRect(GetParent(ctl_h(2)),null(),0); }
}

fn copy_detail() {
    let h = ctl_h(2);
    let (mut start, mut end) = (0u32, 0u32);
    send(h, EM_GETSEL, &mut start as *mut _ as usize, &mut end as *mut _ as isize);
    send(h, EM_SETSEL, 0, -1);
    send(h, WM_COPY, 0, 0);
    send(h, EM_SETSEL, start as usize, end as isize);
}

/// Asks where to, then writes the channel (with the level filter) as .evtx. true = the file is written.
fn export(h: HWND, query: &str) -> bool {
    let Some(mut to) = save_file(h, "", "*.evtx|*.evtx|") else { return false };
    if to.extension().is_none() {
        to.set_extension("evtx");
    }
    // written beside the target first: a failed export must not cost an older file
    let mut tmp = to.clone().into_os_string();
    tmp.push(format!(".{}.evtx", std::process::id()));
    let log = channel();
    let ok = unsafe { EvtExportLog(0, w(&log).as_ptr(), w(query).as_ptr(), w(&tmp.to_string_lossy()).as_ptr(), EvtExportLogChannelPath) } != 0
        && std::fs::rename(&tmp, &to).is_ok();
    if !ok {
        let code = std::io::Error::last_os_error().raw_os_error().unwrap_or(0) as u32;
        let _ = std::fs::remove_file(&tmp);
        os_error(h, &log, code);
    }
    ok
}

fn clear_log(h: HWND) {
    let log = channel();
    let ask = tf!("Очистить журнал «{log}»? Сначала сохраните его копию: без неё журнал не очищается.", "Clear the '{log}' log? Save a copy first: without one it is not cleared.", tw: "要清除「{log}」記錄嗎？請先儲存複本：若未儲存複本，將不會清除記錄。", ar: "مسح سجل '{log}'؟ احفظ نسخة أولًا: دونها لن يُمسح.", uk: "Очистити журнал «{log}»? Спочатку збережіть його копію: без неї журнал не очищується.", pl: "Wyczyścić dziennik „{log}”? Najpierw zapisz kopię: bez niej nie zostanie wyczyszczony.");
    // the copy holds everything, whatever the level filter says
    if !confirm(h, &ask) || !export(h, "*") {
        return;
    }
    if unsafe { EvtClearLog(0, w(&log).as_ptr(), null(), 0) } == 0 {
        let code = std::io::Error::last_os_error().raw_os_error().unwrap_or(0) as u32;
        return os_error(h, &log, code);
    }
    load(h);
}

fn ctl_h(i: usize) -> HWND {
    CTL.get()[i] as HWND
}

/// The first `<tag ...>` element: its attribute `attr`, or its text when `attr` is None.
pub fn field<'a>(xml: &'a str, tag: &str, attr: Option<&str>) -> Option<&'a str> {
    let open = format!("<{tag}");
    let at = xml.match_indices(&open).map(|m| m.0 + open.len()).find(|&i| matches!(xml.as_bytes().get(i), Some(b' ' | b'\t' | b'\n' | b'\r' | b'>' | b'/')))?;
    let rest = &xml[at..];
    let end = rest.find('>')?;
    match attr {
        Some(a) => {
            let mut attrs=&rest[..end];
            while !attrs.trim_start().is_empty() {
                attrs=attrs.trim_start();
                let boundary=attrs.find(|c:char|c=='=' || c.is_ascii_whitespace())?;
                let name=&attrs[..boundary];
                attrs=attrs[boundary..].trim_start().strip_prefix('=')?.trim_start();
                let quote=attrs.chars().next()?;
                if quote!='\'' && quote!='"' {return None;}
                let (value,tail)=attrs[1..].split_once(quote)?;
                if name==a {return Some(value);}
                attrs=tail;
            }
            None
        }
        None => rest[end + 1..].split('<').next(),
    }
}

/// "2026-12-14T10:11:12.5Z" (UTC) -> local "2026-12-14 13:11:12".
fn local_time(s: &str) -> String {
    let n: Vec<u16> = s.split(['-', 'T', ':', '.', 'Z']).filter_map(|p| p.parse().ok()).take(6).collect();
    let [y, mo, d, h, mi, sec] = n[..] else { return s.to_string() };
    let utc = SYSTEMTIME { wYear: y, wMonth: mo, wDayOfWeek: 0, wDay: d, wHour: h, wMinute: mi, wSecond: sec, wMilliseconds: 0 };
    let (mut ft, mut l): (FILETIME, SYSTEMTIME) = unsafe { std::mem::zeroed() };
    unsafe {
        if SystemTimeToFileTime(&utc, &mut ft) == 0 || SystemTimeToTzSpecificLocalTime(null(), &utc, &mut l) == 0 {
            return s.to_string();
        }
    }
    format!("{}-{:02}-{:02} {:02}:{:02}:{:02}", l.wYear, l.wMonth, l.wDay, l.wHour, l.wMinute, l.wSecond)
}

fn level(n: &str) -> &'static str {
    match n {
        "1" => labels::critical(),
        "2" => labels::error(),
        "3" => labels::warning(),
        "5" => labels::verbose(),
        _ => labels::information(),
    }
}

fn render_xml(h: EVT_HANDLE) -> String {
    let (mut used, mut props) = (0, 0);
    unsafe {
        EvtRender(0, h, EvtRenderEventXml, 0, null_mut(), &mut used, &mut props);
        let mut b = vec![0u16; used as usize / 2 + 1];
        if EvtRender(0, h, EvtRenderEventXml, (b.len() * 2) as u32, b.as_mut_ptr().cast(), &mut used, &mut props) == 0 {
            return String::new();
        }
        from_w(&b)
    }
}

/// The publisher's text for the event; the raw XML when the publisher has none.
fn message(e: &Evt) -> String {
    if e.h == 0 { return e.xml.clone(); }
    unsafe {
        let meta = EvtOpenPublisherMetadata(0, w(&e.provider).as_ptr(), null(), 0, 0);
        if meta != 0 {
            let mut used = 0;
            EvtFormatMessage(meta, e.h, 0, 0, null(), EvtFormatMessageEvent, 0, null_mut(), &mut used);
            let mut b = vec![0u16; used as usize + 1];
            let ok = used > 0 && EvtFormatMessage(meta, e.h, 0, 0, null(), EvtFormatMessageEvent, b.len() as u32, b.as_mut_ptr(), &mut used) != 0;
            EvtClose(meta);
            if ok {
                return from_w(&b);
            }
        }
    }
    e.xml.clone()
}

fn load(h: HWND) {
    let log = channel();
    let log = log.as_str();
    ROWS.set(Vec::new());
    EVENTS.set(Vec::new());
    show();
    let q = unsafe { EvtQuery(0, w(log).as_ptr(), w(query()).as_ptr(), EvtQueryChannelPath | EvtQueryReverseDirection) };
    if q == 0 {
        let code = std::io::Error::last_os_error().raw_os_error().unwrap_or(0) as u32;
        return os_error(h, log, code); // Security needs administrator
    }
    let mut events = Vec::new();
    let mut batch = [0isize; 64];
    let mut n = 0;
    while events.len() < COUNT && unsafe { EvtNext(q, (COUNT - events.len()).min(batch.len()) as u32, batch.as_mut_ptr(), 2000, 0, &mut n) } != 0 {
        for &eh in &batch[..n as usize] {
            let xml = render_xml(eh);
            events.push(Evt::from_xml(eh, xml));
        }
    }
    unsafe { EvtClose(q) };
    EVENTS.set(events);
    show();
}

fn create_controls(h: HWND, names: Vec<String>) {
    let combo = ctl(h, "COMBOBOX", "", WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32, 0, 1);
    for l in names {
        send(combo, CB_ADDSTRING, 0, w(&l).as_ptr() as isize);
    }
    let level = ctl(h, "COMBOBOX", "", WS_TABSTOP | CBS_DROPDOWNLIST as u32, 0, 4);
    for (l, _) in levels() {
        send(level, CB_ADDSTRING, 0, w(l).as_ptr() as isize);
    }
    send(level, CB_SETCURSEL, 0, 0);
    let search = ctl(h, "EDIT", "", WS_TABSTOP | ES_AUTOHSCROLL as u32, 0, 5);
    send(search, EM_SETCUEBANNER, 0, w(labels::search_events_hint()).as_ptr() as isize);
    send(combo, CB_SETCURSEL, 0, 0);
    let list = ctl(h, "LISTBOX", labels::events(), WS_TABSTOP
        | (LBS_OWNERDRAWFIXED | LBS_HASSTRINGS | LBS_NOTIFY | LBS_NOINTEGRALHEIGHT) as u32, 0, 2);
    crate::list_rail::install(list);
    send(list, LB_SETITEMHEIGHT, 0, px(surface::ROW_H) as isize);
    let detail = ctl(h, "EDIT", "", WS_TABSTOP | (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32, 0, 3);
    let copy = ctl(h, "BUTTON", labels::copy(), WS_TABSTOP, 0, 8);
    let xml = ctl(h, "BUTTON", "XML", WS_TABSTOP, 0, 9);
    CTL.set([combo as isize, list as isize, detail as isize, level as isize, search as isize, copy as isize, xml as isize]);
    RAW.set(false);
    menu(h, &[(t!("Действие", "Action", tw: "動作", ar: "الإجراء", uk: "Дія", pl: "Akcja"), &[(2, t!("Обновить\tF5", "Refresh\tF5", tw: "重新整理\tF5", ar: "تحديث\tF5", uk: "Оновити\tF5", pl: "Odśwież\tF5")), (6, t!("Экспорт в .evtx…", "Export as .evtx…", tw: "匯出為 .evtx…", ar: "التصدير بصيغة .evtx…", uk: "Експорт у .evtx…", pl: "Eksportuj jako .evtx…")), (7, t!("Очистить журнал…", "Clear log…", tw: "清除記錄…", ar: "مسح السجل…", uk: "Очистити журнал…", pl: "Wyczyść dziennik…")), (3, t!("Перезапустить от администратора", "Restart as administrator", tw: "以系統管理員身分重新啟動", ar: "إعادة التشغيل كمسؤول", uk: "Перезапустити від адміністратора", pl: "Uruchom ponownie jako administrator"))])]);
    surface::attach(h);
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_CREATE => create_controls(h, channels()),
        WM_PAINT => surface::paint(h),
        WM_PRINTCLIENT => surface::render(h, wp as _),
        WM_SIZE => surface::layout(h),
        WM_GETMINMAXINFO if lp != 0 => {
            unsafe { (*(lp as *mut MINMAXINFO)).ptMinTrackSize=POINT {x:px(350),y:px(365)}; }
        }
        WM_KEYDOWN if wp == VK_TAB as usize => { unsafe { SetFocus(ctl_h(0)) }; }
        WM_CHAR if wp == VK_TAB as usize => {}

        WM_MEASUREITEM if lp != 0 && unsafe { (*(lp as *const MEASUREITEMSTRUCT)).CtlType } == ODT_LISTBOX => {
            unsafe { (*(lp as *mut MEASUREITEMSTRUCT)).itemHeight = px(surface::ROW_H) as u32 };
            return 1;
        }
        WM_DRAWITEM if lp != 0 && unsafe { (*(lp as *const DRAWITEMSTRUCT)).CtlType } == ODT_LISTBOX => {
            surface::row(unsafe { &*(lp as *const DRAWITEMSTRUCT) });
            return 1;
        }
        WM_COMMAND => {
            let (id, code) = (wp & 0xffff, (wp >> 16) as u32);
            match id {
                1 | 4 if lp != 0 && code == CBN_SELCHANGE => load(h),
                5 if lp != 0 && code == EN_CHANGE => show(),
                2 if lp != 0 && code == LBN_SELCHANGE => show_detail(),
                8 if lp != 0 && code == BN_CLICKED && selection().is_some() => copy_detail(),
                9 if lp != 0 && code == BN_CLICKED && selection().is_some() => { RAW.set(!RAW.get()); show_detail(); }
                10 if lp == 0 => { unsafe { SetFocus(ctl_h(4)) }; send(ctl_h(4), EM_SETSEL, 0, -1); }

                2 if lp == 0 => load(h),
                3 if lp == 0 => elevate(h, "events"),
                6 if lp == 0 => {
                    export(h, query());
                }
                7 if lp == 0 => clear_log(h),
                _ => {}
            }
        }
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ => return unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
    0
}

pub fn run() {
    let h = window("wintools-events", labels::event_viewer(), 900, 620, proc, MAIN, 0);
    send(ctl_h(0), CB_SETCURSEL, 0, 0);
    load(h);
    crate::gui::run(h, &[(false, VK_F5, 2), (true, 0x46, 10)]);
}

#[cfg(test)]
mod tests {
    use super::*;


    // No path from this window to EvtQuery, export, clearing, elevation or native log enumeration.
    unsafe extern "system" fn sample(h: HWND, msg:u32, wp:WPARAM, lp:LPARAM)->LRESULT {
        match msg {
            WM_CREATE => { create_controls(h, vec!["Application".into(),"System".into()]); 0 }
            WM_SIZE | WM_PAINT | WM_PRINTCLIENT | WM_MEASUREITEM | WM_DRAWITEM | WM_GETMINMAXINFO | WM_KEYDOWN => unsafe { proc(h,msg,wp,lp) },
            WM_COMMAND if lp!=0 && matches!(wp & 0xffff,2|5|9) => unsafe { proc(h,msg,wp,lp) },
            _ => unsafe { DefWindowProcW(h,msg,wp,lp) },
        }
    }

    #[test]
    #[ignore = "requires a Windows GUI session"]
    fn native_compact_event_workspace_with_synthetic_rows() {
        use crate::theme::fixture;
        let (width,height)=fixture::dimensions(544,500);
        let h=window("elevenrust-sample-events",labels::event_viewer(),width,height,sample,MAIN,0);
        crate::theme::attach(h);
        send(h, WM_SIZE, 0, 0);
        let rows=[
            ("4","09:42:18",t!("Служба рабочего стола", "Desktop service"),"102",t!("Рабочее пространство восстановлено. Параметры открытых окон загружены.", "Workspace restored. Window settings have been loaded.")),
            ("3","09:41:32",t!("Драйвер дисплея","Display adapter"),"87",t!("Время отклика дисплея превысило ожидаемое. Соединение восстановлено.", "The display took longer than expected to respond. Connection restored.")),
            ("4","09:39:07",t!("Диспетчер окон","Window manager"),"34",t!("Настройки масштаба применены.","Display scaling settings were applied.")),
            ("4","09:37:12",t!("Служба профилей","Profile service"),"120",t!("Профиль пользователя загружен.","The user profile was loaded.")),
            ("2","09:34:43",t!("Служба синхронизации","Sync service"),"212",t!("Запрос не выполнен. Следующая попытка запланирована.","The request failed. A retry has been scheduled.")),
            ("4","09:32:05",t!("Диспетчер сеансов","Session manager"),"66",t!("Локальный сеанс открыт.","A local session was started.")),
        ];
        let mock=rows.iter().map(|&(level,time,name,id,msg)| {
            let mut e=Evt::from_xml(0, format!("<Event><System><Provider Name='{name}'/><EventID>{id}</EventID><Level>{level}</Level></System><EventData>{msg}</EventData></Event>"));
            // The fixture's local times do not depend on the machine's UTC offset.
            e.when=format!("2026-12-18 {time}"); e.readable.set(msg.to_owned()).unwrap(); e
        }).collect();
        EVENTS.set(mock);
        show();
        assert_eq!(send(ctl_h(1),LB_GETCOUNT,0,0),6);
        assert_eq!(text(ctl_h(2)),rows[0].4);
        send(ctl_h(1), LB_SETCURSEL, 1, 0);
        send(h,WM_COMMAND,2|(LBN_SELCHANGE as usize)<<16,ctl_h(1) as isize);
        assert_eq!(text(ctl_h(2)),rows[1].4);
        send(h,WM_COMMAND,9,ctl_h(6) as isize);
        assert!(text(ctl_h(2)).contains("<EventID>87</EventID>"));
        send(h,WM_COMMAND,9,ctl_h(6) as isize);
        send(ctl_h(2), EM_SETSEL,0,4);
        assert_eq!(send(ctl_h(2),EM_GETSEL,0,0) as u32 >> 16,4);
        for (input,count) in [("zzz-absent",0),("212",1),("",6)] {
            set_text(ctl_h(4),input);
            assert_eq!(send(ctl_h(1),LB_GETCOUNT,0,0),count,"filter by {input:?}");
            if count==1 {assert_eq!(text(ctl_h(2)),rows[4].4);}
            if count==0 {assert_eq!(text(ctl_h(2)),labels::select_event_hint());}
        }
        send(ctl_h(1), LB_SETCURSEL,0,0); show_detail();
        // Both utilities use the same functional overflow rail, without native non-client gutters.
        assert_eq!(unsafe{GetWindowLongW(ctl_h(1),GWL_STYLE)} as u32 & WS_VSCROLL,0);
        let visible=(client(ctl_h(1)).1/px(surface::ROW_H)).max(1) as isize;
        let count=send(ctl_h(1),LB_GETCOUNT,0,0);
        if count>visible {
            send(ctl_h(1),WM_VSCROLL,SB_BOTTOM as usize,0);
            assert!(send(ctl_h(1),LB_GETTOPINDEX,0,0)>0);
            send(ctl_h(1),WM_VSCROLL,SB_TOP as usize,0);
            assert_eq!(send(ctl_h(1),LB_GETTOPINDEX,0,0),0);
        }
        assert_eq!(send(ctl_h(0), CB_GETCURSEL, 0, 0), 0);
        assert_eq!(send(ctl_h(3), CB_GETCURSEL, 0, 0), 0);
        fixture::assert_modern_surface(h,&[ctl_h(1),ctl_h(2)]);
        fixture::capture(h, |cx,cy,pixels| {
            assert!(cx>240 && cy>220 && pixels.len()==(cx*cy*4) as usize);
        });
        unsafe { DestroyWindow(h); }
    }

    #[test]
    fn reads_double_quoted_and_multiline_attributes(){
        assert_eq!(field("<Provider\n Prev=' Name=\"wrong\"' Name = \"Example\"/>","Provider",Some("Name")),Some("Example"));
        assert_eq!(field("<TimeCreated SystemTime=\"2026-12-18T09:42:18Z\"/>","TimeCreated",Some("SystemTime")),Some("2026-12-18T09:42:18Z"));
        assert_eq!(field("<Provider Name=broken/>","Provider",Some("Name")),None);
    }

    #[test]
    fn reads_fields_from_event_xml() {
        let x = "<Event><System><Provider Name='Service Control Manager' Guid='{1}'/><EventID Qualifiers='1'>7036</EventID><Level>4</Level></System></Event>";
        assert_eq!(field(x, "Provider", Some("Name")), Some("Service Control Manager"));
        assert_eq!(field(x, "EventID", None), Some("7036"));
        assert_eq!(field(x, "Level", None), Some("4"));
        assert_eq!(field(x, "Task", None), None);
    }
}
