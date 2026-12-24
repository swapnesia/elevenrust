//! Separate notification center. It only consumes the existing Windows listener's cache and actions.
use super::*;
use super::draw::panel;

const WIDTH: i32 = 360;
const TOP: i32 = 67;
const ROW: i32 = 62;
const LAST: i32 = TOP + ROW * crate::notif::ROWS as i32;
const SETTINGS: Act = Act::Settings("ms-settings:notifications");
const PRIVACY: Act = Act::Settings("ms-settings:privacy-notifications");

pub(super) fn own_tool() -> Option<PathBuf> {
    let exe = PathBuf::from(std::env::var_os("ProgramFiles")?).join(r"wintools\wintools.exe");
    exe.is_file().then_some(exe)
}

thread_local! {
    // Clicks must resolve against the IDs that were drawn; the listener may update on its worker in between.
    static PAINTED_IDS: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
    static PAINTED_ACTIONS: Cell<[Option<Act>; 3]> = const { Cell::new([None; 3]) };
    static HAS_TOOL: Cell<bool> = const { Cell::new(false) };
    static PAGE: Cell<usize> = const { Cell::new(0) };
}

pub(super) fn reset() {
    PAINTED_IDS.with_borrow_mut(Vec::clear);
    PAINTED_ACTIONS.set([None; 3]);
    HAS_TOOL.set(own_tool().is_some()); // inspect once per opening, never on paint
    PAGE.set(0);
}

fn last_page(total: usize) -> usize { total.saturating_sub(1) / crate::notif::ROWS }

pub(super) fn turn(forward: bool) {
    let last = last_page(crate::notif::LIST.lock().unwrap().entries.len());
    PAGE.set(if forward { PAGE.get().saturating_add(1).min(last) } else { PAGE.get().saturating_sub(1).min(last) });
}

pub(super) fn size() -> (i32, i32) { (WIDTH, LAST + 82) }

fn row_top(index: usize) -> i32 { TOP + ROW * index as i32 }
fn row(w: i32, index: usize) -> RECT {
    let top = row_top(index);
    r(14, top, w - 14, top + ROW - 6)
}
fn dismiss(w: i32, index: usize) -> RECT {
    let top = row_top(index);
    r(w - 46, top + 14, w - 20, top + 40)
}
fn clear(w: i32) -> RECT { r(w - 107, 14, w - 14, 43) }
fn settings(w: i32) -> RECT { r(w - 166, LAST + 9, w - 14, LAST + 39) }
fn recovery(w: i32) -> RECT { r(32, 186, w - 32, 222) }
fn system_link(w: i32) -> RECT { r(12, LAST + 9, w - 172, LAST + 39) }
fn test_link(w: i32) -> RECT { r(w - 155, LAST + 43, w - 14, LAST + 72) }
fn page_button(w: i32, forward: bool) -> RECT {
    let right = if forward { w - 14 } else { w - 60 };
    r(right-42, 44, right, 66)
}

pub(super) fn rects(w: i32) -> Vec<(RECT, Act)> {
    let mut v = vec![(settings(w), SETTINGS)];
    let [body, footer, test] = PAINTED_ACTIONS.get();
    if let Some(a) = body { v.push((recovery(w), a)); }
    if let Some(a) = footer { v.push((system_link(w), a)); }
    if let Some(a) = test { v.push((test_link(w), a)); }
    let last = last_page(crate::notif::LIST.lock().unwrap().entries.len());
    if PAGE.get() > 0 { v.push((page_button(w,false), Act::NotePage(false))); }
    if PAGE.get() < last { v.push((page_button(w,true), Act::NotePage(true))); }
    PAINTED_IDS.with_borrow(|ids| {
        if !ids.is_empty() {
            v.push((clear(w), Act::NoteClear));
        }
        for (index, &id) in ids.iter().enumerate() {
            v.push((row(w, index), Act::NoteOpen(id)));
            v.push((dismiss(w, index), Act::Note(id)));
        }
    });
    v
}

pub(super) unsafe fn paint(dc: HDC, w: i32, [head, semi, small, _glyph, gs]: [HFONT; 5]) {
    let p = pal();
    let g = |a, rc: RECT, from, to, rad| glow(dc, rc.top * 4096 + rc.left + 1_000_000, OVER.get() == Some(a), rc, from, to, sc(rad));
    use crate::notif::Access;
    let (access, total, entries) = {
        let list = crate::notif::LIST.lock().unwrap();
        PAGE.set(PAGE.get().min(last_page(list.entries.len())));
        (list.access, (list.access == Access::Allowed).then_some(list.entries.len()),
            list.entries.iter().skip(PAGE.get()*crate::notif::ROWS).take(crate::notif::ROWS).cloned().collect::<Vec<_>>())
    };
    let has_tool = HAS_TOOL.get();
    let system = if system_switcher() { Some(Act::NoteNative) } else { has_tool.then_some(Act::NoteOwned) };
    let recovery_action = match access { Access::Ask => Some(Act::NoteRequest), Access::Denied => Some(PRIVACY), _ => None };
    PAINTED_ACTIONS.set([recovery_action, system, has_tool.then_some(Act::NoteTest)]);
    PAINTED_IDS.with_borrow_mut(|ids| {
        ids.clear();
        ids.extend(entries.iter().map(|n| n.id));
    });
    SelectObject(dc, head);
    text(dc, t!("Уведомления", "Notifications", ja: "通知", pt: "Notificações", zh: "通知", es: "Notificaciones", de: "Benachrichtigungen", fr: "Notifications", tr: "Bildirimler", tw: "通知", ko: "알림"),
        r(16, 11, w - 112, 37), p.text, DT_LEFT | DT_END_ELLIPSIS);
    SelectObject(dc, small);
    if let Some(count) = total.filter(|&c| c > 0) {
        let status = if count > entries.len() {
            let first = PAGE.get()*crate::notif::ROWS+1;
            tf!("{}–{} из {}", "{}–{} of {}", first, first+entries.len()-1, count)
        } else {
            tf!("Всего: {}", "Total: {}", ja: "合計: {}", pt: "Total: {}", zh: "共 {} 条", tw: "共 {} 則", count)
        };
        text(dc, &status, r(17, 38, w - 17, 59), p.dim, DT_LEFT);
        for forward in [false,true] {
            if (!forward && PAGE.get() == 0) || (forward && PAGE.get() >= last_page(count)) { continue }
            let rc = page_button(w, forward);
            g(Act::NotePage(forward), rc, p.bg, p.hover, 5);
            crate::status::chevron(dc, (rc.left+rc.right)/2, (rc.top+rc.bottom)/2, sc(4),
                if forward { 90.0 } else { 270.0 }, p.accent);
        }
        let c = clear(w);
        let background = mix(p.bg, p.text, 0.05);
        panel(dc, c, background, p.line, sc(6));
        g(Act::NoteClear, c, background, p.hover, 6);
        text(dc, t!("Очистить все", "Clear all", ja: "すべて消去", pt: "Limpar tudo", zh: "全部清除", tw: "全部清除"),
            c, p.text, DT_CENTER | DT_END_ELLIPSIS);
    } else {
        let (title, detail) = if access == Access::Allowed {
            (t!("Новых уведомлений нет", "No notifications", ja: "通知はありません", pt: "Sem notificações", zh: "没有通知", tw: "沒有通知"),
             t!("Новые сообщения появятся здесь", "New messages will appear here", ja: "新しい通知はここに表示されます", pt: "As mensagens aparecerão aqui", zh: "新消息将在此显示", tw: "新訊息會在此顯示"))
        } else {
            match access {
                Access::Ask => (t!("Нужен доступ к уведомлениям", "Allow notification access"),
                    t!("Windows запросит ваше разрешение.", "Windows will ask for your permission.")),
                Access::Denied => (t!("Доступ к истории отключён", "History access is off"),
                    t!("Разрешение можно изменить в Windows.", "Change the permission in Windows Settings.")),
                Access::Checking => (t!("Проверяем доступ…", "Checking access…"),
                    t!("Историю хранит Windows.", "Your notification history is stored by Windows.")),
                _ => (t!("История Windows недоступна", "Windows history is unavailable"),
                    if system_switcher() { t!("Откройте центр Windows, чтобы посмотреть историю.", "Open Windows Center to view your history.") }
                    else { t!("Эта сборка не может прочитать историю Windows.", "This build cannot read the Windows notification history.") }),
            }
        };
        crate::notif::bell(dc, r(0, 101, w, 128), sc(25), p.accent);
        SelectObject(dc, semi);
        text(dc, title, r(14, 131, w - 14, 154), p.text, DT_CENTER | DT_END_ELLIPSIS);
        SelectObject(dc, small);
        text(dc, detail, r(14, 157, w - 14, 180), p.dim, DT_CENTER | DT_END_ELLIPSIS);
        if let Some(a) = recovery_action {
            let c = recovery(w);
            let base = mix(p.bg, p.accent, 0.12);
            panel(dc, c, base, p.line, sc(6));
            g(a, c, base, p.hover, 6);
            let label = if a == Act::NoteRequest { t!("Разрешить доступ", "Allow access") }
                else { t!("Открыть настройки доступа", "Open privacy settings") };
            text(dc, label, c, p.text, DT_CENTER | DT_END_ELLIPSIS);
        }
    }
    for (index, n) in entries.iter().enumerate() {
        let top = row_top(index);
        let box_ = row(w, index);
        let base = mix(p.bg, p.text, 0.045);
        panel(dc, box_, base, p.line, sc(6));
        g(Act::NoteOpen(n.id), box_, base, p.hover, 6);
        let badge = r(21, top + 12, 49, top + 42);
        fill(dc, badge, mix(base, p.accent, 0.14), sc(6));
        crate::notif::bell(dc, badge, sc(16), p.accent);
        SelectObject(dc, semi);
        let app = if n.app.is_empty() { t!("Приложение", "App", ja: "アプリ", pt: "Aplicativo", zh: "应用", tw: "應用程式") } else { &n.app };
        text(dc, app, r(57, top + 5, w - 50, top + 26), p.text, DT_LEFT | DT_END_ELLIPSIS);
        SelectObject(dc, small);
        text(dc, &n.text, r(57, top + 28, w - 50, top + 48), p.dim, DT_LEFT | DT_END_ELLIPSIS);
        let x = dismiss(w, index);
        g(Act::Note(n.id), x, base, mix(base, p.text, 0.12), 6);
        SelectObject(dc, gs);
        text(dc, "\u{E711}", x, p.dim, DT_CENTER);
    }
    fill(dc, r(14, LAST + 2, w - 14, LAST + 3), p.line, 0);
    let footer = settings(w);
    g(SETTINGS, footer, p.bg, p.hover, 6);
    SelectObject(dc, small);
    if let Some(a) = system {
        let c = system_link(w);
        g(a, c, p.bg, p.hover, 6);
        let label = if a == Act::NoteNative { t!("Центр Windows", "Windows Center") }
            else { t!("Сообщения ElevenRust", "ElevenRust messages") };
        text(dc, label, c, p.accent, DT_CENTER | DT_END_ELLIPSIS);
    }
    text(dc, t!("Параметры уведомлений", "Notification settings", ja: "通知設定", pt: "Opções de notificação", zh: "通知设置", tw: "通知設定"),
        footer, p.accent, DT_CENTER | DT_END_ELLIPSIS);
    let label = if system_switcher() { t!("Баннеры приложений: Windows", "App banners: Windows") }
        else { t!("Без оболочки Windows", "No Windows shell") };
    text(dc, label, r(17, LAST + 43, w - 156, LAST + 72), p.dim, DT_LEFT | DT_END_ELLIPSIS);
    if has_tool {
        let c = test_link(w);
        g(Act::NoteTest, c, p.bg, p.hover, 6);
        text(dc, t!("Проверить баннер", "Test ElevenRust banner"), c, p.accent, DT_CENTER | DT_END_ELLIPSIS);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_49_entries_are_reachable_and_empty_is_still_page_zero() {
        for (total,last) in [(0,0), (1,0), (3,0), (4,1), (48,15), (49,16)] {
            assert_eq!(last_page(total),last);
        }
    }

    #[test]
    fn notification_header_rows_and_footer_are_disjoint() {
        assert!(row_top(0) > 43);
        for index in 0..crate::notif::ROWS {
            assert!(row_top(index) + ROW - 6 < row_top(index + 1));
        }
        assert_eq!(row_top(crate::notif::ROWS), LAST);
        assert!(LAST < size().1 - 39);
    }
}
