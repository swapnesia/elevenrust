//! Separate notification center. It only consumes the existing Windows listener's cache and actions.
use super::*;
use super::draw::panel;

const WIDTH: i32 = 360;
const TOP: i32 = 67;
const ROW: i32 = 62;
const LAST: i32 = TOP + ROW * crate::notif::ROWS as i32;
const SETTINGS: Act = Act::Settings("ms-settings:notifications");

thread_local! {
    // Clicks must resolve against the IDs that were drawn; the listener may update on its worker in between.
    static PAINTED_IDS: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn reset() { PAINTED_IDS.with_borrow_mut(Vec::clear); }

pub(super) fn size() -> (i32, i32) { (WIDTH, LAST + 50) }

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

pub(super) fn rects(w: i32) -> Vec<(RECT, Act)> {
    let mut v = vec![(settings(w), SETTINGS)];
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

pub(super) unsafe fn paint(dc: HDC, w: i32, [head, semi, small, glyph, gs]: [HFONT; 5]) {
    let p = pal();
    let g = |a, rc: RECT, from, to, rad| glow(dc, rc.top * 4096 + rc.left + 1_000_000, OVER.get() == Some(a), rc, from, to, sc(rad));
    let (total, entries) = {
        let list = crate::notif::LIST.lock().unwrap();
        (list.as_ref().map(Vec::len), list.iter().flatten().take(crate::notif::ROWS).cloned().collect::<Vec<_>>())
    };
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
            tf!("Показано {} из {}", "Showing {} of {}", ja: "{} / {} を表示", pt: "{} de {}", zh: "显示 {} / {}", tw: "顯示 {} / {}", entries.len(), count)
        } else {
            tf!("Всего: {}", "Total: {}", ja: "合計: {}", pt: "Total: {}", zh: "共 {} 条", tw: "共 {} 則", count)
        };
        text(dc, &status, r(17, 38, w - 17, 59), p.dim, DT_LEFT);
        let c = clear(w);
        let background = mix(p.bg, p.text, 0.05);
        panel(dc, c, background, p.line, sc(6));
        g(Act::NoteClear, c, background, p.hover, 6);
        text(dc, t!("Очистить все", "Clear all", ja: "すべて消去", pt: "Limpar tudo", zh: "全部清除", tw: "全部清除"),
            c, p.text, DT_CENTER | DT_END_ELLIPSIS);
    } else {
        let (title, detail) = if total.is_some() {
            (t!("Новых уведомлений нет", "No notifications", ja: "通知はありません", pt: "Sem notificações", zh: "没有通知", tw: "沒有通知"),
             t!("Новые сообщения появятся здесь", "New messages will appear here", ja: "新しい通知はここに表示されます", pt: "As mensagens aparecerão aqui", zh: "新消息将在此显示", tw: "新訊息會在此顯示"))
        } else {
            (t!("Список пока недоступен", "The list is not available", ja: "一覧を利用できません", pt: "A lista está indisponível", zh: "通知列表不可用", tw: "通知清單無法使用"),
             t!("Подождите или проверьте параметры Windows", "Wait or check your Windows settings", ja: "少し待つか Windows の設定を確認", pt: "Aguarde ou verifique os ajustes do Windows", zh: "请稍候或检查 Windows 设置", tw: "請稍候或檢查 Windows 設定"))
        };
        SelectObject(dc, glyph);
        text(dc, "\u{EA8F}", r(0, 101, w, 128), p.accent, DT_CENTER);
        SelectObject(dc, semi);
        text(dc, title, r(14, 131, w - 14, 154), p.text, DT_CENTER | DT_END_ELLIPSIS);
        SelectObject(dc, small);
        text(dc, detail, r(14, 157, w - 14, 180), p.dim, DT_CENTER | DT_END_ELLIPSIS);
    }
    for (index, n) in entries.iter().enumerate() {
        let top = row_top(index);
        let box_ = row(w, index);
        let base = mix(p.bg, p.text, 0.045);
        panel(dc, box_, base, p.line, sc(6));
        g(Act::NoteOpen(n.id), box_, base, p.hover, 6);
        let badge = r(21, top + 12, 49, top + 42);
        fill(dc, badge, mix(base, p.accent, 0.14), sc(6));
        SelectObject(dc, glyph);
        text(dc, "\u{EA8F}", badge, p.accent, DT_CENTER);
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
    text(dc, t!("Параметры уведомлений", "Notification settings", ja: "通知設定", pt: "Opções de notificação", zh: "通知设置", tw: "通知設定"),
        footer, p.accent, DT_CENTER | DT_END_ELLIPSIS);
}

#[cfg(test)]
mod tests {
    use super::*;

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