//! WinRust-only appearance draft. Changes take effect outside this preview after Apply.
use super::*;
use std::cell::Cell;
use winrust_common::style::{self as st, Appearance, AppearanceMode};

const MODES: [AppearanceMode; 4] = [AppearanceMode::Theme, AppearanceMode::System, AppearanceMode::Light, AppearanceMode::Dark];

thread_local! { static DRAFT: Cell<Option<Appearance>> = const { Cell::new(None) }; }

fn with_accent(current: Appearance, choice: usize, picked: Option<u32>) -> Option<Appearance> {
    let accent = match choice {
        0 => None,
        1 => Some(picked?),
        _ => return None,
    };
    Some(Appearance { accent, ..current })
}


fn current() -> Appearance {
    DRAFT.get().unwrap_or_else(st::editor_appearance)
}

fn system_label() -> &'static str {
    t!("Как в Windows", "Follow Windows", ja: "Windows に合わせる", pt: "Seguir o Windows", zh: "跟随 Windows", es: "Seguir a Windows", de: "Wie Windows", fr: "Suivre Windows", tr: "Windows'u izle", tw: "跟隨 Windows", ko: "Windows 설정 따르기")
}

fn theme_label() -> &'static str {
    t!("Из выбранной темы", "From selected theme", ja: "選んだテーマに従う", pt: "Do tema selecionado", zh: "跟随所选主题",
        es: "Del tema seleccionado", de: "Aus dem gewählten Design", fr: "Du thème sélectionné",
        tr: "Seçili temadan", tw: "跟隨所選主題", ko: "선택한 테마 따르기")
}

fn inherited_accent_label(mode: AppearanceMode) -> &'static str {
    if mode == AppearanceMode::Theme { theme_label() } else { system_label() }
}

fn mode_name(mode: AppearanceMode) -> &'static str {
    match mode {
        AppearanceMode::System => system_label(),
        AppearanceMode::Theme => theme_label(),
        AppearanceMode::Light => t!("Светлый", "Light", ja: "ライト", pt: "Claro", zh: "浅色", es: "Claro", de: "Hell", fr: "Clair", tr: "Açık", tw: "淺色", ko: "라이트"),
        AppearanceMode::Dark => t!("Тёмный", "Dark", ja: "ダーク", pt: "Escuro", zh: "深色", es: "Oscuro", de: "Dunkel", fr: "Sombre", tr: "Koyu", tw: "深色", ko: "다크"),
    }
}

fn mode_value() -> String {
    mode_name(current().mode).into()
}

fn accent_value() -> String {
    let a = current();
    if let Some(color) = a.accent {
        st::format_accent(color)
    } else {
        format!("{} · {}", inherited_accent_label(a.mode), st::format_accent(st::preview_appearance(a).accent))
    }
}

pub(super) fn rows() -> Vec<Row> {
    vec![
        Row::Header(t!("Тема ElevenRust", "ElevenRust theme").into()),
        Row::Cycle(t!("Режим оформления", "Appearance mode").into(), mode_value, Op::AppearanceMode),
        Row::Cycle(t!("Цвет акцента", "Accent color").into(), accent_value, Op::AppearanceAccent),
        Row::ThemePreview(0),
        Row::ThemePreview(1),
        Row::Item(t!("Применить тему", "Apply theme").into(), "Ctrl+S".into(), Cmd::ApplyAppearance),
        Row::Item(t!("Отменить изменения", "Discard changes").into(), String::new(), Cmd::DiscardAppearance),
        Row::Info(t!("Клавиши редактора", "Editor shortcuts").into(), t!("Ctrl+M · режим, Ctrl+K · цвет", "Ctrl+M · mode, Ctrl+K · color").into()),
    ]
}

pub(super) fn choices(mode: bool) -> (Vec<String>, Option<usize>) {
    let current = current();
    if mode {
        (MODES.map(|m| mode_name(m).into()).into(), MODES.iter().position(|&m| m == current.mode))
    } else {
        (vec![inherited_accent_label(current.mode).into(), t!("Выбрать цвет…", "Choose a color…", ja: "色を選ぶ…", pt: "Escolher cor…", zh: "选择颜色…", es: "Elegir color…", de: "Farbe auswählen …", fr: "Choisir une couleur…", tr: "Renk seç…", tw: "選擇顏色…", ko: "색 선택…").into()], Some(usize::from(current.accent.is_some())))
    }
}

unsafe fn open_color_picker(hwnd: HWND, color: u32) -> Option<u32> {
    use windows_sys::Win32::UI::Controls::Dialogs::{CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW, ChooseColorW};
    let mut custom = [0x00ff_ffffu32; 16];
    let mut cc = CHOOSECOLORW {
        lStructSize: size_of::<CHOOSECOLORW>() as u32,
        hwndOwner: hwnd,
        rgbResult: color,
        lpCustColors: custom.as_mut_ptr(),
        Flags: CC_FULLOPEN | CC_RGBINIT,
        ..Default::default()
    };
    (unsafe { ChooseColorW(&mut cc) } != 0).then_some(cc.rgbResult)
}

pub(super) unsafe fn select(hwnd: HWND, mode: bool, i: usize) {
    let prior = current();
    let change = if mode {
        MODES.get(i).map(|&mode| Appearance { mode, ..prior })
    } else {
        let picked = if i == 1 {
            unsafe { open_color_picker(hwnd, st::preview_appearance(prior).accent) }
        } else {
            None
        };
        with_accent(prior, i, picked)
    };
    if let Some(selected) = change {
        DRAFT.set(Some(selected));
    }
}

pub(super) fn apply() {
    let Some(chosen) = DRAFT.get() else { return };
    match st::try_set_appearance(chosen) {
        Ok(()) => {
            DRAFT.set(None);
            note(t!("Тема ElevenRust применена.", "ElevenRust theme applied.").into());
        }
        Err(e) => note(tf!("Не удалось сохранить тему ElevenRust: {}", "Could not save the ElevenRust theme: {}", e)),
    }
}

pub(super) fn has_draft() -> bool { DRAFT.get().is_some() }

pub(super) fn discard() {
    DRAFT.set(None);
}

/// Shortcut only when the theme editor rows are present on the current page.
pub(super) unsafe fn key(hwnd: HWND, wp: u16) -> bool {
    let op = match wp {
        0x4d => Op::AppearanceMode,   // Ctrl+M
        0x4b => Op::AppearanceAccent, // Ctrl+K
        0x53 => Op::AppearanceMode,   // Ctrl+S, only on the same page
        _ => return false,
    };
    let row = APP.with_borrow_mut(|a| {
        if a.home || a.prompt.is_some() || a.pending != 0 {
            return None;
        }
        let row = a.pages.get(a.page)?.rows.iter().position(|r| match op {
            Op::AppearanceMode => matches!(r, Row::Cycle(_, _, Op::AppearanceMode)),
            _ => matches!(r, Row::Cycle(_, _, Op::AppearanceAccent)),
        })?;
        a.scroll = 0;
        a.pick = None;
        Some(row)
    });
    let Some(row) = row else { return false };
    if wp == 0x53 {
        apply();
    } else {
        unsafe { open_pick(hwnd, op, row) };
    }
    unsafe { InvalidateRect(hwnd, null(), 0) };
    true
}

fn preview_box(r: [i32; 4], dpi: i32) -> Option<[i32; 4]> {
    let p = |v| v * dpi.max(1) / 96;
    let [l, t, rt, b] = r;
    let rect = [l + p(16), t + p(8), rt - p(16), b - p(8)];
    (rect[2] - rect[0] >= p(120) && rect[3] - rect[1] >= p(64)).then_some(rect)
}

pub(super) unsafe fn preview(dc: HDC, r: RECT, font: isize, dpi: i32) {
    let p = |v| v * dpi.max(1) / 96;
    let Some([l, t, rt, b]) = preview_box([r.left, r.top, r.right, r.bottom], dpi) else { return };
    let rect = |left, top, right, bottom| RECT { left, top, right, bottom };
    let pal = st::preview_appearance(current());
    let heading = if DRAFT.get().is_some() {
        t!("Предпросмотр · не сохранено", "Preview · not applied")
    } else {
        t!("Предпросмотр темы", "Theme preview")
    };
    unsafe {
        draw::shape(dc, rect(l, t, rt, b), pal.line, p(14));
        draw::shape(dc, rect(l + 1, t + 1, rt - 1, b - 1), pal.bg, p(13));
        draw::text(dc, font, heading, rect(l + p(12), t + p(2), rt - p(12), t + p(22)), pal.text, DT_LEFT);
        // A selected list row and a miniature taskbar, both using the draft accent.
        let mid = (l + rt) / 2;
        draw::shape(dc, rect(l + p(10), t + p(25), rt - p(10), t + p(44)), pal.hover, p(6));
        draw::shape(dc, rect(l + p(10), t + p(25), l + p(13), t + p(44)), pal.accent, p(3));
        draw::text(dc, font, t!("Выбранный файл", "Selected file"), rect(l + p(20), t + p(25), rt - p(14), t + p(44)), pal.text, DT_LEFT);
        draw::shape(dc, rect(l + p(10), b - p(18), rt - p(10), b - p(5)), pal.active, p(6));
        for (x, color) in [(mid - p(16), pal.accent), (mid - p(3), pal.text), (mid + p(10), pal.dim)] {
            draw::shape(dc, rect(x, b - p(15), x + p(6), b - p(8)), color, p(2));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abandoning_a_theme_draft_does_not_publish_it() {
        DRAFT.set(Some(Appearance { mode: AppearanceMode::Dark, accent: Some(0x00332211) }));
        assert!(has_draft());
        discard();
        assert!(!has_draft());
    }

    #[test]
    fn preview_uses_scaled_insets_and_rejects_a_too_narrow_card() {
        assert_eq!(preview_box([0, 0, 240, 100], 96), Some([16, 8, 224, 92]));
        assert_eq!(preview_box([0, 0, 360, 150], 144), Some([24, 12, 336, 138]));
        assert_eq!(preview_box([0, 0, 480, 200], 192), Some([32, 16, 448, 184]));
        assert_eq!(preview_box([0, 0, 140, 100], 96), None);
    }

    #[test]
    fn accent_edit_preserves_mode_and_cancel_is_not_inheritance() {
        let dark = Appearance { mode: AppearanceMode::Dark, accent: Some(0x00332211) };
        assert_eq!(with_accent(dark, 0, None), Some(Appearance { accent: None, ..dark }));
        assert_eq!(with_accent(dark, 1, Some(0x00665544)), Some(Appearance { accent: Some(0x00665544), ..dark }));
        assert_eq!(with_accent(dark, 1, None), None);
        assert_eq!(with_accent(dark, 2, Some(0x00665544)), None);
    }
}