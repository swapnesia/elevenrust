//! topbar flyouts: the month grid and reminders.
//! (split out of fly.rs; shares its items through `super::*`).

use super::*;

/// January..December in the UI language; Japanese and Chinese name the month by its number (see `month_title`).
pub(super) fn month_name(m: i32) -> &'static str {
    [
        t!("Январь", "January", ja: "1月", pt: "Janeiro", zh: "1月", es: "Enero", de: "Januar", fr: "Janvier", tr: "Ocak", tw: "1月", ar: "يناير", uk: "Січень", pl: "Styczeń"),
        t!("Февраль", "February", ja: "2月", pt: "Fevereiro", zh: "2月", es: "Febrero", de: "Februar", fr: "Février", tr: "Şubat", tw: "2月", ar: "فبراير", uk: "Лютий", pl: "Luty"),
        t!("Март", "March", ja: "3月", pt: "Março", zh: "3月", es: "Marzo", de: "März", fr: "Mars", tr: "Mart", tw: "3月", ar: "مارس", uk: "Березень", pl: "Marzec"),
        t!("Апрель", "April", ja: "4月", pt: "Abril", zh: "4月", es: "Abril", fr: "Avril", tr: "Nisan", tw: "4月", ar: "أبريل", uk: "Квітень", pl: "Kwiecień"),
        t!("Май", "May", ja: "5月", pt: "Maio", zh: "5月", es: "Mayo", de: "Mai", fr: "Mai", tr: "Mayıs", tw: "5月", ar: "مايو", uk: "Травень", pl: "Maj"),
        t!("Июнь", "June", ja: "6月", pt: "Junho", zh: "6月", es: "Junio", de: "Juni", fr: "Juin", tr: "Haziran", tw: "6月", ar: "يونيو", uk: "Червень", pl: "Czerwiec"),
        t!("Июль", "July", ja: "7月", pt: "Julho", zh: "7月", es: "Julio", de: "Juli", fr: "Juillet", tr: "Temmuz", tw: "7月", ar: "يوليو", uk: "Липень", pl: "Lipiec"),
        t!("Август", "August", ja: "8月", pt: "Agosto", zh: "8月", es: "Agosto", fr: "Août", tr: "Ağustos", tw: "8月", ar: "أغسطس", uk: "Серпень", pl: "Sierpień"),
        t!("Сентябрь", "September", ja: "9月", pt: "Setembro", zh: "9月", es: "Septiembre", fr: "Septembre", tr: "Eylül", tw: "9月", ar: "سبتمبر", uk: "Вересень", pl: "Wrzesień"),
        t!("Октябрь", "October", ja: "10月", pt: "Outubro", zh: "10月", es: "Octubre", de: "Oktober", fr: "Octobre", tr: "Ekim", tw: "10月", ar: "أكتوبر", uk: "Жовтень", pl: "Październik"),
        t!("Ноябрь", "November", ja: "11月", pt: "Novembro", zh: "11月", es: "Noviembre", fr: "Novembre", tr: "Kasım", tw: "11月", ar: "نوفمبر", uk: "Листопад", pl: "Listopad"),
        t!("Декабрь", "December", ja: "12月", pt: "Dezembro", zh: "12月", es: "Diciembre", de: "Dezember", fr: "Décembre", tr: "Aralık", tw: "12月", ar: "ديسمبر", uk: "Грудень", pl: "Grudzień"),
    ][(m.clamp(1, 12) - 1) as usize]
}

/// The calendar header: "Сентябрь 2026", "2026年9月".
pub(super) fn month_title(y: i32, m: i32) -> String {
    match winrust_common::lang!() {
        winrust_common::Lang::Ja | winrust_common::Lang::Zh | winrust_common::Lang::ZhTw => format!("{y}年{m}月"),
        _ => format!("{} {y}", month_name(m)),
    }
}

/// Weekday initials of the calendar's first row, Monday first.
pub(super) fn weekday_initials() -> [&'static str; 7] {
    [
        t!("Пн", "Mo", ja: "月", pt: "seg", zh: "一", es: "Lu", fr: "Lu", tr: "Pt", tw: "一", ar: "ن", uk: "Пн", pl: "pn"),
        t!("Вт", "Tu", ja: "火", pt: "ter", zh: "二", es: "Ma", de: "Di", fr: "Ma", tr: "Sa", tw: "二", ar: "ث", uk: "Вт", pl: "wt"),
        t!("Ср", "We", ja: "水", pt: "qua", zh: "三", es: "Mi", de: "Mi", fr: "Me", tr: "Ça", tw: "三", ar: "ر", uk: "Ср", pl: "śr"),
        t!("Чт", "Th", ja: "木", pt: "qui", zh: "四", es: "Ju", de: "Do", fr: "Je", tr: "Pe", tw: "四", ar: "خ", uk: "Чт", pl: "cz"),
        t!("Пт", "Fr", ja: "金", pt: "sex", zh: "五", es: "Vi", fr: "Ve", tr: "Cu", tw: "五", ar: "ج", uk: "Пт", pl: "pt"),
        t!("Сб", "Sa", ja: "土", pt: "sáb", zh: "六", es: "Sá", tr: "Ct", tw: "六", ar: "س", uk: "Сб", pl: "so"),
        t!("Вс", "Su", ja: "日", pt: "dom", zh: "日", es: "Do", de: "So", fr: "Di", tr: "Pz", tw: "日", ar: "ح", uk: "Нд", pl: "nd"),
    ]
}

/// Monday-first column of the 1st, and the days in month `m` of year `y`.
pub(super) fn cal_grid(y: i32, m: i32) -> (i32, i32) {
    let t = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let yy = if m < 3 { y - 1 } else { y };
    let first = ((yy + yy / 4 - yy / 100 + yy / 400 + t[m as usize - 1] + 1) % 7 + 6) % 7;
    let dim = match m {
        2 => if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 { 29 } else { 28 },
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    (first, dim)
}

/// The day the reminders are for: the one clicked in the month, else today.
pub(super) fn pick_day() -> (i32, i32, i32) {
    let p = SELDAY.get();
    if p.0 == 0 { let n = crate::rem::now(); (n.0, n.1, n.2) } else { p }
}

/// The input pill, its Add button, and the delete button of reminder row `i`.
pub(super) fn rem_input(w: i32) -> RECT { r(16, CAL_H + 38, w - 72, CAL_H + 68) }

pub(super) fn rem_add(w: i32) -> RECT { r(w - 66, CAL_H + 38, w - 16, CAL_H + 68) }

pub(super) fn rem_del(w: i32, i: i32) -> RECT { r(w - 44, CAL_H + 74 + 30 * i, w - 18, CAL_H + 100 + 30 * i) }

enum Feedback {
    Input(crate::rem::InputError),
    Past,
    SaveFailed,
    Next((i32, i32, i32, i32, i32)),
    Confirm(crate::rem::Rem),
}

thread_local! {
    static REM_FEEDBACK: RefCell<Option<Feedback>> = const { RefCell::new(None) };
}

pub(super) fn rem_reset_feedback() { REM_FEEDBACK.set(None); }

pub(super) fn rem_cancel_delete() -> bool {
    let confirming = REM_FEEDBACK.with_borrow(|f| matches!(f, Some(Feedback::Confirm(_))));
    if confirming { rem_reset_feedback(); }
    confirming
}

/// Keep the draft until the reminder has actually been written to disk.
pub(super) fn rem_commit() {
    rem_commit_with(pick_day(), crate::rem::now(), crate::rem::add);
}

fn rem_commit_with(day: (i32, i32, i32), now: (i32, i32, i32, i32, i32), save: impl FnOnce(crate::rem::Rem) -> std::io::Result<()>) {
    let parsed = REM_TEXT.with_borrow(|text| crate::rem::parse(text, day, now));
    let feedback = match parsed {
        Err(e) => Some(Feedback::Input(e)),
        Ok(r) if r.at <= now => Some(Feedback::Past),
        Ok(r) => {
            let next = (r.every != crate::rem::Every::Once).then_some(Feedback::Next(r.at));
            if save(r).is_err() { Some(Feedback::SaveFailed) } else {
                REM_TEXT.set(String::new());
                next
            }
        }
    };
    REM_FEEDBACK.set(feedback);
}

pub(super) fn rem_delete(i: usize) {
    let Some(r) = crate::rem::on_day(pick_day()).get(i).cloned() else { rem_reset_feedback(); return };
    if rem_confirmed(&r) {
        REM_FEEDBACK.set(crate::rem::remove(&r).err().map(|_| Feedback::SaveFailed));
    }
}

fn rem_confirmed(r: &crate::rem::Rem) -> bool {
    if r.every == crate::rem::Every::Once || REM_FEEDBACK.with_borrow(|f| matches!(f, Some(Feedback::Confirm(old)) if old == r)) {
        rem_reset_feedback();
        true
    } else {
        REM_FEEDBACK.set(Some(Feedback::Confirm(r.clone())));
        false
    }
}

// Header feedback never takes a hit target or covers the first reminder row.
pub(super) fn rem_feedback(typed: &str) -> Option<(String, &'static str, bool)> {
    use crate::rem::InputError;
    let repeat_hint = "/weekdays   /weekends   /mon,wed,fri";
    REM_FEEDBACK.with_borrow(|f| {
        let (label, hint) = match f {
            Some(Feedback::Input(InputError::Time)) => (t!("Неверное время. Пример: 09:30 или 3pm", "Invalid time. Try 09:30 or 3pm", ja: "時刻の例：09:30、3pm", pt: "Hora inválida. Use 09:30 ou 3pm", zh: "时间无效。示例：09:30 或 3pm", cs: "Neplatný čas. Zkuste 09:30 nebo 3pm", es: "Hora no válida. Usa 09:30 o 3pm", de: "Ungültige Zeit. Beispiel: 09:30 oder 3pm", fr: "Heure invalide. Essayez 09:30 ou 3pm", tr: "Geçersiz saat. Örnek: 09:30 veya 3pm", tw: "時間無效。範例：09:30 或 3pm", ko: "잘못된 시간입니다. 예: 09:30 또는 3pm", uk: "Хибний час. Приклад: 09:30 або 3pm", ar: "وقت غير صالح. مثال: 09:30 أو 3pm", pl: "Nieprawidłowy czas. Wpisz 09:30 lub 3pm"), ""),
            Some(Feedback::Input(InputError::Repeat)) => (t!("Неверный повтор: /daily /weekly /monthly", "Invalid repeat: /daily /weekly /monthly", ja: "繰り返しの例：/daily /weekly /monthly", pt: "Repetição inválida: /daily /weekly /monthly", zh: "重复规则无效：/daily /weekly /monthly", cs: "Chybné opakování: /daily /weekly /monthly", es: "Repetición no válida: /daily /weekly /monthly", de: "Ungültige Regel: /daily /weekly /monthly", fr: "Règle invalide : /daily /weekly /monthly", tr: "Geçersiz tekrar: /daily /weekly /monthly", tw: "重複規則無效：/daily /weekly /monthly", ko: "잘못된 반복: /daily /weekly /monthly", uk: "Хибний повтор: /daily /weekly /monthly", ar: "تكرار غير صالح: /daily /weekly /monthly", pl: "Błędna reguła: /daily /weekly /monthly"), repeat_hint),
            Some(Feedback::Input(InputError::Text)) => (t!("Введите текст напоминания", "Enter reminder text", ja: "内容を入力してください", pt: "Digite o texto do lembrete", zh: "请输入提醒内容", cs: "Zadejte text připomínky", es: "Escribe el texto del recordatorio", de: "Erinnerungstext eingeben", fr: "Saisissez le texte du rappel", tr: "Hatırlatma metnini girin", tw: "請輸入提醒內容", ko: "알림 내용을 입력하세요", uk: "Введіть текст нагадування", ar: "أدخل نص التذكير", pl: "Wpisz treść przypomnienia"), ""),
            Some(Feedback::Past) => (t!("Это время уже прошло: выберите другое", "That time has passed: pick a later one", ja: "過ぎた時刻です。別の時刻を指定してください", pt: "Esse horário já passou: escolha outro", zh: "该时间已过：请选择之后的时间", cs: "Tento čas již uplynul: zvolte pozdější", es: "Esa hora ya pasó: elige otra", de: "Zeit liegt in der Vergangenheit", fr: "Heure passée : choisissez-en une autre", tr: "Bu saat geçti: daha ileri bir saat seçin", tw: "該時間已過：請選擇較晚的時間", ko: "이미 지난 시간입니다. 나중 시간을 선택하세요", uk: "Цей час уже минув: виберіть інший", ar: "مضى هذا الوقت: اختر وقتًا لاحقًا", pl: "Ta godzina już minęła: wybierz późniejszą"), ""),
            Some(Feedback::SaveFailed) => (t!("Файл недоступен. Изменения не сохранены", "File unavailable. Changes not saved", ja: "ファイルに保存できませんでした", pt: "Arquivo indisponível. Alteração não salva", zh: "文件不可用。更改未保存", cs: "Soubor není dostupný. Změny neuloženy", es: "Archivo no disponible. Cambios sin guardar", de: "Datei nicht verfügbar. Nicht gespeichert", fr: "Fichier inaccessible. Modifications non enregistrées", tr: "Dosyaya erişilemiyor. Kaydedilmedi", tw: "檔案無法存取，變更尚未儲存", ko: "파일에 접근할 수 없어 저장하지 못했습니다", uk: "Файл недоступний. Зміни не збережено", ar: "الملف غير متاح. لم تُحفَظ التغييرات", pl: "Plik niedostępny. Zmian nie zapisano"), ""),
            Some(Feedback::Confirm(_)) => return Some((t!("Отменить всю серию? Нажмите × ещё раз", "Cancel the series? Click × again", ja: "繰り返しをすべて削除するには再度 ×", pt: "Cancelar a série? Clique em × de novo", zh: "取消整个系列？再次点击 ×", cs: "Zrušit celou sérii? Klikněte znovu na ×", es: "¿Cancelar la serie? Pulsa × otra vez", de: "Serie beenden? Erneut auf × klicken", fr: "Annuler la série ? Cliquez encore sur ×", tr: "Tüm seri iptal edilsin mi? Tekrar × seçin", tw: "取消整個系列？再次點選 ×", ko: "반복을 모두 취소하려면 ×를 다시 누르세요", uk: "Скасувати всю серію? Ще раз натисніть ×", ar: "هل تريد إلغاء السلسلة؟ انقر × مجددًا", pl: "Anulować całą serię? Kliknij × ponownie").into(), "Esc ↩", true)),
            Some(Feedback::Next((y, m, d, h, min))) => return Some((format!("{}: {y:04}-{m:02}-{d:02}  {h:02}:{min:02}", t!("Следующее", "Next reminder", ja: "次回", pt: "Próximo lembrete", zh: "下次提醒", cs: "Další připomínka", es: "Próximo aviso", de: "Nächste Erinnerung", fr: "Prochain rappel", tr: "Sonraki hatırlatma", tw: "下次提醒", ko: "다음 알림", uk: "Наступне", ar: "التذكير التالي", pl: "Następne przypomnienie")), "", false)),
            None if typed.split_whitespace().take(2).any(|s| s.starts_with('/')) => return Some(("/daily   /weekly   /monthly".into(), repeat_hint, false)),
            None => return None,
        };
        Some((label.into(), hint, true))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const DAY: (i32, i32, i32) = (2026, 12, 31);
    const NOW: (i32, i32, i32, i32, i32) = (2026, 12, 31, 16, 0);

    #[test]
    fn enter_keeps_bad_or_unsaved_drafts_and_reports_the_next_date() {
        for draft in ["9:70 call", "09:00 /deily call", "/monthly", "8am call"] {
            REM_TEXT.set(draft.into());
            rem_commit_with(DAY, NOW, |_| panic!("invalid draft reached storage"));
            assert_eq!(REM_TEXT.with_borrow(Clone::clone), draft);
            assert!(rem_feedback(draft).unwrap().2);
        }
        REM_TEXT.set("3pm /daily call".into());
        rem_commit_with(DAY, NOW, |_| Err(std::io::ErrorKind::PermissionDenied.into()));
        assert_eq!(REM_TEXT.with_borrow(Clone::clone), "3pm /daily call");
        assert!(matches!(REM_FEEDBACK.take(), Some(Feedback::SaveFailed)));
        rem_commit_with(DAY, NOW, |_| Ok(()));
        assert!(REM_TEXT.with_borrow(String::is_empty));
        assert_eq!(rem_feedback("").unwrap().0, "Следующее: 2027-01-01  15:00");
        rem_reset_feedback();
    }

    #[test]
    fn deleting_a_series_requires_the_same_target_and_escape_cancels() {
        let a = crate::rem::parse("/daily first", DAY, NOW).unwrap();
        let b = crate::rem::parse("/daily second", DAY, NOW).unwrap();
        assert!(!rem_confirmed(&a));
        assert!(!rem_confirmed(&b)); // a reordered row does not confirm a different series
        assert!(rem_cancel_delete());
        assert!(!rem_confirmed(&b));
        assert!(rem_confirmed(&b));
        assert!(!rem_cancel_delete());
        assert!(rem_confirmed(&crate::rem::parse("once", DAY, NOW).unwrap()));
    }
}
