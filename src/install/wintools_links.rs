use winrust_common::{Lang, tables};

/// (Russian name, English name, tool); the position + 1 is the icon in wintools.exe.
pub(crate) const WT_LINKS: [(&str, &str, &str); 9] = [
    ("Блокнот ElevenRust", "ElevenRust Notepad", "notepad"),
    ("Калькулятор ElevenRust", "ElevenRust Calculator", "calc"),
    ("Редактор реестра ElevenRust", "ElevenRust Registry Editor", "regedit"),
    ("Просмотр событий ElevenRust", "ElevenRust Event Viewer", "events"),
    ("Диспетчер устройств ElevenRust", "ElevenRust Device Manager", "devices"),
    ("Управление дисками ElevenRust", "ElevenRust Disk Management", "disks"),
    ("Плеер ElevenRust", "ElevenRust Player", "player"),
    ("Уведомления ElevenRust", "ElevenRust Notifications", "notify"),
    ("Командная строка ElevenRust", "ElevenRust Command Prompt", "terminal"),
];

pub(crate) fn names(ru: &'static str, en: &'static str) -> Vec<&'static str> {
    // A pin may use an earlier UI language. Keep the two original names and
    // follow the installer's language cycle, including future additions.
    let mut names = vec![ru, en];
    let mut lang = Lang::En;
    loop {
        if let Some(name) = tables::text(lang, en) {
            if !names.contains(&name) { names.push(name); }
        }
        lang = lang.next();
        if lang == Lang::En { break; }
    }
    names
}

/// Only replace the old labels the installer shipped, never an owner's custom Windows display name.
pub(crate) fn migrated_label(registered: &str, old: &str) -> Option<String> {
    use winrust_common::assoc::{display_app, PV_APP};
    if registered == PV_APP {
        return (old == PV_APP).then(|| display_app(PV_APP).to_owned());
    }
    let (ru, en, _) = WT_LINKS.iter().copied().find(|(_, en, _)| en.replace("ElevenRust", "WinRust") == registered)?;
    names(ru, en).into_iter().find(|name| name.replace("ElevenRust", "WinRust") == old).map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capability_upgrade_respects_localization_and_user_names() {
        assert_eq!(migrated_label("WinRust Notepad", "Блокнот WinRust").as_deref(), Some("Блокнот ElevenRust"));
        assert_eq!(migrated_label("WinRust Player", "WinRust 媒體播放器").as_deref(), Some("ElevenRust 媒體播放器"));
        assert_eq!(migrated_label("WinRust Notepad", "مفكرة WinRust").as_deref(), Some("مفكرة ElevenRust"));
        assert_eq!(migrated_label("WinRust Player", "مشغّل WinRust").as_deref(), Some("مشغّل ElevenRust"));
        assert_eq!(migrated_label("WinRust Player", "مشغّل WinRust المخصص"), None);
        assert_eq!(migrated_label("WinRust Photo Viewer", "WinRust Photo Viewer").as_deref(), Some("ElevenRust Photo Viewer"));
        assert_eq!(migrated_label("WinRust Notepad", "My editor (WinRust)"), None);
        assert_eq!(migrated_label("WinRust Notepad", "ElevenRust Notepad"), None);
        assert_eq!(migrated_label("Other", "WinRust Player"), None);
    }

    #[test]
    fn every_language_has_a_known_shortcut_for_each_tool() {
        let mut all = std::collections::HashSet::new();
        for (ru, en, tool) in WT_LINKS {
            let candidates = names(ru, en);
            let mut lang = Lang::En;
            loop {
                let fallback = if lang == Lang::Ru { ru } else { en };
                let name = tables::text(lang, en).unwrap_or(fallback);
                assert!(candidates.contains(&name), "{tool}: {lang:?} {name}");
                assert!(name.contains("ElevenRust") && !name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']));
                if !matches!(lang, Lang::Ru | Lang::En) {
                    assert!(tables::text(lang, en).is_some(), "{tool}: {lang:?} missing");
                }
                lang = lang.next();
                if lang == Lang::En { break; }
            }
            assert!(candidates.contains(&en) && candidates.contains(&ru));
            for name in candidates {
                assert!(all.insert(name.to_lowercase()), "duplicate shortcut: {name}");
            }
        }
    }
}
