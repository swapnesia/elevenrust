//! Native, modal transparency preview. Nothing is persisted until the user chooses Apply.
use crate::{BAR, i18n, opacity_slider as slider, wide};
use std::{cell::Cell, mem::size_of, ptr::null, sync::atomic::Ordering::Relaxed};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    Graphics::Gdi::InvalidateRect,
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Controls::{ICC_BAR_CLASSES, INITCOMMONCONTROLSEX, InitCommonControlsEx, TBM_SETLINESIZE, TBM_SETPAGESIZE, TBM_SETPOS, TBM_SETRANGEMAX, TBM_SETRANGEMIN},
        WindowsAndMessaging::*,
    },
};

const DIALOG: usize = 401;
const TRACK: i32 = 4011;
const VALUE: i32 = 4012;
// CommCtrl.h defines TBM_GETPOS as WM_USER. windows-sys omits that alias.
const TBM_GETPOS: u32 = WM_USER;

thread_local! {
    // Same UI thread as both the dialog and all bars. The dialog's lifetime owns the override.
    static PREVIEW: Cell<Option<u8>> = const { Cell::new(None) };
}

pub(crate) fn active() -> bool { PREVIEW.get().is_some() }

pub(crate) fn opacity() -> u8 { PREVIEW.get().unwrap_or_else(i18n::style::bar_opacity) }

fn title() -> &'static str {
    t!("Прозрачность панели", "Taskbar transparency", ja: "タスクバーの透明度", pt: "Transparência da barra de tarefas", zh: "任务栏透明度", es: "Transparencia de la barra de tareas", de: "Taskleistentransparenz", fr: "Transparence de la barre des tâches", tw: "工作列透明度", ko: "작업 표시줄 투명도")
}

unsafe fn message(parent: HWND, text: &str) {
    MessageBoxW(parent, wide(text).as_ptr(), wide(title()).as_ptr(), MB_OK | MB_ICONWARNING);
}

unsafe fn locked(parent: HWND) -> bool {
    if crate::settings::bar_settings_locked() {
        message(parent, t!("Изменение настроек панели запрещено политикой Windows.", "Windows policy does not allow changing taskbar settings."));
        true
    } else {
        false
    }
}

/// The remote-free dialog gets the native trackbar and native dialog navigation: arrows, Tab, Enter and Escape.
pub(crate) unsafe fn open() {
    let owner = BAR.load(Relaxed) as HWND;
    if owner.is_null() || IsWindow(owner) == 0 || active() || crate::mac() || locked(owner) {
        return;
    }
    let controls = INITCOMMONCONTROLSEX { dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_BAR_CLASSES };
    if InitCommonControlsEx(&controls) == 0 {
        message(owner, t!("Не удалось открыть регулятор прозрачности.", "Could not open the transparency control."));
        return;
    }
    PREVIEW.set(Some(i18n::style::bar_opacity()));
    crate::fly::close_now();
    let result = DialogBoxParamW(GetModuleHandleW(null()), DIALOG as *const u16, owner, Some(dialog), 0);
    // Handles both ordinary cancellation and dialog creation/owner failure.
    PREVIEW.set(None);
    repaint(true);
    if result == -1 && IsWindow(owner) != 0 {
        message(owner, t!("Не удалось открыть регулятор прозрачности.", "Could not open the transparency control."));
    }
}

/// Update only the live background while an inline control is being dragged.
pub(super) unsafe fn preview_inline(level: u8) -> bool {
    let old = opacity();
    let next = slider::opacity_at(i32::from(level));
    if next == old { return false; }
    PREVIEW.set(Some(next));
    repaint((old == 100) != (next == 100));
    true
}

/// Persist one value per completed drag or explicit keyboard adjustment, never per mouse move.
pub(super) unsafe fn finish_inline(level: Option<u8>) {
    let old = opacity();
    let saved = i18n::style::bar_opacity();
    let changed = level.and_then(|value| slider::changed_opacity(saved, i32::from(value)));
    let parent = BAR.load(Relaxed) as HWND;
    PREVIEW.set(None);
    let applied = if let Some(next) = changed.filter(|_| !locked(parent)) {
        match i18n::style::try_set_bar_opacity(next) {
            Ok(()) => {
                i18n::style::broadcast();
                next
            }
            Err(err) => {
                message(parent, &tf!("Не удалось сохранить прозрачность панели: {}", "Could not save taskbar transparency: {}", err));
                saved
            }
        }
    } else { saved };
    if old != applied { repaint((old == 100) != (applied == 100)); }
}

unsafe fn repaint(layer_changed: bool) {
    let bar = BAR.load(Relaxed) as HWND;
    if !bar.is_null() && IsWindow(bar) != 0 {
        if layer_changed { crate::settings::apply_opacity(bar); }
        else { InvalidateRect(bar, null(), 0); }
    }
    if layer_changed { crate::second::refresh_opacity(); }
    else { crate::second::invalidate(); }
}

unsafe fn pos(h: HWND) -> i32 {
    SendMessageW(GetDlgItem(h, TRACK), TBM_GETPOS, 0, 0) as i32
}

unsafe fn show_value(h: HWND, level: i32) {
    SetDlgItemTextW(h, VALUE, wide(&format!("{}: {}%", title(), level.clamp(0, 100))).as_ptr());
}

unsafe extern "system" fn dialog(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
    match msg {
        WM_INITDIALOG => {
            let track = GetDlgItem(h, TRACK);
            if track.is_null() {
                EndDialog(h, -1);
                return 1;
            }
            SetWindowTextW(h, wide(title()).as_ptr());
            SetDlgItemTextW(h, IDOK, wide(t!("Применить", "Apply", ja: "適用", pt: "Aplicar", zh: "应用", tw: "套用", ar: "تطبيق", uk: "Застосувати", pl: "Zastosuj")).as_ptr());
            SetDlgItemTextW(h, IDCANCEL, wide(t!("Отмена", "Cancel", ja: "キャンセル", pt: "Cancelar", zh: "取消", tw: "取消", uk: "Скасувати", pl: "Anuluj")).as_ptr());
            let level = i32::from(slider::transparency(opacity()));
            SendMessageW(track, TBM_SETRANGEMIN, 0, 0);
            SendMessageW(track, TBM_SETRANGEMAX, 0, 100);
            SendMessageW(track, TBM_SETLINESIZE, 0, 1);
            SendMessageW(track, TBM_SETPAGESIZE, 0, 10);
            SendMessageW(track, TBM_SETPOS, 1, level as LPARAM);
            show_value(h, level);
            1 // Default focus is the trackbar; the dialog manager handles navigation and buttons.
        }
        WM_HSCROLL if lp as HWND == GetDlgItem(h, TRACK) => {
            let level = pos(h);
            let new = slider::opacity_at(level);
            let old = opacity();
            if new != old {
                PREVIEW.set(Some(new));
                show_value(h, level);
                repaint((old == 100) != (new == 100));
            }
            1
        }
        WM_COMMAND => match ((wp & 0xffff) as i32, wp >> 16) {
            (IDOK, 0) => {
                if crate::mac() {
                    EndDialog(h, IDCANCEL as isize);
                    return 1;
                }
                if let Some(next) = slider::changed_opacity(i18n::style::bar_opacity(), pos(h)) {
                    if locked(h) { return 1 }
                    if let Err(e) = i18n::style::try_set_bar_opacity(next) {
                        message(h, &tf!("Не удалось сохранить прозрачность панели: {}", "Could not save taskbar transparency: {}", e));
                        return 1;
                    }
                    i18n::style::broadcast();
                }
                EndDialog(h, IDOK as isize);
                1
            }
            (IDCANCEL, 0) => {
                EndDialog(h, IDCANCEL as isize);
                1
            }
            _ => 0,
        },
        WM_CLOSE => {
            EndDialog(h, IDCANCEL as isize);
            1
        }
        _ => 0,
    }
}
