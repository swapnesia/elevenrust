//! Separate notification center. It only consumes the existing Windows listener's cache and actions.
use super::*;
use super::draw::panel;

const WIDTH: i32 = 360;
use super::viewport::Notes;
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
    static PREVIEW_BLOCKED: Cell<bool> = const { Cell::new(false) };
    static HAS_TOOL: Cell<bool> = const { Cell::new(false) };
    static PAGE: Cell<usize> = const { Cell::new(0) };
    static PAINTED_PAGES: Cell<(usize, usize)> = const { Cell::new((0, 0)) };
}

pub(super) unsafe fn preview_blocked() { PREVIEW_BLOCKED.set(true); invalidate(); }

pub(super) fn reset() {
    PREVIEW_BLOCKED.set(false);
    PAINTED_IDS.with_borrow_mut(Vec::clear);
    PAINTED_ACTIONS.set([None; 3]);
    HAS_TOOL.set(own_tool().is_some()); // inspect once per opening, never on paint
    PAGE.set(0);
    PAINTED_PAGES.set((0, 0));
}

fn layout() -> Notes { Notes::new(room_h(), crate::notif::ROWS) }

fn last_page(total: usize, rows: usize) -> usize { total.saturating_sub(1) / rows }

pub(super) fn turn(forward: bool) {
    let last = last_page(crate::notif::LIST.lock().unwrap().entries.len(), layout().rows);
    PAGE.set(if forward { PAGE.get().saturating_add(1).min(last) } else { PAGE.get().saturating_sub(1).min(last) });
}

pub(super) fn size() -> (i32, i32) { (room_w(WIDTH), layout().height) }

fn row_top(l: &Notes, index: usize) -> i32 { l.list_top + l.row * index as i32 }
fn row(w: i32, l: &Notes, index: usize) -> RECT {
    let top = row_top(l, index);
    r(14, top, w - 14, top + (l.row - 6).max(1))
}
fn dismiss(w: i32, l: &Notes, index: usize) -> RECT {
    let top = row_top(l, index);
    let y = top + (l.row - 28).max(0) / 2;
    r(w - 46, y, w - 20, y + 26.min(l.row))
}
fn clear(w: i32) -> RECT { r(w - 107, 14, w - 14, 43) }
fn footer_line(l: &Notes, second: bool) -> (i32, i32) {
    if second { (l.footer + l.footer_height / 2 + 2, l.height - 6) }
    else { (l.footer + 4, l.footer + l.footer_height / 2) }
}
fn settings(w: i32, l: &Notes) -> RECT {
    let (t, b) = footer_line(l, false);
    r(w / 2 + 4, t, w - 12, b)
}
fn recovery(w: i32, l: &Notes) -> RECT { r(23, l.recovery.0, w - 23, l.recovery.1) }
fn system_link(w: i32, l: &Notes) -> RECT {
    let (t, b) = footer_line(l, false);
    r(12, t, w / 2 - 4, b)
}
fn test_link(w: i32, l: &Notes) -> RECT {
    let (t, b) = footer_line(l, true);
    r(w / 2 + 4, t, w - 12, b)
}
fn page_button(w: i32, l: &Notes, forward: bool) -> RECT {
    let right = if forward { w - 14 } else { w - 60 };
    r(right - 42, 44, right, l.list_top - 1)
}

pub(super) fn rects(w: i32) -> Vec<(RECT, Act)> {
    let l = layout();
    let mut v = vec![(settings(w, &l), SETTINGS)];
    let [body, footer, test] = PAINTED_ACTIONS.get();
    if let Some(a) = body { v.push((recovery(w, &l), a)); }
    if let Some(a) = footer { v.push((system_link(w, &l), a)); }
    if let Some(a) = test { v.push((test_link(w, &l), a)); }
    let (page, last) = PAINTED_PAGES.get();
    if page > 0 { v.push((page_button(w, &l, false), Act::NotePage(false))); }
    if page < last { v.push((page_button(w, &l, true), Act::NotePage(true))); }
    PAINTED_IDS.with_borrow(|ids| {
        if !ids.is_empty() {
            v.push((clear(w), Act::NoteClear));
        }
        for (index, &id) in ids.iter().enumerate() {
            v.push((row(w, &l, index), Act::NoteOpen(id)));
            v.push((dismiss(w, &l, index), Act::Note(id)));
        }
    });
    v
}

pub(super) unsafe fn paint(dc: HDC, w: i32, [head, semi, small, _glyph, gs]: [HFONT; 5]) {
    let p = pal();
    let l = layout();
    let g = |a, rc: RECT, from, to, rad| glow(dc, rc.top * 4096 + rc.left + 1_000_000, OVER.get() == Some(a), rc, from, to, sc(rad));
    use crate::notif::Access;
    let (access, total, entries) = {
        let list = crate::notif::LIST.lock().unwrap();
        let last = last_page(list.entries.len(), l.rows);
        PAGE.set(PAGE.get().min(last));
        PAINTED_PAGES.set(if list.access == Access::Allowed { (PAGE.get(), last) } else { (0, 0) });
        (list.access, (list.access == Access::Allowed).then_some(list.entries.len()),
            list.entries.iter().skip(PAGE.get()*l.rows).take(l.rows).cloned().collect::<Vec<_>>())
    };
    let has_tool = HAS_TOOL.get();
    let native_shell = owned_toast::native_shell_present();
    let system = if native_shell { Some(Act::NoteNative) } else { has_tool.then_some(Act::NoteOwned) };
    let recovery_action = match access { Access::Ask => Some(Act::NoteRequest), Access::Denied => Some(PRIVACY), _ => None };
    let can_test = opt(Opt::NoToasts) == 0;
    PAINTED_ACTIONS.set([recovery_action, system, can_test.then_some(Act::NoteTest)]);
    PAINTED_IDS.with_borrow_mut(|ids| {
        ids.clear();
        ids.extend(entries.iter().map(|n| n.id));
    });
    SelectObject(dc, head);
    text(dc, t!("Уведомления", "Notifications", ja: "通知", pt: "Notificações", zh: "通知", es: "Notificaciones", de: "Benachrichtigungen", fr: "Notifications", tr: "Bildirimler", tw: "通知", ko: "알림", ar: "الإشعارات", uk: "Сповіщення", pl: "Powiadomienia"),
        r(16, 11, w - 112, 37), p.text, DT_LEFT | DT_END_ELLIPSIS);
    SelectObject(dc, small);
    if let Some(count) = total.filter(|&c| c > 0) {
        let status = if count > entries.len() {
            let first = PAGE.get()*l.rows+1;
            tf!("{}–{} из {}", "{}–{} of {}", first, first+entries.len()-1, count)
        } else {
            tf!("Всего: {}", "Total: {}", ja: "合計: {}", pt: "Total: {}", zh: "共 {} 条", tw: "共 {} 則", count)
        };
        text(dc, &status, r(17, 38, w - 17, 59), p.dim, DT_LEFT);
        for forward in [false,true] {
            if (!forward && PAGE.get() == 0) || (forward && PAGE.get() >= last_page(count, l.rows)) { continue }
            let rc = page_button(w, &l, forward);
            g(Act::NotePage(forward), rc, p.bg, p.hover, 5);
            crate::status::chevron(dc, (rc.left+rc.right)/2, (rc.top+rc.bottom)/2, sc(4),
                if forward { 90.0 } else { 270.0 }, p.accent);
        }
        let c = clear(w);
        let background = mix(p.bg, p.text, 0.05);
        panel(dc, c, background, p.line, sc(6));
        g(Act::NoteClear, c, background, p.hover, 6);
        text(dc, t!("Скрыть все", "Hide all", ja: "すべて隠す", pt: "Ocultar tudo", zh: "全部隐藏", tw: "全部隱藏"),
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
                    if native_shell { t!("Откройте центр Windows, чтобы посмотреть историю.", "Open Windows Center to view your history.") }
                    else { t!("Эта сборка не может прочитать историю Windows.", "This build cannot read the Windows notification history.") }),
            }
        };
        let end = if recovery_action.is_some() { l.recovery.0 } else { l.footer - 4 };
        let span = (end - l.list_top).max(0);
        let title_top = if span >= 100 {
            let b = l.list_top + (span - 76) / 2;
            crate::notif::bell(dc, r(0, b, w, b + 26), sc(25), p.accent);
            b + 29
        } else { l.list_top + (span - 42).max(0) / 2 };
        if span >= 16 {
            SelectObject(dc, semi);
            text(dc, title, r(14, title_top, w - 14, (title_top + 20).min(end)), p.text, DT_CENTER | DT_END_ELLIPSIS);
        }
        if end - title_top >= 41 {
            SelectObject(dc, small);
            text(dc, detail, r(14, title_top + 22, w - 14, (title_top + 42).min(end)), p.dim, DT_CENTER | DT_END_ELLIPSIS);
        }
        if let Some(a) = recovery_action {
            let c = recovery(w, &l);
            let base = mix(p.bg, p.accent, 0.12);
            panel(dc, c, base, p.line, sc(6));
            g(a, c, base, p.hover, 6);
            SelectObject(dc, small);
            let label = if a == Act::NoteRequest { t!("Разрешить доступ", "Allow access") }
                else { t!("Открыть настройки доступа", "Open privacy settings") };
            text(dc, label, c, p.text, DT_CENTER | DT_END_ELLIPSIS);
        }
    }
    for (index, n) in entries.iter().enumerate() {
        let top = row_top(&l, index);
        let box_ = row(w, &l, index);
        let base = mix(p.bg, p.text, 0.045);
        panel(dc, box_, base, p.line, sc(6));
        g(Act::NoteOpen(n.id), box_, base, p.hover, 6);
        let badge_top = top + (l.row - 33).max(0) / 2;
        let badge = r(21, badge_top, 49, badge_top + 27.min(l.row));
        fill(dc, badge, mix(base, p.accent, 0.14), sc(6));
        crate::notif::bell(dc, badge, sc(16), p.accent);
        SelectObject(dc, semi);
        let app = if n.app.is_empty() { t!("Приложение", "App", ja: "アプリ", pt: "Aplicativo", zh: "应用", tw: "應用程式", ar: "تطبيق", uk: "Програма", pl: "Aplikacja") } else { &n.app };
        text(dc, app, r(57, top + 4, w - 50, top + if l.row >= 48 { 25 } else { (l.row - 5).max(5) }), p.text, DT_LEFT | DT_END_ELLIPSIS);
        SelectObject(dc, small);
        if l.row >= 48 { text(dc, &n.text, r(57, top + 25, w - 50, top + l.row - 10), p.dim, DT_LEFT | DT_END_ELLIPSIS); }
        let x = dismiss(w, &l, index);
        g(Act::Note(n.id), x, base, mix(base, p.text, 0.12), 6);
        SelectObject(dc, gs);
        text(dc, "\u{E711}", x, p.dim, DT_CENTER);
    }
    fill(dc, r(14, l.footer, w - 14, l.footer + 1), p.line, 0);
    let footer = settings(w, &l);
    g(SETTINGS, footer, p.bg, p.hover, 6);
    SelectObject(dc, small);
    if let Some(a) = system {
        let c = system_link(w, &l);
        g(a, c, p.bg, p.hover, 6);
        let label = if a == Act::NoteNative { t!("Центр Windows", "Windows Center") }
            else { t!("Сообщения ElevenRust", "ElevenRust messages") };
        text(dc, label, c, p.accent, DT_CENTER | DT_END_ELLIPSIS);
    }
    text(dc, t!("Параметры уведомлений", "Notification settings", ja: "通知設定", pt: "Opções de notificação", zh: "通知设置", tw: "通知設定", ar: "إعدادات الإشعارات", uk: "Параметри сповіщень", pl: "Ustawienia powiadomień"),
        footer, p.accent, DT_CENTER | DT_END_ELLIPSIS);
    let label = if PREVIEW_BLOCKED.get() { t!("Предпросмотр недоступен", "Preview unavailable") }
        else if native_shell { t!("Баннеры приложений: Windows", "App banners: Windows") }
        else if !can_test { t!("Баннеры отключены", "Banners off") }
        else if access != Access::Allowed { t!("Только проверка", "Preview only") }
        else { t!("Баннеры: ElevenRust", "Banners: ElevenRust") };
    let (t, b) = footer_line(&l, true);
    text(dc, label, r(16, t, w / 2 - 4, b), p.dim, DT_LEFT | DT_END_ELLIPSIS);
    if can_test {
        let c = test_link(w, &l);
        g(Act::NoteTest, c, p.bg, p.hover, 6);
        text(dc, t!("Пример баннера", "Preview banner", ja: "バナーのプレビュー", pt: "Prévia do banner", zh: "预览横幅",
            es: "Ver banner", de: "Banner-Vorschau", fr: "Aperçu de la bannière", tr: "Başlığı önizle", tw: "預覽橫幅", ko: "배너 미리 보기"), c, p.accent, DT_CENTER | DT_END_ELLIPSIS);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notifications_keep_all_49_entries_reachable() {
        for rows in 1..=3 {
            for total in [0, 1, 3, 4, 48, 49] {
                let last = last_page(total, rows);
                assert!(total == 0 || (last * rows..(last + 1) * rows).contains(&(total - 1)));
            }
        }
    }

    #[test]
    fn notification_footer_and_buttons_do_not_cover_rows_at_small_heights() {
        SCALE.set(1.0);
        for (w, h) in [(360, 335), (341, 295), (245, 220), (200, 175)] {
            let l = Notes::new(h, 3);
            assert!(row_top(&l, 0) > 43);
            for index in 0..l.rows {
                assert!(row(w, &l, index).bottom < row_top(&l, index + 1));
                assert!(dismiss(w, &l, index).bottom <= row_top(&l, index + 1));
            }
            for a in [settings(w, &l), system_link(w, &l), test_link(w, &l)] {
                assert!(a.left >= 0 && a.right <= w && a.top >= l.footer && a.bottom < l.height);
                assert!(a.left < a.right && a.top < a.bottom);
            }
            assert!(recovery(w, &l).bottom < l.footer);
        }
    }
}
