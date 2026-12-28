// Cleaner for ordinary users: every item says what it is, how risky it is and how it goes away.
// Safe/Rebuild items regenerate on their own and are picked by default; Ask items (old files, recycle bin, Windows.old)
// are only removed when chosen. Files go to a per-drive quarantine for 30 days (`--restore`, `--purge`).
// shortcuts: Windows.old/SoftwareDistribution may need ownership rights (reported as "partly kept");
// leftovers of uninstalled programs in AppData are not detected; no restore point is created (quarantine instead).
use super::*;
use std::{cmp::Reverse, time::{Duration, SystemTime, UNIX_EPOCH}};
use windows_sys::Win32::System::Console::{ENABLE_VIRTUAL_TERMINAL_PROCESSING, GetConsoleMode, GetStdHandle, STD_OUTPUT_HANDLE, SetConsoleMode};

const QUAR_DAYS: u64 = 30;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Risk { Safe, Rebuild, Ask }
#[derive(Clone, Copy, PartialEq, Eq)]
enum How { Wipe, WipeOldTemp, Remove, Quarantine }

struct Item { risk: Risk, how: How, label: String, note: &'static str, paths: Vec<PathBuf>, bytes: u64 }

fn size_of(p: &Path) -> u64 { if p.is_dir() { dir_size(p) } else { p.metadata().map_or(0, |m| m.len()) } }

fn now() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()) }

/// True when nothing touched the file (written, read, created) for `days`.
fn quiet_for(m: &fs::Metadata, days: u64) -> bool {
    [m.modified(), m.accessed(), m.created()].into_iter().flatten().max()
        .is_some_and(|t| t.elapsed().is_ok_and(|e| e > Duration::from_secs(days * 86400)))
}

fn plain_temp_attributes(attributes: u32) -> bool {
    attributes & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT == 0
}

fn plain_temp_dir(p: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    p.is_absolute() && p.parent().is_some() && p.ancestors().all(|d| fs::symlink_metadata(d).is_ok_and(|m| m.is_dir() && plain_temp_attributes(m.file_attributes())))
}

fn old_temp_file(m: &fs::Metadata, as_of: SystemTime) -> bool {
    use std::os::windows::fs::MetadataExt;
    m.is_file() && plain_temp_attributes(m.file_attributes())
        && [m.created(), m.modified(), m.accessed()].into_iter().all(|stamp| stamp.is_ok_and(|t|
            as_of.duration_since(t).is_ok_and(|age| age >= Duration::from_secs(86400))))
}

/// An old directory may contain a freshly edited attachment or active installer. Never descend into it.
fn old_temp_files(dir: &Path, as_of: SystemTime) -> Vec<(PathBuf, u64)> {
    if !plain_temp_dir(dir) { return Vec::new(); }
    fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| {
        let m = e.metadata().ok()?;
        old_temp_file(&m, as_of).then(|| (e.path(), m.len()))
    }).collect()
}

fn wipe_old_temp(dir: &Path) {
    for (p, _) in old_temp_files(dir, SystemTime::now()) {
        if plain_temp_dir(dir) && fs::symlink_metadata(&p).is_ok_and(|m| old_temp_file(&m, SystemTime::now())) {
            let _ = fs::remove_file(p);
        }
    }
}

fn cleanable_size(how: How, p: &Path) -> u64 {
    if how == How::WipeOldTemp {
        old_temp_files(p, SystemTime::now()).into_iter().map(|(_, size)| size).sum()
    } else { size_of(p) }
}

/// A dir is idle when it and its direct children (release/, debug/, .package-lock.json...) are quiet for `days`.
fn idle(p: &Path, days: u64) -> bool {
    p.metadata().is_ok_and(|m| quiet_for(&m, days)) && fs::read_dir(p).into_iter().flatten().flatten().all(|e| e.metadata().is_ok_and(|m| quiet_for(&m, days)))
}

fn subdirs(base: &Path, pred: impl Fn(&str) -> bool) -> Vec<PathBuf> {
    fs::read_dir(base).into_iter().flatten().flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()) && pred(&e.file_name().to_string_lossy())).map(|e| e.path()).collect()
}

/// The known places. Paths that do not exist are dropped later, so rules for software you do not have cost nothing.
fn rules(user_paths: bool) -> Vec<Item> {
    let var = |k: &str| env::var_os(k).map(PathBuf::from);
    let user = |k| if user_paths { var(k) } else { None };
    let (local, roam, home, win, pdata) = (user("LOCALAPPDATA"), user("APPDATA"), user("USERPROFILE"), var("SystemRoot"), var("ProgramData"));
    let at = |b: &Option<PathBuf>, rel: &[&str]| -> Vec<PathBuf> { b.iter().flat_map(|b| rel.iter().map(move |r| b.join(r))).collect() };
    let mut v: Vec<Item> = vec![];
    let mut add = |how, risk, label: &str, note, paths: Vec<PathBuf>| v.push(Item { risk, how, label: label.into(), note, paths, bytes: 0 });

    add(How::WipeOldTemp, Risk::Safe, t!("Временные файлы", "Temporary files", ja: "一時ファイル", pt: "Arquivos temporários", zh: "临时文件", es: "Archivos temporales", de: "Temporäre Dateien", fr: "Fichiers temporaires", tr: "Geçici dosyalar", tw: "暫存檔", ar: "الملفات المؤقتة", uk: "Тимчасові файли", pl: "Pliki tymczasowe"), t!("Мусор от программ и установщиков. Программы создадут нужное заново.", "Junk left by programs and installers. Programs will recreate what they need.", ja: "プログラムやインストーラーが残した不要ファイルです。必要なものはプログラムが再作成します。", pt: "Lixo deixado por programas e instaladores. Os programas recriam o que precisarem.", zh: "程序和安装程序留下的垃圾文件。程序会重新创建所需内容。", es: "Restos que dejan los programas y los instaladores. Los programas vuelven a crear lo que necesitan.", de: "Überreste von Programmen und Installationsprogrammen. Programme erstellen bei Bedarf neu, was sie brauchen.", fr: "Fichiers inutiles laissés par les programmes et les installeurs. Les programmes recréeront ce dont ils ont besoin.", tr: "Programların ve kurucuların bıraktığı kalıntılar. Gerekeni yeniden oluştururlar.", tw: "程式與安裝程式留下的垃圾檔案。程式需要時會自行重新建立。", ar: "مخلّفات تركتها البرامج والمثبّتات. ستعيد البرامج إنشاء ما تحتاجه.", uk: "Залишки від програм та інсталяторів. Програми створять потрібне знову.", pl: "Śmieci pozostawione przez programy i instalatory. Programy odtworzą to, czego potrzebują."),
        [user("TEMP").into_iter().collect::<Vec<_>>(), at(&win, &["Temp"])].concat());
    add(How::Wipe, Risk::Safe, t!("Отчёты об ошибках и дампы падений", "Error reports and crash dumps", ja: "エラーレポートとクラッシュダンプ", pt: "Relatórios de erros e despejos de falhas", zh: "错误报告和崩溃转储", es: "Informes de errores y volcados de bloqueo", de: "Fehlerberichte und Absturzabbilder", fr: "Rapports d’erreurs et vidages sur incident", tr: "Hata raporları ve çökme dökümleri", tw: "錯誤報告與損毀傾印", ar: "تقارير الأخطاء وملفات تفريغ الأعطال", uk: "Звіти про помилки та дампи збоїв", pl: "Raporty o błędach i zrzuty awaryjne"), t!("Данные о сбоях программ для разработчиков. Вам они не нужны.", "Program crash data for developers. You do not need it.", ja: "開発者向けのプログラムのクラッシュデータです。通常は不要です。", pt: "Dados de falhas de programas para desenvolvedores. Você não precisa deles.", zh: "供开发者使用的程序崩溃数据。你不需要它。", es: "Datos de bloqueos de programas para sus desarrolladores. No los necesitas.", de: "Absturzdaten von Programmen für Entwickler. Sie brauchen sie nicht.", fr: "Données de plantage des programmes destinées aux développeurs. Vous n’en avez pas besoin.", tr: "Geliştiriciler için program çökme verileri. Bunlara ihtiyacın yok.", tw: "供開發人員使用的程式當機資料。您不需要這些檔案。", ar: "بيانات أعطال البرامج للمطوّرين. لا تحتاجها.", uk: "Дані про збої програм для розробників. Вам вони не потрібні.", pl: "Dane o awariach programów dla programistów. Nie są Ci potrzebne."),
        [at(&pdata, &["Microsoft/Windows/WER/ReportArchive", "Microsoft/Windows/WER/ReportQueue"]), at(&local, &["CrashDumps"]), at(&win, &["Minidump"])].concat());
    add(How::Wipe, Risk::Safe, t!("Кеш обновлений Windows", "Windows Update cache", ja: "Windows Update のキャッシュ", pt: "Cache do Windows Update", zh: "Windows 更新缓存", es: "Caché de Windows Update", de: "Windows-Update-Cache", fr: "Cache de Windows Update", tr: "Windows Update önbelleği", tw: "Windows Update 快取", ar: "ذاكرة Windows Update المؤقتة", uk: "Кеш оновлень Windows", pl: "Pamięć podręczna Windows Update"), t!("Уже установленные обновления. Что понадобится, Windows скачает заново.", "Updates that are already installed. Windows re-downloads what it needs.", ja: "インストール済みの更新プログラムです。必要なものは Windows が再ダウンロードします。", pt: "Atualizações já instaladas. O Windows baixa de novo o que precisar.", zh: "已安装的更新。Windows 会重新下载所需内容。", es: "Actualizaciones que ya están instaladas. Windows vuelve a descargar lo que necesite.", de: "Bereits installierte Updates. Was benötigt wird, lädt Windows erneut herunter.", fr: "Mises à jour déjà installées. Windows retéléchargera ce dont il a besoin.", tr: "Zaten yüklenmiş güncellemeler. Gerekeni Windows yeniden indirir.", tw: "已安裝的更新。Windows 需要時會重新下載。", ar: "التحديثات المثبّتة بالفعل. يعيد Windows تنزيل ما يحتاجه.", uk: "Уже встановлені оновлення. Усе потрібне Windows завантажить повторно.", pl: "Aktualizacje, które są już zainstalowane. Windows pobierze ponownie to, czego potrzebuje."),
        at(&win, &["SoftwareDistribution/Download", "ServiceProfiles/NetworkService/AppData/Local/Microsoft/Windows/DeliveryOptimization/Cache"]));
    add(How::WipeOldTemp, Risk::Safe, t!("Кеш интернета Windows", "Windows internet cache", ja: "Windows のインターネット キャッシュ", pt: "Cache de internet do Windows", zh: "Windows 互联网缓存", es: "Caché de internet de Windows", de: "Windows-Internet-Cache", fr: "Cache Internet de Windows", tr: "Windows internet önbelleği", tw: "Windows 網際網路快取", ar: "ذاكرة Windows المؤقتة للإنترنت", uk: "Кеш інтернету Windows", pl: "Internetowa pamięć podręczna Windows"), t!("Временные копии страниц и картинок для системных программ.", "Temporary copies of pages and images for system programs.", ja: "システム プログラム用のページと画像の一時コピーです。", pt: "Cópias temporárias de páginas e imagens para programas do sistema.", zh: "系统程序使用的页面和图片临时副本。", es: "Copias temporales de páginas e imágenes para programas del sistema.", de: "Temporäre Kopien von Seiten und Bildern für Systemprogramme.", fr: "Copies temporaires de pages et d’images utilisées par les programmes système.", tr: "Sistem programları için sayfa ve resimlerin geçici kopyaları.", tw: "系統程式使用的網頁與圖片暫存複本。", ar: "نسخ مؤقتة من الصفحات والصور لبرامج النظام.", uk: "Тимчасові копії сторінок і зображень для системних програм.", pl: "Tymczasowe kopie stron i obrazów dla programów systemowych."), at(&local, &["Microsoft/Windows/INetCache"]));

    let web = t!("Копии страниц и картинок. Сайты первый раз откроются чуть медленнее. Пароли, закладки и история не затрагиваются.", "Copies of pages and images. Sites open a little slower the first time. Passwords, bookmarks and history are not touched.", ja: "ページと画像のコピーです。初回はサイトの表示が少し遅くなります。パスワード、ブックマーク、履歴は削除されません。", pt: "Cópias de páginas e imagens. Os sites abrem um pouco mais devagar na primeira vez. Senhas, favoritos e histórico não são afetados.", zh: "页面和图片的副本。网站首次打开会稍慢。密码、书签和历史记录不受影响。", es: "Copias de páginas e imágenes. Los sitios abren un poco más lento la primera vez. No se tocan las contraseñas, los marcadores ni el historial.", de: "Kopien von Seiten und Bildern. Websites öffnen sich beim ersten Mal etwas langsamer. Kennwörter, Lesezeichen und Verlauf bleiben unberührt.", fr: "Copies de pages et d’images. Les sites s’ouvrent un peu plus lentement la première fois. Les mots de passe, favoris et historique ne sont pas modifiés.", tr: "Sayfa ve resim kopyaları. Siteler ilk açılışta biraz yavaş olabilir. Parolalar, yer imleri ve geçmiş korunur.", tw: "網頁與圖片的複本。網站首次開啟會稍微變慢。密碼、書籤與瀏覽歷程記錄不受影響。", ar: "نسخ من الصفحات والصور. تفتح المواقع أبطأ قليلًا في المرة الأولى. لا تُمسّ كلمات المرور ولا الإشارات المرجعية ولا السجل.", uk: "Копії сторінок і зображень. Сайти вперше відкриються трохи повільніше. Паролі, закладки та історія не зачіпаються.", pl: "Kopie stron i obrazów. Strony za pierwszym razem otworzą się nieco wolniej. Hasła, zakładki i historia pozostają nienaruszone.");
    for (name, rel) in [("Google Chrome", "Google/Chrome/User Data"), ("Microsoft Edge", "Microsoft/Edge/User Data"), (t!("Яндекс Браузер", "Yandex Browser", ja: "Yandex ブラウザー", pt: "Yandex Browser", zh: "Yandex 浏览器", fr: "Navigateur Yandex", tw: "Yandex 瀏覽器", ar: "Yandex Browser", uk: "Яндекс Браузер", pl: "Yandex Browser"), "Yandex/YandexBrowser/User Data"), ("Brave", "BraveSoftware/Brave-Browser/User Data")] {
        let base = local.as_ref().map(|l| l.join(rel)).unwrap_or_default();
        let ps = subdirs(&base, |n| n == "Default" || n.starts_with("Profile ")).into_iter()
            .flat_map(|p| ["Cache/Cache_Data", "Code Cache", "GPUCache", "Service Worker/CacheStorage"].map(|c| p.join(c))).collect();
        add(How::Wipe, Risk::Rebuild, name, web, if base.as_os_str().is_empty() { vec![] } else { ps });
    }
    let ff = local.as_ref().map(|l| l.join("Mozilla/Firefox/Profiles")).unwrap_or_default();
    add(How::Wipe, Risk::Rebuild, "Firefox", web, if ff.as_os_str().is_empty() { vec![] } else { subdirs(&ff, |_| true).into_iter().map(|p| p.join("cache2")).collect() });
    add(How::Wipe, Risk::Rebuild, t!("Telegram: кеш медиа", "Telegram: media cache", ja: "Telegram: メディア キャッシュ", pt: "Telegram: cache de mídia", zh: "Telegram：媒体缓存", es: "Telegram: caché multimedia", de: "Telegram: Medien-Cache", fr: "Telegram : cache des médias", tr: "Telegram: medya önbelleği", tw: "Telegram：媒體快取", ar: "Telegram: ذاكرة الوسائط المؤقتة", uk: "Telegram: кеш медіа", pl: "Telegram: pamięć podręczna multimediów"), t!("Картинки и видео из чатов. Скачаются снова, когда откроете чат.", "Pictures and videos from chats. They download again when you open a chat.", ja: "チャットの画像と動画です。チャットを開くと再ダウンロードされます。", pt: "Fotos e vídeos dos chats. Eles são baixados de novo ao abrir um chat.", zh: "聊天中的图片和视频。打开聊天时会重新下载。", es: "Fotos y videos de los chats. Se vuelven a descargar al abrir un chat.", de: "Bilder und Videos aus Chats. Sie werden erneut heruntergeladen, wenn Sie einen Chat öffnen.", fr: "Images et vidéos des discussions. Elles seront retéléchargées à l’ouverture d’une discussion.", tr: "Sohbetlerdeki resim ve videolar. Sohbeti açınca yeniden indirilir.", tw: "聊天中的圖片與影片。開啟聊天室時會重新下載。", ar: "الصور ومقاطع الفيديو من المحادثات. تُنزّل مجددًا عند فتح محادثة.", uk: "Зображення та відео з чатів. Завантажаться знову, коли відкриєте чат.", pl: "Zdjęcia i filmy z czatów. Pobiorą się ponownie po otwarciu czatu."), at(&roam, &["Telegram Desktop/tdata/user_data/media_cache", "Telegram Desktop/tdata/user_data/cache"]));
    add(How::Wipe, Risk::Rebuild, "Discord", t!("Кеш картинок и интерфейса. Создастся заново.", "Image and UI cache. It will be recreated.", ja: "画像と UI のキャッシュです。再作成されます。", pt: "Cache de imagens e da interface. Será recriado.", zh: "图片和界面缓存。会自动重建。", es: "Caché de imágenes y de la interfaz. Se volverá a crear.", de: "Bild- und Oberflächen-Cache. Er wird neu erstellt.", fr: "Cache des images et de l’interface. Il sera recréé.", tr: "Resim ve arayüz önbelleği. Yeniden oluşturulur.", tw: "圖片與介面快取。系統會自動重建。", ar: "ذاكرة الصور وواجهة المستخدم المؤقتة. سيُعاد إنشاؤها.", uk: "Кеш зображень та інтерфейсу. Створиться заново.", pl: "Pamięć podręczna obrazów i interfejsu. Zostanie odtworzona."), at(&roam, &["discord/Cache", "discord/Code Cache", "discord/GPUCache"]));
    add(How::Wipe, Risk::Rebuild, "Microsoft Teams", t!("Кеш интерфейса и вложений. Создастся заново.", "UI and attachment cache. It will be recreated.", ja: "UI と添付ファイルのキャッシュです。再作成されます。", pt: "Cache da interface e de anexos. Será recriado.", zh: "界面和附件缓存。会自动重建。", es: "Caché de la interfaz y de los adjuntos. Se volverá a crear.", de: "Oberflächen- und Anhangs-Cache. Er wird neu erstellt.", fr: "Cache de l’interface et des pièces jointes. Il sera recréé.", tr: "Arayüz ve ek önbelleği. Yeniden oluşturulur.", tw: "介面與附件快取。系統會自動重建。", ar: "ذاكرة واجهة المستخدم والمرفقات المؤقتة. سيُعاد إنشاؤها.", uk: "Кеш інтерфейсу та вкладень. Створиться заново.", pl: "Pamięć podręczna interfejsu i załączników. Zostanie odtworzona."), at(&roam, &["Microsoft/Teams/Cache", "Microsoft/Teams/blob_storage", "Microsoft/Teams/GPUCache", "Microsoft/Teams/tmp"]));
    add(How::Wipe, Risk::Rebuild, "Visual Studio Code", t!("Кеш редактора. Создастся заново.", "Editor cache. It will be recreated.", ja: "エディターのキャッシュです。再作成されます。", pt: "Cache do editor. Será recriado.", zh: "编辑器缓存。会自动重建。", es: "Caché del editor. Se volverá a crear.", de: "Editor-Cache. Er wird neu erstellt.", fr: "Cache de l’éditeur. Il sera recréé.", tr: "Editör önbelleği. Yeniden oluşturulur.", tw: "編輯器快取。系統會自動重建。", ar: "ذاكرة المحرّر المؤقتة. سيُعاد إنشاؤها.", uk: "Кеш редактора. Створиться заново.", pl: "Pamięć podręczna edytora. Zostanie odtworzona."), at(&roam, &["Code/Cache", "Code/CachedData", "Code/GPUCache", "Code/Code Cache"]));
    add(How::Wipe, Risk::Rebuild, t!("Кеш шейдеров видеокарты (NVIDIA, AMD, DirectX)", "GPU shader cache (NVIDIA, AMD, DirectX)", ja: "GPU シェーダー キャッシュ (NVIDIA、AMD、DirectX)", pt: "Cache de shaders da GPU (NVIDIA, AMD, DirectX)", zh: "GPU 着色器缓存（NVIDIA、AMD、DirectX）", es: "Caché de sombreadores de la GPU (NVIDIA, AMD, DirectX)", de: "GPU-Shader-Cache (NVIDIA, AMD, DirectX)", fr: "Cache des nuanceurs GPU (NVIDIA, AMD, DirectX)", tr: "GPU shader önbelleği (NVIDIA, AMD, DirectX)", tw: "GPU 著色器快取（NVIDIA、AMD、DirectX）", ar: "ذاكرة تظليل GPU المؤقتة (NVIDIA, AMD, DirectX)", uk: "Кеш шейдерів відеокарти (NVIDIA, AMD, DirectX)", pl: "Pamięć podręczna shaderów GPU (NVIDIA, AMD, DirectX)"), t!("Игры пересоберут его сами, первый запуск игры может чуть подтормаживать.", "Games rebuild it themselves, the first launch of a game may stutter a little.", ja: "ゲームが自動的に再構築します。ゲームの初回起動時に少しカクつくことがあります。", pt: "Os jogos o recriam sozinhos; a primeira abertura de um jogo pode engasgar um pouco.", zh: "游戏会自行重建，首次启动游戏时可能略有卡顿。", es: "Los juegos la reconstruyen solos; el primer inicio de un juego puede dar algunos tirones.", de: "Spiele bauen ihn selbst neu auf, der erste Start eines Spiels kann etwas ruckeln.", fr: "Les jeux le reconstruisent eux-mêmes ; leur premier démarrage peut être légèrement saccadé.", tr: "Oyunlar bunu yeniden oluşturur; ilk açılışta kısa takılmalar olabilir.", tw: "遊戲會自行重建，首次啟動遊戲時可能會稍微頓一下。", ar: "تعيد الألعاب بناءها بنفسها، وقد يتقطّع أول تشغيل للعبة قليلًا.", uk: "Ігри перезберуть його самі, перший запуск гри може трохи пригальмовувати.", pl: "Gry same ją odbudują; pierwsze uruchomienie gry może się lekko przycinać."),
        at(&local, &["NVIDIA/DXCache", "NVIDIA/GLCache", "D3DSCache", "AMD/DxCache", "AMD/DxcCache"]));
    add(How::Wipe, Risk::Rebuild, t!("Steam: кеш браузера", "Steam: browser cache", ja: "Steam: ブラウザー キャッシュ", pt: "Steam: cache do navegador", zh: "Steam：浏览器缓存", es: "Steam: caché del navegador", de: "Steam: Browser-Cache", fr: "Steam : cache du navigateur", tr: "Steam: tarayıcı önbelleği", tw: "Steam：瀏覽器快取", ar: "Steam: ذاكرة المتصفح المؤقتة", uk: "Steam: кеш браузера", pl: "Steam: pamięć podręczna przeglądarki"), t!("Кеш встроенного браузера Steam. Игры не затрагиваются.", "Cache of Steam's built-in browser. Games are not touched.", ja: "Steam 内蔵ブラウザーのキャッシュです。ゲームには影響しません。", pt: "Cache do navegador integrado do Steam. Os jogos não são afetados.", zh: "Steam 内置浏览器的缓存。不会影响游戏。", es: "Caché del navegador integrado de Steam. No se tocan los juegos.", de: "Cache des in Steam eingebauten Browsers. Spiele bleiben unberührt.", fr: "Cache du navigateur intégré à Steam. Les jeux ne sont pas concernés.", tr: "Steam'in yerleşik tarayıcısının önbelleği. Oyunlara dokunulmaz.", tw: "Steam 內建瀏覽器的快取。不會影響遊戲檔案。", ar: "ذاكرة التخزين المؤقت لمتصفح Steam المدمج. لا تُمسّ الألعاب.", uk: "Кеш вбудованого браузера Steam. Ігри не зачіпаються.", pl: "Pamięć podręczna wbudowanej przeglądarki Steam. Gry pozostają nienaruszone."), at(&local, &["Steam/htmlcache"]));
    add(How::Wipe, Risk::Rebuild, t!("Кеши программистов (cargo, npm, pip, NuGet)", "Developer caches (cargo, npm, pip, NuGet)", ja: "開発者向けキャッシュ (cargo、npm、pip、NuGet)", pt: "Caches de desenvolvedor (cargo, npm, pip, NuGet)", zh: "开发者缓存（cargo、npm、pip、NuGet）", es: "Cachés de desarrollo (cargo, npm, pip, NuGet)", de: "Entwickler-Caches (cargo, npm, pip, NuGet)", fr: "Caches de développement (cargo, npm, pip, NuGet)", tr: "Geliştirici önbellekleri (cargo, npm, pip, NuGet)", tw: "開發人員快取（cargo、npm、pip、NuGet）", ar: "ذاكرات المطوّرين المؤقتة (cargo, npm, pip, NuGet)", uk: "Кеші розробників (cargo, npm, pip, NuGet)", pl: "Pamięci podręczne programistów (cargo, npm, pip, NuGet)"), t!("Скачанные пакеты. Загрузятся снова при следующей сборке.", "Downloaded packages. They download again on the next build.", ja: "ダウンロード済みのパッケージです。次回のビルドで再ダウンロードされます。", pt: "Pacotes baixados. Eles são baixados de novo na próxima compilação.", zh: "已下载的软件包。下次构建时会重新下载。", es: "Paquetes descargados. Se vuelven a descargar en la próxima compilación.", de: "Heruntergeladene Pakete. Sie werden beim nächsten Build erneut heruntergeladen.", fr: "Paquets téléchargés. Ils seront téléchargés à nouveau à la prochaine compilation.", tr: "İndirilen paketler. Sonraki derlemede yeniden indirilir.", tw: "已下載的套件。下次建置時會重新下載。", ar: "الحزم المنزّلة. تُنزّل مجددًا عند البناء التالي.", uk: "Завантажені пакети. Завантажаться знову під час наступної збірки.", pl: "Pobrane pakiety. Pobiorą się ponownie przy następnej kompilacji."),
        [at(&home, &[".cargo/registry/cache", ".cargo/registry/src"]), at(&local, &["npm-cache", "pip/cache", "NuGet/v3-cache"]), at(&roam, &["npm-cache"])].concat());
    if let Some(w) = win.as_ref().and_then(|w| w.parent()) {
        v.push(Item { risk: Risk::Ask, how: How::Remove, label: t!("Windows.old (прежняя версия Windows)", "Windows.old (previous Windows version)", ja: "Windows.old (以前の Windows)", pt: "Windows.old (versão anterior do Windows)", zh: "Windows.old（以前的 Windows 版本）", es: "Windows.old (versión anterior de Windows)", de: "Windows.old (vorherige Windows-Version)", fr: "Windows.old (version précédente de Windows)", tr: "Windows.old (önceki Windows sürümü)", tw: "Windows.old（舊版 Windows）", ar: "Windows.old (إصدار Windows السابق)", uk: "Windows.old (попередня версія Windows)", pl: "Windows.old (poprzednia wersja Windows)").into(),
            note: t!("Нужна только для отката на старую Windows.", "Only needed to roll back to the old Windows.", ja: "以前の Windows に戻すときにのみ必要です。", pt: "Necessário apenas para voltar ao Windows anterior.", zh: "仅在回滚到旧版 Windows 时才需要。", es: "Solo hace falta para volver al Windows anterior.", de: "Wird nur zum Zurücksetzen auf das alte Windows benötigt.", fr: "Nécessaire uniquement pour restaurer l’ancienne version de Windows.", tr: "Yalnızca eski Windows sürümüne dönmek için gerekli.", tw: "僅在回復至舊版 Windows 時需要。", ar: "لا يلزم إلا للرجوع إلى Windows القديم.", uk: "Потрібна лише для відкату до старої Windows.", pl: "Potrzebne tylko do powrotu do starej wersji Windows."), paths: vec![w.join("Windows.old")], bytes: 0 });
    }
    v
}

fn cargo_target(dir: bool, name: &str) -> bool { dir && name.eq_ignore_ascii_case("target") }

fn within_node_modules(p: &Path) -> bool {
    p.components().any(|c| c.as_os_str().eq_ignore_ascii_case("node_modules"))
}

/// Only Cargo build folders. package.json beside node_modules does not distinguish source from an installed app.
fn projects(recs: &HashMap<u32, Rec>, tot: &HashMap<u32, u64>, drive: char) -> Vec<(PathBuf, u64)> {
    let is_cand = |r: &Rec| cargo_target(r.dir, &r.name);
    let parents: HashSet<u32> = recs.values().filter(|r| is_cand(r)).map(|r| r.parent).collect();
    let marks: HashSet<u32> = recs.values().filter(|r| !r.dir && parents.contains(&r.parent) && r.name.eq_ignore_ascii_case("Cargo.toml")).map(|r| r.parent).collect();
    let cands: HashSet<u32> = recs.iter().filter(|(_, r)| is_cand(r) && marks.contains(&r.parent)).map(|(&i, _)| i).collect();
    let mut out = vec![];
    for &id in &cands {
        let (mut p, mut nested) = (recs[&id].parent, false);
        for _ in 0..128 { if cands.contains(&p) { nested = true; break; }
            if p == ROOT { break; } p = match recs.get(&p) { Some(x) => x.parent, None => break }; }
        if nested { continue; }
        let path = path_of(recs, id, drive).0;
        let p = PathBuf::from(&path);
        if within_node_modules(&p) { continue; }
        let low = path.to_lowercase();
        if low.contains("\\appdata\\") || low[3..].starts_with("program files") || low[3..].starts_with("windows") { continue; }
        if !idle(&p, 30) { continue; } // still being built or installed into: somebody is working here
        out.push((p, tot.get(&id).copied().unwrap_or(0)));
    }
    out
}

struct OwnProfile { root: PathBuf, canonical: PathBuf }

impl OwnProfile {
    fn new(root: PathBuf) -> Option<Self> {
        use std::path::{Component, Prefix};
        if !root.is_absolute() || !matches!(root.components().next(), Some(Component::Prefix(c)) if matches!(c.kind(), Prefix::Disk(_)))
            || root.parent().is_none() || !root.is_dir() {
            return None;
        }
        let canonical = fs::canonicalize(&root).ok()?;
        // A relocated profile may be on another volume, but do not accept a drive root as a profile.
        canonical.parent()?;
        Some(Self { root, canonical })
    }

    fn contains(&self, p: &Path) -> bool {
        p != self.root && p.starts_with(&self.root)
            && fs::canonicalize(p).is_ok_and(|c| c != self.canonical && c.starts_with(&self.canonical))
    }

    fn owns_file(&self, p: &Path) -> bool {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        self.contains(p) && fs::symlink_metadata(p).is_ok_and(|m| m.is_file() && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0)
    }
}

fn same_sam_account(current: &str, domain: &str, user: &str) -> bool {
    !domain.is_empty() && !user.is_empty() && current.split_once('\\')
        .is_some_and(|(d, u)| d.eq_ignore_ascii_case(domain) && u.eq_ignore_ascii_case(user))
}

/// rs-du regularly runs elevated. Never substitute an administrator's environment for the signed-in user's profile.
fn own_profile() -> Option<OwnProfile> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt, ptr::null_mut};
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        Security::{Authentication::Identity::{GetUserNameExW, NameSamCompatible}, TOKEN_QUERY},
        System::{
            RemoteDesktop::{WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION, WTSDomainName, WTSFreeMemory, WTSQuerySessionInformationW, WTSUserName, WTS_INFO_CLASS},
            Threading::{GetCurrentProcess, OpenProcessToken},
        },
        UI::Shell::GetUserProfileDirectoryW,
    };
    fn wts(class: WTS_INFO_CLASS) -> Option<String> {
        let (mut buf, mut bytes) = (null_mut(), 0);
        if unsafe { WTSQuerySessionInformationW(WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION, class, &mut buf, &mut bytes) } == 0 || buf.is_null() { return None; }
        let units = unsafe { std::slice::from_raw_parts(buf, (bytes / 2) as usize) };
        let answer = String::from_utf16(&units[..units.iter().position(|n| *n == 0).unwrap_or(units.len())]).ok();
        unsafe { WTSFreeMemory(buf.cast()) };
        answer
    }
    if env::var_os(winrust_common::reg::SID_ENV).is_some() { return None; }
    let mut sam = [0u16; 512];
    let mut len = sam.len() as u32;
    if !unsafe { GetUserNameExW(NameSamCompatible, sam.as_mut_ptr(), &mut len) } { return None; }
    let sam = String::from_utf16(&sam[..sam.iter().position(|n| *n == 0)?]).ok()?;
    if !same_sam_account(&sam, &wts(WTSDomainName)?, &wts(WTSUserName)?) { return None; }

    let mut token = null_mut();
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 { return None; }
    let mut profile = vec![0u16; 32768];
    let mut len = profile.len() as u32;
    let got = unsafe { GetUserProfileDirectoryW(token, profile.as_mut_ptr(), &mut len) } != 0;
    unsafe { CloseHandle(token) };
    if !got { return None; }
    OwnProfile::new(PathBuf::from(OsString::from_wide(&profile[..profile.iter().position(|n| *n == 0)?])))
}

/// Old installers and archives lying in Downloads (top level only).
fn old_downloads(profile: &OwnProfile) -> Option<Item> {
    const EXT: [&str; 7] = ["exe", "msi", "msix", "iso", "zip", "rar", "7z"];
    let dl = profile.root.join("Downloads");
    if !profile.contains(&dl) { return None; }
    let paths: Vec<PathBuf> = fs::read_dir(&dl).ok()?.flatten().filter(|e| {
        let p = e.path();
        profile.owns_file(&p) && e.metadata().is_ok_and(|m| m.is_file() && quiet_for(&m, 90)) && p.extension().is_some_and(|x| EXT.contains(&x.to_string_lossy().to_lowercase().as_str()))
    }).map(|e| e.path()).collect();
    Some(Item { risk: Risk::Ask, how: How::Quarantine, label: tf!("Старые установщики и архивы в «Загрузках» ({} шт., старше 90 дней)", "Old installers and archives in Downloads ({} items, older than 90 days)", ja: "ダウンロード フォルダー内の古いインストーラーとアーカイブ ({} 個、90 日以上前)", pt: "Instaladores e arquivos antigos em Downloads ({} itens, com mais de 90 dias)", zh: "下载文件夹中的旧安装程序和压缩包（{} 项，超过 90 天）", es: "Instaladores y archivos comprimidos viejos en Descargas ({} elementos, de más de 90 días)", de: "Alte Installationsprogramme und Archive in Downloads ({} Elemente, älter als 90 Tage)", fr: "Anciens installeurs et archives dans Téléchargements ({} éléments datant de plus de 90 jours)", tr: "İndirilenler'deki eski kurucular ve arşivler ({} öğe, 90 günden eski)", tw: "「下載」資料夾中的舊安裝程式與壓縮檔（{} 個項目，超過 90 天）", ar: "المثبّتات والأرشيفات القديمة في التنزيلات ({} عنصر، أقدم من 90 يومًا)", uk: "Старі інсталятори й архіви в теці «Завантаження» ({} шт., старші за 90 днів)", pl: "Stare instalatory i archiwa w Pobranych (elementów: {}, starsze niż 90 dni)", paths.len()),
        note: t!("Скорее всего, программы уже установлены.", "Most likely the programs are already installed.", ja: "おそらくそのプログラムはすでにインストール済みです。", pt: "Provavelmente os programas já estão instalados.", zh: "程序很可能已经安装。", es: "Lo más probable es que esos programas ya estén instalados.", de: "Die Programme sind höchstwahrscheinlich bereits installiert.", fr: "Les programmes sont probablement déjà installés.", tr: "Programlar büyük olasılıkla zaten yüklü.", tw: "這些程式多半已經安裝完成。", ar: "على الأرجح البرامج مثبّتة بالفعل.", uk: "Найімовірніше, програми вже встановлено.", pl: "Najprawdopodobniej te programy są już zainstalowane."), paths, bytes: 0 })
}

/// Biggest forgotten videos/archives/installers in the user's own folders (not cloud folders, not AppData).
fn big_old(recs: &HashMap<u32, Rec>, tot: &HashMap<u32, u64>, drive: char, skip: &[PathBuf], profile: &OwnProfile) -> Vec<Item> {
    const EXT: [&str; 10] = ["mp4", "mkv", "avi", "mov", "iso", "zip", "rar", "7z", "exe", "msi"];
    const NO: [&str; 6] = ["\\appdata\\", "\\programdata\\", "onedrive", "google drive", "dropbox", "yandex"];
    let mut c: Vec<(u64, u32)> = recs.iter()
        .filter(|(id, r)| !r.dir && tot.get(*id).is_some_and(|&s| s >= 1 << 30) && r.name.rsplit_once('.').is_some_and(|(_, e)| EXT.contains(&e.to_lowercase().as_str())))
        .map(|(&id, _)| (tot[&id], id)).collect();
    c.sort_by_key(|&(s, _)| Reverse(s));
    let mut out = vec![];
    for (s, id) in c {
        let p = PathBuf::from(path_of(recs, id, drive).0);
        let low = p.to_string_lossy().to_lowercase();
        if NO.iter().any(|k| low.contains(k)) || skip.contains(&p) || !profile.owns_file(&p) || !p.metadata().is_ok_and(|m| quiet_for(&m, 180)) { continue; }
        out.push(Item { risk: Risk::Ask, how: How::Quarantine, label: p.to_string_lossy().into(), note: t!("Большой файл, который давно не открывали.", "A large file that has not been opened for a long time.", ja: "長期間開かれていない大きなファイルです。", pt: "Um arquivo grande que não é aberto há muito tempo.", zh: "很久没有打开过的大文件。", es: "Un archivo grande que no se abre desde hace mucho.", de: "Eine große Datei, die lange nicht geöffnet wurde.", fr: "Fichier volumineux qui n’a pas été ouvert depuis longtemps.", tr: "Uzun süredir açılmamış büyük bir dosya.", tw: "很久沒有開啟過的大型檔案。", ar: "ملف كبير لم يُفتح منذ مدة طويلة.", uk: "Великий файл, який давно не відкривали.", pl: "Duży plik, którego od dawna nie otwierano."), paths: vec![p], bytes: s });
        if out.len() == 15 { break; }
    }
    out
}

fn vt() -> bool {
    unsafe {
        let h = GetStdHandle(STD_OUTPUT_HANDLE);
        let mut m = 0;
        GetConsoleMode(h, &mut m) != 0 && SetConsoleMode(h, m | ENABLE_VIRTUAL_TERMINAL_PROCESSING) != 0
    }
}

/// Enter = defaults, "a" = everything, "n" = nothing, numbers (1-based, any separator) = defaults plus those.
fn select(s: &str, sel: &mut [bool]) {
    match s.trim().to_lowercase().as_str() {
        "" => {}
        "a" => sel.fill(true),
        t if t.chars().all(|c| c.is_ascii_digit() || " ,;".contains(c)) => for n in t.split(|c: char| !c.is_ascii_digit()).filter_map(|x| x.parse::<usize>().ok()) {
            if let Some(x) = sel.get_mut(n.wrapping_sub(1)) { *x = true; }
        },
        _ => sel.fill(false), // "n", "no", a typo: nothing is deleted unless the answer is understood
    }
}

fn qroot(drive: char) -> PathBuf { PathBuf::from(format!(r"{}:\.rs-du-quarantine", drive.to_ascii_uppercase())) }

/// The list of quarantined items lives next to rs-du.exe (Program Files, admin-only), not in the quarantine folder: under a
/// drive root any user can create and edit files, and a forged row would make this elevated process delete or move any path.
fn mpath(drive: char) -> PathBuf {
    env::current_exe().expect("exe path").with_file_name(format!("quarantine-{}.tsv", drive.to_ascii_uppercase()))
}

/// Closes the quarantine folder to everyone but administrators and SYSTEM (inherited from a drive root, users could edit it).
// shortcut: a folder a user created before rs-du ever ran stays owned by them; the trusted list above keeps that harmless.
fn lock(root: &Path) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| { let _ = std::process::Command::new("icacls").arg(root).args(["/inheritance:r", "/grant:r", "*S-1-5-32-544:(OI)(CI)F", "*S-1-5-18:(OI)(CI)F", "/Q"]).output(); });
}

fn quarantine(p: &Path, stamp: u64, n: usize) -> bool {
    let drive = p.to_string_lossy().chars().next().unwrap_or('C');
    let root = qroot(drive);
    let dir = root.join(stamp.to_string());
    let to = dir.join(format!("{n}_{}", p.file_name().unwrap_or_default().to_string_lossy()));
    let made = fs::create_dir_all(&dir).is_ok();
    if made { lock(&root); }
    // the row goes down before the move: a moved file with no row could never be restored. A row whose move failed is
    // dropped by the next purge or restore, its quarantined path does not exist.
    made && fs::OpenOptions::new().append(true).create(true).open(mpath(drive)).and_then(|mut f| writeln!(f, "{stamp}\t{}\t{}", p.display(), to.display()).and_then(|_| f.sync_all())).is_ok()
        && fs::rename(p, &to).is_ok()
}

type Row = (u64, PathBuf, PathBuf); // (when, original path, quarantined path)

/// Rows whose quarantined path is not inside this drive's quarantine folder are dropped: purge deletes that path.
fn parse(text: &str, drive: char) -> Vec<Row> {
    let root = qroot(drive);
    text.lines().filter_map(|l| {
        let mut s = l.splitn(3, '\t');
        Some((s.next()?.parse().ok()?, s.next()?.into(), s.next()?.into()))
    }).filter(|r: &Row| r.2.starts_with(&root) && !r.2.components().any(|c| c == std::path::Component::ParentDir)).collect()
}

fn load_manifest(m: &Path, drive: char) -> std::io::Result<Vec<Row>> {
    match fs::read_to_string(m) {
        Ok(text) => Ok(parse(&text, drive)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

// Do not replace a list we could not read, or its files can no longer be restored.
fn manifest(drive: char) -> Option<(PathBuf, Vec<Row>)> {
    let m = mpath(drive);
    match load_manifest(&m, drive) {
        Ok(rows) => Some((m, rows)),
        Err(e) => {
            eprintln!("{}", tf!("не удалось прочитать список карантина {}: {e}", "cannot read the quarantine list {}: {e}", m.display()));
            None
        }
    }
}

fn save(m: &Path, rows: &[Row]) {
    let tmp = m.with_extension("tmp"); // a cut-off write must not lose the list
    let _ = fs::write(&tmp, rows.iter().map(|(t, a, b)| format!("{t}\t{}\t{}\n", a.display(), b.display())).collect::<String>()).and_then(|_| fs::rename(&tmp, m));
}

fn remove(p: &Path) { let _ = if p.is_dir() { fs::remove_dir_all(p) } else { fs::remove_file(p) }; }

/// Deletes quarantined items older than 30 days (all of them with `all`). This is when the space really comes back.
pub fn purge(drive: char, all: bool) {
    let Some((m, rows)) = manifest(drive) else { return };
    let (mut keep, mut freed) = (vec![], 0);
    for r in rows {
        if all || now().saturating_sub(r.0) > QUAR_DAYS * 86400 {
            let before = size_of(&r.2);
            remove(&r.2);
            freed += before.saturating_sub(size_of(&r.2));
            if !r.2.exists() { continue; }
        }
        keep.push(r);
    }
    save(&m, &keep);
    for d in subdirs(&qroot(drive), |_| true) { let _ = fs::remove_dir(d); } // only empty ones go
    if freed > 0 { println!("{}", tf!("карантин очищен: освобождено {}", "quarantine emptied: {} freed", ja: "隔離を空にしました: {} を解放", pt: "quarentena esvaziada: {} liberados", zh: "隔离区已清空：释放了 {}", es: "cuarentena vaciada: {} liberados", de: "Quarantäne geleert: {} freigegeben", fr: "quarantaine vidée : {} libérés", tr: "karantina boşaltıldı: {} alan açıldı", tw: "隔離區已清空：已釋放 {}", ar: "أُفرغ الحجر: حُرّرت {}", uk: "карантин очищено: звільнено {}", pl: "opróżniono kwarantannę: zwolniono {}", human(freed))); }
}

/// Puts quarantined items back where they were.
pub fn restore(drive: char) {
    let Some((m, rows)) = manifest(drive) else { return };
    let mut keep = vec![];
    for r in rows {
        if !r.2.exists() { continue; }
        if r.1.exists() { println!("{}", tf!("не восстановлено (место занято): {}", "not restored (the place is taken): {}", ja: "復元できません (場所が使われています): {}", pt: "não restaurado (o local está ocupado): {}", zh: "未恢复（原位置已被占用）：{}", es: "no restaurado (el lugar está ocupado): {}", de: "nicht wiederhergestellt (der Ort ist belegt): {}", fr: "non restauré (l’emplacement est occupé) : {}", tr: "geri yüklenmedi (konum dolu): {}", tw: "未還原（原位置已有檔案）：{}", ar: "لم يُستعَد (الموضع مشغول): {}", uk: "не відновлено (місце зайняте): {}", pl: "nie przywrócono (miejsce jest zajęte): {}", r.1.display())); keep.push(r); continue; }
        let moved = r.1.parent().is_some_and(|d| fs::create_dir_all(d).is_ok()) && fs::rename(&r.2, &r.1).is_ok();
        println!("{} {}", if moved { t!("восстановлено", "restored", ja: "復元しました", pt: "restaurado", zh: "已恢复", es: "restaurado", de: "wiederhergestellt", fr: "restauré", tr: "geri yüklendi", tw: "已還原", ar: "تمت الاستعادة", uk: "відновлено", pl: "przywrócono") } else { t!("ОШИБКА", "FAILED", ja: "失敗", pt: "FALHOU", zh: "失败", es: "FALLÓ", de: "FEHLER", fr: "ÉCHEC", tr: "BAŞARISIZ", tw: "失敗", ar: "فشل", uk: "ПОМИЛКА", pl: "BŁĄD") }, r.1.display());
        if !moved { keep.push(r); }
    }
    save(&m, &keep);
}

fn plan(recs: &HashMap<u32, Rec>, tot: &HashMap<u32, u64>, drive: char, preview: bool) -> (Vec<Item>, Option<OwnProfile>) {
    let profile = own_profile();
    let mut items = rules(!preview || profile.is_some());
    if !preview {
        let target = projects(recs, tot, drive);
        items.push(Item { risk: Risk::Rebuild, how: How::Remove, label: t!("Папки сборки Rust (target)", "Rust build folders (target)", tw: "Rust 建置資料夾 (target)", ar: "مجلدات بناء Rust (target)", uk: "Теки збірки Rust (target)", pl: "Foldery kompilacji Rust (target)").into(), note: t!("Пересоберутся при следующей сборке.", "They are rebuilt on the next build.", tw: "下次建置時會自動重新產生。", ar: "يُعاد بناؤها عند البناء التالي.", uk: "Перезберуться під час наступної збірки.", pl: "Zostaną odbudowane przy następnej kompilacji."),
            bytes: target.iter().map(|x| x.1).sum(), paths: target.into_iter().map(|p| p.0).collect() });
        items.push(Item { risk: Risk::Ask, how: How::Wipe, label: t!("Корзина", "Recycle Bin", ja: "ごみ箱", pt: "Lixeira", zh: "回收站", es: "Papelera de reciclaje", de: "Papierkorb", fr: "Corbeille", tr: "Geri Dönüşüm Kutusu", tw: "資源回收筒", ko: "휴지통", ar: "سلة المحذوفات", uk: "Кошик", pl: "Kosz").into(), note: t!("Файлы, которые вы уже удалили.", "Files you have already deleted.", ja: "すでに削除したファイルです。", pt: "Arquivos que você já excluiu.", zh: "你已经删除的文件。", es: "Archivos que ya eliminaste.", de: "Dateien, die Sie bereits gelöscht haben.", fr: "Fichiers que vous avez déjà supprimés.", tr: "Zaten silmiş olduğun dosyalar.", tw: "您已經刪除的檔案。", ar: "الملفات التي حذفتها بالفعل.", uk: "Файли, які ви вже видалили.", pl: "Pliki, które już zostały przez Ciebie usunięte."), paths: vec![PathBuf::from(format!("{drive}:\\$Recycle.Bin"))], bytes: 0 }); // per-user subfolders need admin
        let dl = profile.as_ref().and_then(old_downloads);
        let skip = dl.as_ref().map(|d| d.paths.clone()).unwrap_or_default();
        items.extend(dl);
        if let Some(p) = &profile { items.extend(big_old(recs, tot, drive, &skip, p)); }
    }
    let system = if preview { crate::storage::windows_root() } else { None };
    items.retain_mut(|i| {
        if preview && !scope_storage_item(i, drive, system.as_deref(), profile.as_ref()) { return false; }
        i.paths.retain(|p| p.exists());
        if i.bytes == 0 { i.bytes = i.paths.iter().map(|p| cleanable_size(i.how, p)).sum(); }
        i.bytes >= 1 << 20 // crumbs (an "empty" recycle bin is 987 bytes) are noise
    });
    items.sort_by_key(|i| (i.risk as u8, Reverse(i.bytes)));
    (items, profile)
}

fn scope_storage_item(i: &mut Item, drive: char, system: Option<&Path>, profile: Option<&OwnProfile>) -> bool {
    if i.risk == Risk::Ask { return false; }
    let before = i.paths.len();
    i.paths.retain(|p| storage_volume(p, drive) && fs::canonicalize(p).is_ok_and(|c| {
        storage_volume(&c, drive) && (
            system.is_some_and(|root| c.starts_with(root)) || profile.is_some_and(|user|
                p.starts_with(&user.root) && c.starts_with(&user.canonical))
        )
    }));
    if i.paths.len() != before { i.bytes = 0; }
    !i.paths.is_empty()
}

fn storage_volume(p: &Path, drive: char) -> bool {
    use std::path::{Component, Prefix};
    p.is_absolute() && matches!(p.components().next(), Some(Component::Prefix(c))
        if matches!(c.kind(), Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)
            if char::from(letter).eq_ignore_ascii_case(&drive)))
}

// The read-only view has no raw-volume scan and does not inventory personal files or projects.
pub fn storage_estimates(drive: char) -> Vec<crate::storage::Estimate> {
    plan(&HashMap::new(), &HashMap::new(), drive, true).0.into_iter().map(|i| crate::storage::Estimate {
        label: i.label, bytes: i.bytes,
        note: if i.how == How::WipeOldTemp {
            t!("Только обычные файлы верхнего уровня старше суток по всем отметкам времени.",
                "Only regular top-level files at least one day old by all timestamps.")
        } else { i.note },
    }).collect()
}

pub fn clean(recs: &HashMap<u32, Rec>, tot: &HashMap<u32, u64>, drive: char, apply: bool, ask: bool, all: bool, safe_only: bool) {
    let (items, profile) = plan(recs, tot, drive, false);
    let c = vt();
    let (rst, col) = (if c { "\x1b[0m" } else { "" }, |r: Risk| if !c { "" } else { match r { Risk::Safe => "\x1b[32m", Risk::Rebuild => "\x1b[33m", Risk::Ask => "\x1b[31m" } });
    let mut last = None;
    for (n, i) in items.iter().enumerate() {
        if last != Some(i.risk) {
            last = Some(i.risk);
            println!("\n{}{}{rst}", col(i.risk), match i.risk {
                Risk::Safe => t!("БЕЗОПАСНО: Windows и программы создадут это заново сами", "SAFE: Windows and programs recreate this on their own", ja: "安全: Windows とプログラムが自動的に再作成します", pt: "SEGURO: o Windows e os programas recriam isso sozinhos", zh: "安全：Windows 和程序会自行重新创建", es: "SEGURO: Windows y los programas lo vuelven a crear solos", de: "SICHER: Windows und Programme erstellen dies selbst neu", fr: "SANS RISQUE : Windows et les programmes les recréent automatiquement", tr: "GÜVENLİ: Windows ve programlar kendileri yeniden oluşturur", tw: "安全：Windows 與程式會自行重新建立", ar: "آمن: يعيد Windows والبرامج إنشاء هذا بنفسها", uk: "БЕЗПЕЧНО: Windows і програми створять це заново самі", pl: "BEZPIECZNE: Windows i programy same to odtworzą"),
                Risk::Rebuild => t!("МОЖНО УДАЛИТЬ: пересоздастся, но первое время может работать чуть медленнее", "CAN BE DELETED: it is recreated, but may run a little slower for a while", ja: "削除可能: 再作成されますが、しばらく動作が少し遅くなることがあります", pt: "PODE EXCLUIR: é recriado, mas pode ficar um pouco mais lento por um tempo", zh: "可以删除：会自动重建，但可能暂时运行稍慢", es: "SE PUEDE ELIMINAR: se vuelve a crear, pero puede ir un poco más lento durante un tiempo", de: "KANN GELÖSCHT WERDEN: wird neu erstellt, kann aber eine Weile etwas langsamer laufen", fr: "SUPPRIMABLE : l’élément est recréé, mais le système peut être un peu plus lent pendant un moment", tr: "SİLİNEBİLİR: yeniden oluşturulur ama bir süre yavaş çalışabilir", tw: "可刪除：會自動重建，但短時間內執行可能稍微變慢", ar: "يمكن حذفه: يُعاد إنشاؤه، لكنه قد يعمل أبطأ قليلًا لبعض الوقت", uk: "МОЖНА ВИДАЛИТИ: створиться знову, але спершу може працювати трохи повільніше", pl: "MOŻNA USUNĄĆ: zostanie odtworzone, ale przez chwilę może działać nieco wolniej"),
                Risk::Ask => t!("ТОЛЬКО ПО ВАШЕМУ ВЫБОРУ: проверьте, что это вам не нужно", "YOUR CHOICE ONLY: make sure you do not need this", ja: "ご自身で判断: 不要かどうか確認してください", pt: "SÓ VOCÊ DECIDE: confirme que você não precisa disso", zh: "仅由你决定：请确认你不需要此项", es: "SOLO SI TÚ LO DECIDES: asegúrate de que no lo necesitas", de: "NUR NACH IHRER WAHL: Stellen Sie sicher, dass Sie das nicht brauchen", fr: "À VOUS DE DÉCIDER : vérifiez que vous n’en avez pas besoin", tr: "YALNIZCA SENİN KARARIN: buna gerçekten ihtiyacın olmadığından emin ol", tw: "自行決定：請確認您不再需要此項目", ar: "اختيارك فقط: تأكد أنك لا تحتاج هذا", uk: "ЛИШЕ НА ВАШ РОЗСУД: переконайтеся, що це вам не потрібно", pl: "TYLKO TWOJA DECYZJA: upewnij się, że tego nie potrzebujesz"),
            });
        }
        let fate = match (i.risk, i.how) { (Risk::Ask, How::Quarantine) => t!(" Уйдёт в карантин на 30 дней, можно вернуть (rs-du --restore).", " It goes to quarantine for 30 days and can be restored (rs-du --restore).", ja: "30 日間は隔離され、復元できます (rs-du --restore)。", pt: " Vai para a quarentena por 30 dias e pode ser restaurado (rs-du --restore).", zh: " 会进入隔离区保留 30 天，可以恢复（rs-du --restore）。", es: " Va a cuarentena durante 30 días y se puede restaurar (rs-du --restore).", de: " Es kommt für 30 Tage in die Quarantäne und kann wiederhergestellt werden (rs-du --restore).", fr: " Il est mis en quarantaine pendant 30 jours et peut être restauré (rs-du --restore).", tr: " 30 gün karantinada tutulur ve geri yüklenebilir (rs-du --restore).", tw: " 將移至隔離區保留 30 天，可透過 rs-du --restore 還原。", ar: " يذهب إلى الحجر لمدة 30 يومًا ويمكن استعادته (rs-du --restore).", uk: " Переміститься до карантину на 30 днів, можна відновити (rs-du --restore).", pl: " Trafi do kwarantanny na 30 dni i można to przywrócić (rs-du --restore)."), (Risk::Ask, _) => t!(" Удалится навсегда.", " It is deleted permanently.", ja: "完全に削除されます。", pt: " É excluído permanentemente.", zh: " 将永久删除。", es: " Se elimina de forma permanente.", de: " Es wird dauerhaft gelöscht.", fr: " Il est SUPPRIMÉ DÉFINITIVEMENT.", tr: " Kalıcı olarak silinir.", tw: " 將永久刪除。", ar: " يُحذف نهائيًا.", uk: " Буде видалено назавжди.", pl: " Zostanie trwale usunięte."), _ => "" };
        println!("{:>3}. {:>9}  {}\n{:>16}{}{fate}", n + 1, human(i.bytes), i.label, "", i.note);
    }
    let mut sel: Vec<bool> = items.iter().map(|i| all || if safe_only { i.risk == Risk::Safe } else { i.risk != Risk::Ask }).collect();
    let sum = |sel: &[bool]| -> u64 { items.iter().zip(sel).filter(|(_, s)| **s).map(|(i, _)| i.bytes).sum() };
    println!("{}", tf!("\nМожно освободить: {} безопасно, {} всего ({} мест)", "\nYou can free: {} safely, {} in total ({} places)", ja: "\n解放できる容量: 安全なもの {}、合計 {} ({} 件)", pt: "\nVocê pode liberar: {} com segurança, {} no total ({} locais)", zh: "\n可以安全释放：{}，总计 {}（{} 处）", es: "\nPuedes liberar: {} de forma segura, {} en total ({} lugares)", de: "\nSie können {} sicher freigeben, insgesamt {} ({} Orte)", fr: "\nEspace récupérable : {} sans risque, {} au total ({} emplacements)", tr: "\nGüvenle açılabilecek alan: {}. Toplam: {} ({} konum)", tw: "\n可安全釋放：{}，總計 {}（{} 處）", ar: "\nيمكنك تحرير: {} بأمان، و{} إجمالًا ({} مواضع)", uk: "\nМожна звільнити: {} безпечно, {} усього ({} місць)", pl: "\nMożesz zwolnić: {} bezpiecznie, {} łącznie (miejsc: {})", human(sum(&sel)), human(items.iter().map(|i| i.bytes).sum()), items.len()));
    let line = |p: &str| { print!("{p}"); let _ = std::io::stdout().flush(); let mut l = String::new(); if std::io::stdin().read_line(&mut l).unwrap_or(0) == 0 { l.push('n'); } l };
    if !apply && !ask { println!("{}", t!("(только просмотр; --apply удалит безопасное, --apply --all всё, --apply --safe только зелёное)", "(preview only; --apply deletes the safe items, --apply --all everything, --apply --safe only the green ones)", ja: "(プレビューのみ。--apply で安全な項目を削除、--apply --all ですべて、--apply --safe で緑の項目のみ)", pt: "(apenas visualização; --apply exclui os itens seguros, --apply --all tudo, --apply --safe só os verdes)", zh: "（仅预览；--apply 删除安全项，--apply --all 删除全部，--apply --safe 只删除绿色项）", es: "(solo vista previa; --apply elimina lo seguro, --apply --all todo, --apply --safe solo lo verde)", de: "(nur Vorschau; --apply löscht die sicheren Elemente, --apply --all alles, --apply --safe nur die grünen)", fr: "(aperçu uniquement ; --apply supprime les éléments sans risque, --apply --all supprime tout, --apply --safe supprime uniquement les éléments verts)", tr: "(yalnızca önizleme; --apply güvenli öğeleri, --apply --all hepsini, --apply --safe yalnızca yeşilleri siler)", tw: "（僅供預覽；--apply 刪除安全項目，--apply --all 刪除全部，--apply --safe 僅刪除綠色項目）", ar: "(معاينة فقط؛ --apply يحذف العناصر الآمنة، و--apply --all كل شيء، و--apply --safe الخضراء فقط)", uk: "(лише перегляд; --apply видалить безпечні, --apply --all — усе, --apply --safe — лише зелені)", pl: "(tylko podgląd; --apply usuwa elementy bezpieczne, --apply --all wszystko, --apply --safe tylko zielone)")); return; }
    if !apply {
        select(&line(t!("Enter = очистить безопасное (зелёное и жёлтое), a = всё, 12,13 = безопасное + эти номера, n = отмена: ", "Enter = clean the safe items (green and yellow), a = everything, 12,13 = safe + these numbers, n = cancel:", ja: "Enter = 安全な項目 (緑と黄) を削除、a = すべて、12,13 = 安全な項目 + 指定番号、n = キャンセル:", pt: "Enter = limpar os itens seguros (verdes e amarelos), a = tudo, 12,13 = seguros + esses números, n = cancelar:", zh: "Enter = 清理安全项（绿色和黄色），a = 全部，12,13 = 安全项 + 这些编号，n = 取消：", es: "Enter = limpiar lo seguro (verde y amarillo), a = todo, 12,13 = lo seguro + esos números, n = cancelar:", de: "Enter = sichere Elemente bereinigen (grün und gelb), a = alles, 12,13 = sichere + diese Nummern, n = abbrechen: ", fr: "Entrée = nettoyer les éléments sans risque (verts et jaunes), a = tout, 12,13 = sans risque + ces numéros, n = annuler :", tr: "Enter = güvenli öğeleri temizle (yeşil ve sarı), a = hepsi, 12,13 = güvenliler + bu numaralar, n = iptal:", tw: "Enter = 清理安全項目（綠色與黃色）、a = 全部、12,13 = 安全項目 + 指定編號、n = 取消：", ar: "Enter = تنظيف العناصر الآمنة (الخضراء والصفراء)، a = كل شيء، 12,13 = الآمنة + هذه الأرقام، n = إلغاء:", uk: "Enter = очистити безпечне (зелене й жовте), a = усе, 12,13 = безпечне + ці номери, n = скасувати: ", pl: "Enter = wyczyść elementy bezpieczne (zielone i żółte), a = wszystko, 12,13 = bezpieczne + te numery, n = anuluj:")), &mut sel);
    }
    if !sel.contains(&true) { if ask { line(t!("Ничего не удалено. Нажмите Enter, чтобы закрыть.", "Nothing was deleted. Press Enter to close.", ja: "何も削除されませんでした。Enter キーを押すと閉じます。", pt: "Nada foi excluído. Pressione Enter para fechar.", zh: "未删除任何内容。按 Enter 关闭。", es: "No se eliminó nada. Pulsa Enter para cerrar.", de: "Es wurde nichts gelöscht. Drücken Sie Enter zum Schließen.", fr: "Aucun élément n’a été supprimé. Appuyez sur Entrée pour fermer.", tr: "Hiçbir şey silinmedi. Kapatmak için Enter'a bas.", tw: "未刪除任何項目。按 Enter 鍵關閉。", uk: "Нічого не видалено. Натисніть Enter, щоб закрити.", ar: "لم يُحذف شيء. اضغط Enter للإغلاق.", pl: "Nic nie usunięto. Naciśnij Enter, aby zamknąć.")); } return; }

    purge(drive, false);
    let log = env::var_os("LOCALAPPDATA").map(|l| PathBuf::from(l).join("rs-du")).unwrap_or_default();
    let _ = fs::create_dir_all(&log);
    if let Ok(mut f) = fs::File::create(log.join("clean-log.txt")) {
        for (i, _) in items.iter().zip(&sel).filter(|(_, s)| **s) { for p in &i.paths { let _ = writeln!(f, "{}\t{}", i.bytes, p.display()); } }
    }
    let (stamp, mut seq, mut freed, mut held) = (now(), 0, 0u64, 0u64);
    for (i, _) in items.iter().zip(&sel).filter(|(_, s)| **s) {
        for p in &i.paths {
            match i.how {
                How::Wipe => wipe(p),
                How::WipeOldTemp => wipe_old_temp(p),
                How::Remove => remove(p),
                How::Quarantine => { seq += 1; if !profile.as_ref().is_some_and(|user| user.owns_file(p)) || !quarantine(p, stamp, seq) { println!("{}", tf!("не удалось убрать: {}", "could not remove: {}", ja: "削除できませんでした: {}", pt: "não foi possível remover: {}", zh: "无法移除：{}", es: "no se pudo eliminar: {}", de: "konnte nicht entfernt werden: {}", fr: "impossible de supprimer : {}", tr: "kaldırılamadı: {}", tw: "無法移除：{}", ar: "تعذّرت إزالة: {}", uk: "не вдалося прибрати: {}", pl: "nie udało się usunąć: {}", p.display())); } }
            }
        }
        let left: u64 = i.paths.iter().map(|p| cleanable_size(i.how, p)).sum();
        let gone = i.bytes.saturating_sub(left);
        if i.how == How::Quarantine { held += gone } else { freed += gone }
        if left > 0 && i.how != How::Quarantine { println!("{}", tf!("частично осталось {} (занято программой или нет прав): {}", "partially left {} (in use by a program or no rights): {}", ja: "{} が残りました (プログラムが使用中、または権限がありません): {}", pt: "{} restaram parcialmente (em uso por um programa ou sem permissão): {}", zh: "部分残留 {}（被程序占用或没有权限）：{}", es: "quedó en parte {} (en uso por un programa o sin permisos): {}", de: "teilweise übrig geblieben: {} (von einem Programm verwendet oder keine Rechte): {}", fr: "{} partiellement conservé (utilisé par un programme ou droits insuffisants) : {}", tr: "{} kısmen kaldı (program kullanıyor veya izin yok): {}", tw: "部分殘留 {}（正被程式使用中或權限不足）：{}", ar: "بقي جزئيًا {} (قيد الاستخدام من برنامج أو بلا صلاحيات): {}", uk: "частково залишилося {} (зайнято програмою або немає прав): {}", pl: "częściowo pozostawiono {} (używane przez program lub brak uprawnień): {}", human(left), i.label)); }
    }
    println!("{}", tf!("\nОсвобождено: {}. В карантине: {} (место вернётся через {QUAR_DAYS} дней или после rs-du --purge).", "\nFreed: {}. In quarantine: {} (the space returns in {QUAR_DAYS} days or after rs-du --purge).", ja: "\n解放: {}。隔離中: {} ({QUAR_DAYS} 日後、または rs-du --purge の後に容量が戻ります)。", pt: "\nLiberado: {}. Em quarentena: {} (o espaço volta em {QUAR_DAYS} dias ou após rs-du --purge).", zh: "已释放：{}。隔离区中：{}（这部分空间将在 {QUAR_DAYS} 天后或执行 rs-du --purge 后收回）。", es: "\nLiberado: {}. En cuarentena: {} (el espacio vuelve en {QUAR_DAYS} días o tras rs-du --purge).", de: "\nFreigegeben: {}. In Quarantäne: {} (der Platz wird in {QUAR_DAYS} Tagen oder nach rs-du --purge frei).", fr: "\nEspace libéré : {}. En quarantaine : {} (l’espace sera récupéré dans {QUAR_DAYS} jours ou après rs-du --purge).", tr: "\nAçılan alan: {}. Karantinada: {} (alan {QUAR_DAYS} gün sonra veya rs-du --purge ile geri alınır).", tw: "\n已釋放：{}。隔離區中：{}（空間將於 {QUAR_DAYS} 天後或執行 rs-du --purge 後釋出）。", uk: "\nЗвільнено: {}. У карантині: {} (місце повернеться через {QUAR_DAYS} днів або після rs-du --purge).", ar: "\nحُرّرت: {}. في الحجر: {} (تعود المساحة بعد {QUAR_DAYS} يومًا أو بعد rs-du --purge).", pl: "\nZwolniono: {}. W kwarantannie: {} (miejsce wróci za {QUAR_DAYS} dni lub po rs-du --purge).", human(freed), human(held)));
    println!("{}", tf!("Список: {}", "List: {}", ja: "一覧: {}", pt: "Lista: {}", zh: "列表：{}", es: "Lista: {}", de: "Liste: {}", fr: "Liste : {}", tr: "Liste: {}", tw: "清單：{}", uk: "Список: {}", ar: "القائمة: {}", pl: "Lista: {}", log.join("clean-log.txt").display()));
    if ask { line(t!("Нажмите Enter, чтобы закрыть.", "Press Enter to close.", ja: "Enter キーを押すと閉じます。", pt: "Pressione Enter para fechar.", zh: "按 Enter 关闭。", es: "Pulsa Enter para cerrar.", de: "Drücken Sie Enter zum Schließen.", fr: "Appuyez sur Entrée pour fermer.", tr: "Kapatmak için Enter'a bas.", tw: "按 Enter 鍵關閉。", uk: "Натисніть Enter, щоб закрити.", ar: "اضغط Enter للإغلاق.", pl: "Naciśnij Enter, aby zamknąć.")); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temp_cleanup_preserves_a_fresh_file_and_all_subdirectories() {
        use std::os::windows::fs::FileTimesExt;
        let d = env::temp_dir().join(format!("rs-du-temp-scope-{}", std::process::id()));
        fs::create_dir(&d).unwrap();
        let nested = d.join("Content.Outlook");
        fs::create_dir(&nested).unwrap();
        let attachment = nested.join("attachment.txt");
        fs::write(&attachment, "fresh edit").unwrap();
        let old = d.join("old.tmp");
        let fresh = d.join("edited.tmp");
        let as_of = SystemTime::now();
        let then = as_of - Duration::from_secs(3 * 86400);
        for (path, modified) in [(&old, then), (&fresh, as_of)] {
            let file = fs::File::create(path).unwrap();
            file.set_times(fs::FileTimes::new().set_created(then).set_accessed(then).set_modified(modified)).unwrap();
        }
        assert_eq!(old_temp_files(&d, as_of), [(old.clone(), 0)]);
        assert!(old_temp_files(&d.join("missing"), as_of).is_empty());
        assert!(old_temp_files(&fresh, as_of).is_empty());
        wipe_old_temp(&d);
        assert!(!old.exists());
        assert!(fresh.exists());
        assert_eq!(fs::read_to_string(&attachment).unwrap(), "fresh edit");
        fs::remove_file(fresh).unwrap();
        fs::remove_file(attachment).unwrap();
        fs::remove_dir(nested).unwrap();
        fs::remove_dir(d).unwrap();
    }

    #[test]
    fn temp_cleanup_never_accepts_reparse_attributes() {
        use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT};
        assert!(plain_temp_attributes(FILE_ATTRIBUTE_DIRECTORY));
        assert!(!plain_temp_attributes(FILE_ATTRIBUTE_REPARSE_POINT));
        assert!(!plain_temp_attributes(FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT));
    }

    #[test]
    fn node_modules_is_not_a_build_folder_or_a_place_to_find_one() {
        assert!(!cargo_target(true, "node_modules"));
        assert!(cargo_target(true, "TARGET"));
        assert!(!cargo_target(false, "target"));
        assert!(within_node_modules(Path::new(r"D:\Portable\App\Node_Modules\addon\target")));
        assert!(!within_node_modules(Path::new(r"D:\Work\my_node_modules\target")));
    }

    #[test]
    fn a_different_or_unknown_session_account_does_not_match() {
        assert!(same_sam_account(r"PC\Alice", "pc", "alice"));
        assert!(!same_sam_account(r"PC\Admin", "PC", "Alice"));
        assert!(!same_sam_account(r"OTHER\Alice", "PC", "Alice"));
        assert!(!same_sam_account("Alice", "", "Alice"));
        assert!(!same_sam_account(r"PC\", "PC", ""));
    }

    #[test]
    fn large_file_scope_excludes_other_profiles_similar_names_and_parent_components() {
        let d = env::temp_dir().join(format!("rs-du-profile-scope-{}", std::process::id()));
        let own = d.join("Alice");
        let sibling = d.join("Alice2");
        fs::create_dir(&d).unwrap();
        fs::create_dir(&own).unwrap();
        fs::create_dir(&sibling).unwrap();
        let a = own.join("saved.zip");
        let b = sibling.join("saved.zip");
        fs::write(&a, b"own").unwrap();
        fs::write(&b, b"other").unwrap();
        let scope = OwnProfile::new(own.clone()).unwrap();
        assert!(scope.owns_file(&a));
        assert!(!scope.owns_file(&b));
        assert!(!scope.owns_file(&own.join(r"..\Alice2\saved.zip")));
        assert!(!scope.owns_file(&own));
        assert!(!scope.owns_file(&own.join("absent.zip")));
        assert!(OwnProfile::new(PathBuf::from(r"C:\")).is_none());
        assert!(OwnProfile::new(PathBuf::from("relative")).is_none());
        fs::remove_file(a).unwrap();
        fs::remove_file(b).unwrap();
        fs::remove_dir(own).unwrap();
        fs::remove_dir(sibling).unwrap();
        fs::remove_dir(d).unwrap();
    }

    #[test]
    fn storage_scope_omits_private_categories_and_recalculates_filtered_sizes() {
        use std::path::{Component, Prefix};
        let d = env::temp_dir().join(format!("rs-du-storage-scope-{}", std::process::id()));
        let windows = d.join("Windows");
        let own = d.join("Alice");
        let other = d.join("Bob");
        fs::create_dir(&d).unwrap();
        for p in [&windows, &own, &other] { fs::create_dir(p).unwrap(); }
        let Some(Component::Prefix(prefix)) = d.components().next() else { panic!("no fixture volume") };
        let Prefix::Disk(drive) = prefix.kind() else { panic!("expected a local fixture") };
        let drive = char::from(drive);
        let system = windows.canonicalize().unwrap();
        let profile = OwnProfile::new(own.clone()).unwrap();
        let item = |risk| Item { risk, how: How::Wipe, label: "fixture".into(), note: "", paths: vec![windows.clone(), own.clone(), other.clone()], bytes: 123 };
        let mut candidate = item(Risk::Safe);
        assert!(scope_storage_item(&mut candidate, drive, Some(&system), Some(&profile)));
        assert_eq!(candidate.paths, [windows.clone(), own.clone()]);
        assert_eq!(candidate.bytes, 0);
        let mut unknown_user = item(Risk::Safe);
        assert!(scope_storage_item(&mut unknown_user, drive, Some(&system), None));
        assert_eq!(unknown_user.paths, std::slice::from_ref(&windows));
        let mut private = item(Risk::Ask);
        assert!(!scope_storage_item(&mut private, drive, Some(&system), Some(&profile)));
        for p in [&windows, &own, &other] { fs::remove_dir(p).unwrap(); }
        fs::remove_dir(&d).unwrap();
    }

    #[test]
    fn storage_scope_requires_the_requested_local_volume() {
        assert!(storage_volume(Path::new(r"C:\Windows\Temp"), 'c'));
        assert!(storage_volume(Path::new(r"\\?\C:\Users"), 'C'));
        assert!(!storage_volume(Path::new(r"D:\Temp"), 'C'));
        assert!(!storage_volume(Path::new(r"C:relative"), 'C'));
        assert!(!storage_volume(Path::new(r"\\server\share\Temp"), 'C'));
    }

    #[test]
    fn select_defaults_all_none_and_numbers() {
        let mut s = [true, true, false, false];
        select("", &mut s); assert_eq!(s, [true, true, false, false]);
        select("4", &mut s); assert_eq!(s, [true, true, false, true]);
        select("3, 99,0", &mut s); assert_eq!(s, [true, true, true, true]);
        select("n", &mut s); assert_eq!(s, [false; 4]);
        for no in ["no", "q", "нет", "exit", "1 no"] { let mut s = [true; 4]; select(no, &mut s); assert_eq!(s, [false; 4], "{no}"); }
        select("a", &mut s); assert_eq!(s, [true; 4]);
    }

    #[test]
    fn rule_paths_are_absolute() {
        // a missing env var must never turn into a relative path that wipes something in the current dir
        for i in rules(true) { for p in &i.paths { assert!(p.is_absolute(), "{}", p.display()); } }
    }

    #[test]
    fn manifest_round_trip() {
        let d = env::temp_dir().join("rs-du-test-manifest");
        let _ = fs::create_dir_all(&d);
        let m = d.join("manifest.tsv");
        save(&m, &[(5, r"C:\a".into(), r"C:\.rs-du-quarantine\5\1_a".into())]);
        assert_eq!(load_manifest(&m, 'c').unwrap(), vec![(5, PathBuf::from(r"C:\a"), PathBuf::from(r"C:\.rs-du-quarantine\5\1_a"))]);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn manifest_read_errors_do_not_become_an_empty_list() {
        let d = env::temp_dir().join(format!("rs-du-test-unreadable-{}", std::process::id()));
        fs::create_dir(&d).unwrap();
        let m = d.join("manifest.tsv");
        assert!(load_manifest(&m, 'C').unwrap().is_empty());
        let damaged = b"5\tC:\\a\tC:\\.rs-du-quarantine\\5\\1_a\n\xff";
        fs::write(&m, damaged).unwrap();
        assert_eq!(load_manifest(&m, 'C').unwrap_err().kind(), std::io::ErrorKind::InvalidData);
        assert_eq!(fs::read(&m).unwrap(), damaged);
        assert!(load_manifest(&d, 'C').is_err()); // a directory is not a readable list
        fs::remove_file(m).unwrap();
        fs::remove_dir(d).unwrap();
    }

    #[test]
    fn manifest_rows_outside_the_quarantine_are_dropped() {
        let t = [r"C:\Windows\System32", r"C:\.rs-du-quarantine\..\Windows", r"D:\.rs-du-quarantine\1\a"].map(|q| format!("0\tC:\\x\t{q}")).join("\n");
        assert!(parse(&t, 'C').is_empty());
    }
}
