use winrust_common::Lang;

/// Feedback for a language preference write, in the language the user selected.
pub fn save_message(lang: Lang, saved: bool) -> &'static str {
    use Lang::*;
    if saved {
        match lang {
            En => "Language preference saved. Untranslated text appears in English.",
            Ru => "Язык интерфейса сохранён. Непереведённый текст отображается на английском.",
            Ja => "表示言語の設定を保存しました。未翻訳のテキストは英語で表示されます。",
            Pt => "Preferência de idioma salva. O texto não traduzido aparece em inglês.",
            Zh => "语言偏好已保存。未翻译的文本会以英语显示。",
            Cs => "Preferovaný jazyk byl uložen. Nepřeložený text se zobrazuje anglicky.",
            Es => "Se guardó el idioma preferido. El texto sin traducir aparece en inglés.",
            De => "Spracheinstellung gespeichert. Nicht übersetzte Texte werden auf Englisch angezeigt.",
            Fr => "La langue préférée a été enregistrée. Les textes non traduits s’affichent en anglais.",
            Tr => "Dil tercihi kaydedildi. Çevrilmemiş metinler İngilizce gösterilir.",
            ZhTw => "已儲存語言偏好。未翻譯的文字會以英文顯示。",
            Uk => "Мову збережено. Для неперекладеного тексту використовується англійська.",
            Ar => "تم حفظ اللغة. يظهر النص غير المترجم بالإنجليزية.",
            Pl => "Zapisano język. Brakujące tłumaczenia pojawią się po angielsku.",
            Ko => "언어 설정을 저장했습니다. 번역되지 않은 텍스트는 영어로 표시됩니다.",
        }
    } else {
        match lang {
            En => "Could not save the language preference. Other ElevenRust apps will keep their previous language.",
            Ru => "Не удалось сохранить язык. Другие приложения ElevenRust продолжат использовать прежний язык.",
            Ja => "表示言語の設定を保存できませんでした。他の ElevenRust アプリはこれまでの言語を使い続けます。",
            Pt => "Não foi possível salvar o idioma. Os outros aplicativos do ElevenRust manterão o idioma anterior.",
            Zh => "无法保存语言偏好。其他 ElevenRust 应用将继续使用原来的语言。",
            Cs => "Jazyk se nepodařilo uložit. Ostatní aplikace ElevenRust budou dál používat původní jazyk.",
            Es => "No se pudo guardar el idioma. Las demás aplicaciones de ElevenRust seguirán usando el idioma anterior.",
            De => "Die Spracheinstellung konnte nicht gespeichert werden. Andere ElevenRust-Apps behalten ihre bisherige Sprache.",
            Fr => "Impossible d’enregistrer la langue. Les autres applications ElevenRust conservent leur langue précédente.",
            Tr => "Dil tercihi kaydedilemedi. Diğer ElevenRust uygulamaları önceki dili kullanmaya devam edecek.",
            ZhTw => "無法儲存語言偏好。其他 ElevenRust 應用程式會繼續使用原本的語言。",
            Uk => "Не вдалося зберегти мову. Інші програми збережуть попередню мову.",
            Ar => "تعذّر حفظ اللغة. ستحتفظ التطبيقات الأخرى بلغتها السابقة.",
            Pl => "Nie udało się zapisać języka. Inne aplikacje zachowają poprzedni język.",
            Ko => "언어 설정을 저장하지 못했습니다. 다른 ElevenRust 앱은 기존 언어를 계속 사용합니다.",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::save_message;
    use winrust_common::Lang;
    use std::collections::HashSet;

    #[test]
    fn feedback_does_not_promise_full_translation_or_a_failed_save() {
        assert_eq!(save_message(Lang::En, true), "Language preference saved. Untranslated text appears in English.");
        assert_eq!(save_message(Lang::En, false), "Could not save the language preference. Other ElevenRust apps will keep their previous language.");
    }

    #[test]
    fn every_selectable_language_has_its_own_save_and_error_message() {
        let languages = [Lang::En, Lang::Ru, Lang::Ja, Lang::Pt, Lang::Zh, Lang::Cs, Lang::Es, Lang::De, Lang::Fr, Lang::Tr, Lang::ZhTw, Lang::Ko, Lang::Uk, Lang::Ar, Lang::Pl];
        for saved in [false, true] {
            let labels: HashSet<_> = languages.iter().map(|&lang| save_message(lang, saved)).collect();
            assert_eq!(labels.len(), languages.len());
            assert!(labels.iter().all(|label| !label.trim().is_empty()));
        }
    }
}
