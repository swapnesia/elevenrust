//! The wallpaper-follow control and its status text, separate from wallpaper ownership and policy.
use winrust_common::Lang;

pub(crate) struct WallpaperCopy {
    pub(crate) section: &'static str,
    pub(crate) toggle: &'static str,
    pub(crate) help: [&'static str; 2],
    save_error: &'static str,
}

pub(crate) fn current() -> WallpaperCopy { in_language(winrust_common::lang!()) }

pub(crate) fn save_error(error: &std::io::Error) -> String {
    format!("{}: {error}", current().save_error)
}

fn in_language(lang: Lang) -> WallpaperCopy {
    let (section, toggle, when, scope, save_error) = match lang {
        Lang::En => ("Desktop background", "Match built-in wallpaper to theme",
            "Updates when the color mode or accent changes.", "Personal wallpapers stay unchanged.",
            "Couldn't save the wallpaper setting"),
        Lang::Ru => ("Фон рабочего стола", "Подстраивать обои под тему",
            "Встроенные обои меняют цвет вместе с темой или акцентом.", "Личные обои не меняются.",
            "Не удалось сохранить настройку обоев"),
        Lang::Ja => ("デスクトップの背景", "内蔵壁紙をテーマに合わせる",
            "配色モードやアクセントカラーが変わると更新します。", "個人の壁紙は変更しません。",
            "壁紙の設定を保存できませんでした"),
        Lang::Pt => ("Plano de fundo da área de trabalho", "Ajustar o papel de parede incluído ao tema",
            "Atualiza ao mudar o modo de cor ou a cor de destaque.", "Seus papéis de parede pessoais não mudam.",
            "Não foi possível salvar a configuração do papel de parede"),
        Lang::Zh => ("桌面背景", "让内置壁纸跟随主题",
            "颜色模式或强调色更改时自动更新。", "个人壁纸保持不变。",
            "无法保存壁纸设置"),
        Lang::Cs => ("Pozadí plochy", "Přizpůsobit vestavěnou tapetu motivu",
            "Přizpůsobí se režimu barev a barvě zvýraznění.", "Vlastní tapety zůstanou beze změny.",
            "Nastavení tapety se nepodařilo uložit"),
        Lang::Es => ("Fondo de escritorio", "Adaptar el fondo incluido al tema",
            "Se actualiza al cambiar el modo de color o el acento.", "Los fondos personales no cambian.",
            "No se pudo guardar la configuración del fondo"),
        Lang::De => ("Desktophintergrund", "Integrierten Hintergrund ans Design anpassen",
            "Aktualisiert sich bei Farbmodus- oder Akzentwechsel.", "Eigene Hintergrundbilder bleiben unverändert.",
            "Die Hintergrundeinstellung konnte nicht gespeichert werden"),
        Lang::Fr => ("Arrière-plan du bureau", "Adapter le fond d’écran intégré au thème",
            "S’actualise si le mode couleur ou l’accent change.", "Les fonds personnels restent inchangés.",
            "Impossible d’enregistrer le réglage du fond d’écran"),
        Lang::Tr => ("Masaüstü arka planı", "Yerleşik duvar kâğıdını temaya uydur",
            "Renk modu veya vurgu rengi değiştiğinde güncellenir.", "Kişisel duvar kâğıtları değişmez.",
            "Duvar kâğıdı ayarı kaydedilemedi"),
        Lang::ZhTw => ("桌面背景", "讓內建桌布配合佈景主題",
            "色彩模式或輔色變更時自動更新。", "個人桌布不會變更。",
            "無法儲存桌布設定"),
        Lang::Uk => ("Шпалери", "Узгодити шпалери з темою", "Оновлення при зміні кольору або акценту.", "Власні фотографії не зміняться.", "Не вдалося зберегти шпалери"),
        Lang::Ar => ("الخلفية", "مطابقة الخلفية المدمجة مع السمة", "تتغير عند تغيير اللون أو السمة.", "تبقى صورك كما هي.", "تعذّر حفظ إعداد الخلفية"),
        Lang::Pl => ("Tapeta", "Dopasuj wbudowaną tapetę do motywu", "Aktualizuj po zmianie trybu lub akcentu.", "Własne zdjęcia pozostają bez zmian.", "Nie udało się zapisać ustawienia tapety"),
        Lang::Ko => ("바탕 화면 배경", "기본 배경 화면을 테마에 맞추기",
            "색 모드나 강조 색이 바뀌면 자동으로 업데이트됩니다.", "개인 배경 화면은 바뀌지 않습니다.",
            "배경 화면 설정을 저장하지 못했습니다"),
    };
    WallpaperCopy { section, toggle, help: [when, scope], save_error }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use crate::{Op, Row};

    #[test]
    fn wallpaper_follow_copy_covers_every_supported_language() {
        let mut labels = HashSet::new();
        let mut help = HashSet::new();
        let mut errors = HashSet::new();
        let mut lang = Lang::En;
        for code in ["en","ru","ja","pt","zh","cs","es","de","fr","tr","zh-TW","ko","uk","ar","pl"] {
            assert_eq!(Lang::parse(code),lang);
            let copy = in_language(lang);
            let [heading, switch] = super::super::wallpaper_follow_rows(&copy);
            assert!(matches!(heading, Row::Header(ref title) if title == copy.section));
            assert!(matches!(switch, Row::Switch(ref label, _, Op::WallpaperColors) if label == copy.toggle));
            for text in [copy.section, copy.toggle, copy.help[0], copy.help[1], copy.save_error] {
                assert!(!text.trim().is_empty() && !text.contains(['\n', '\r', '\u{fffd}']), "{code}");
            }
            assert!(labels.insert(copy.toggle) && help.insert(copy.help) && errors.insert(copy.save_error), "{code} uses a fallback");
            lang = lang.next();
        }
        assert_eq!(lang,Lang::En);
        // Keep a direct semantic check for the two locales used by the primary release and tester.
        let en = in_language(Lang::En);
        assert!(en.toggle.contains("built-in") && en.help[0].contains("accent") && en.help[1].contains("unchanged"));
        let ru = in_language(Lang::Ru);
        assert!(ru.help[0].contains("акцент") && ru.help[1].contains("не меняются"));
    }

    #[test]
    fn every_localized_wallpaper_label_and_help_fits_beside_the_switch_at_normal_width() {
        use crate::draw::{text_width, wallpaper_follow_text_boxes};
        use windows_sys::Win32::{Foundation::RECT, Graphics::Gdi::*};
        unsafe {
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            assert!(!dc.is_null());
            let face = crate::wide("Segoe UI");
            for dpi in [96,144,192] {
                let px = |n| n * dpi / 96;
                // A 600px logical Settings client: actual 64px outer padding, 32px inner padding.
                let ink = RECT { left:px(48), top:0, right:px(552), bottom:px(crate::ROW_H) };
                let boxes = wallpaper_follow_text_boxes(ink,dpi);
                assert_eq!(boxes[2].bottom,ink.bottom);
                assert!(boxes.windows(2).all(|r| r[0].bottom <= r[1].top));
                let font = |n:f32| CreateFontW(-(n*dpi as f32/96.).round() as i32,0,0,0,400,0,0,0,1,0,0,5,0,face.as_ptr());
                let body=font(14.5); let small=font(12.);
                assert!(!body.is_null() && !small.is_null());
                let prev=SelectObject(dc,body as _);
                let mut lang=Lang::En;
                loop {
                    let c=in_language(lang);
                    for ((font,label), rect) in [(body,c.toggle),(small,c.help[0]),(small,c.help[1])].into_iter().zip(boxes) {
                        let width = text_width(dc,font as _,label);
                        assert!(width>0 && width<=rect.right-rect.left,"{lang:?} text overlaps the switch at {dpi} dpi: {label}");
                    }
                    lang=lang.next();
                    if lang==Lang::En { break; }
                }
                SelectObject(dc,prev);
                DeleteObject(body as _); DeleteObject(small as _);
            }
            DeleteDC(dc);
        }
    }
}
