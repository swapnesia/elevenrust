//! topbar: the bar's settings window (the gear, "Bar settings" in the bar's right-click menu): sections on the left, the
//! rows of the chosen one on the right, drawn like rust-settings in the WinRust style. Every change applies at once.
//! Keys: Up/Down move, Left/Right pick in a row of choices, Enter/Space switch, Tab goes between the two sides, Esc closes.
use super::*;
use std::rc::Rc;

const CLASS: &str = "WinRustBarSettings"; // fg_covers() never takes it for a fullscreen app
const SIDE_W: i32 = 220; // the section list, logical px
const NAV_TOP: i32 = 12;
const NAV_H: i32 = 40;
const TOP: i32 = 76; // the first row under the section title
const ROW: i32 = 44;

#[derive(Clone, Copy, PartialEq)]
enum Hit {
    Side(usize),
    Row(usize),
    MenuRow(usize), // a row of the Bar menu editor's picture of the menu
    Chip(usize, usize),
    Search,
    Reset, // the section's reset, at the top right corner of the content
}

enum Kind {
    Head,
    Note, // a paragraph under the rows: wraps, and its row grows to fit it
    MenuList, // the Bar menu editor's picture of the menu: it grows to fit the menu it draws
    Radio(bool),
    Toggle(bool),
    Choice(Vec<String>, Option<usize>), // chips at the right end, the current one lit
    Action,
    Danger,
}

struct Row {
    label: String,
    hint: String,
    kind: Kind,
    swatch: Option<u32>,
    confirm: bool, // a second click does it ("click again")
    act: Rc<dyn Fn(usize)>, // the chip's index for a Choice, 0 otherwise
}

impl Row {
    fn new(label: impl Into<String>, kind: Kind, act: impl Fn(usize) + 'static) -> Row {
        Row { label: label.into(), hint: String::new(), kind, swatch: None, confirm: false, act: Rc::new(act) }
    }
    fn hint(mut self, h: impl Into<String>) -> Row {
        self.hint = h.into();
        self
    }
    fn swatch(mut self, c: u32) -> Row {
        self.swatch = Some(c);
        self
    }
    fn live(&self) -> bool {
        !matches!(self.kind, Kind::Head | Kind::Note)
    }
}

fn head(label: &str) -> Row {
    Row::new(label, Kind::Head, |_| {})
}
fn radio(label: impl Into<String>, on: bool, f: impl Fn() + 'static) -> Row {
    Row::new(label, Kind::Radio(on), move |_| f())
}
fn toggle(label: impl Into<String>, on: bool, f: impl Fn() + 'static) -> Row {
    Row::new(label, Kind::Toggle(on), move |_| f())
}
fn choice<T: Copy + PartialEq + 'static>(label: &str, opts: &[(T, String)], cur: T, f: impl Fn(T) + 'static) -> Row {
    let vals: Vec<T> = opts.iter().map(|o| o.0).collect();
    Row::new(label, Kind::Choice(opts.iter().map(|o| o.1.clone()).collect(), vals.iter().position(|&v| v == cur)), move |i| {
        if let Some(&v) = vals.get(i) {
            f(v)
        }
    })
}
fn flip(o: Opt) {
    crate::set_opt(o, (crate::opt(o) == 0) as u32);
}

/// Where a name longer than its place has slid to at `ms`: out to the end of its room and back, at 24 px a
/// second, so the whole word crosses the screen but never leaves its area. `span` = the room it has to gain.
fn slide_offset(span: i32, ms: u32) -> i32 {
    if span <= 0 {
        return 0;
    }
    let path = span as u64;
    let t = (ms as u64 * 24 / 1000) % (2 * path);
    (if t <= path { t } else { 2 * path - t }) as i32
}

/// The timers of the settings window: the middle button's autoscroll and the section names' slide.
const MID_TIMER: usize = 1;
const SLIDE_TIMER: usize = 2;

/// Middle-button autoscroll, the way the browser does it: a middle click anchors a mark, the pointer's
/// distance from it scrolls the rows at that speed, any button or key lets go again.
unsafe fn autoscroll(h: HWND, on: bool, x: i32, y: i32) {
    if on && !MID_ON.get() {
        MID_ON.set(true);
        MIDS.set((x, y));
        MID_V.set(0);
        SetCapture(h);
        SetTimer(h, MID_TIMER, 16, None);
        InvalidateRect(h, null(), 0);
    } else if !on && MID_ON.get() {
        MID_ON.set(false);
        ReleaseCapture();
        KillTimer(h, MID_TIMER);
        InvalidateRect(h, null(), 0);
    }
}

/// Reset only the settings owned by this section. Global appearance is owned by Personalization.
unsafe fn reset_section(h: HWND, s: usize) {
    use i18n::style::{self as st, Side};
    if bar_settings_locked() && s != 7 {
        RESET_ARMED.set(false);
        InvalidateRect(h, null(), 0);
        return; // the policy forbids changing bar settings: their reset too, as in `activate`
    }
    macro_rules! off {
        ($($o:expr),*) => {{ $(crate::set_opt($o, 0));* }};
    }
    match s {
        0 => {}, // the Personalization link has no local state
        1 => {
            st::set_bar_opacity(100);
            off!(Opt::PreviewGlass);
            relook(false);
        }
        2 => {
            let _ = st::try_set_layout_style(Style::Normal);
            st::set_side(Side::Bottom);
            st::set_bar_size(1);
            st::set_icon_size(st::default_icon_size());
            st::set_autohide_mode(st::AutoHide::Off);
            st::set_floating(false);
            off!(Opt::HideDelay, Opt::FitContent, Opt::AppIconPx, Opt::NoIconContrast, Opt::IndicatorStyle, Opt::FontPct, Opt::FloatDock, Opt::Spacing, Opt::TrayIconPx);
            reload_icons();
            refresh_buttons();
            second::invalidate();
            relook(true);
        }
        3 => {
            st::set_align_left(!i18n::win11());
            st::set_start_left(false);
            st::set_tray_all(false);
            off!(Opt::NeverCombine, Opt::NoSearch, Opt::SearchPill, Opt::NoTaskView, Opt::StartAll, Opt::NoDiscordCount, Opt::Keyboard, Opt::NoGear, Opt::NoStartPins, Opt::RecycleBin, Opt::PowerOrder, Opt::CpuWidget, Opt::MemWidget, Opt::GpuWidget, Opt::VramWidget, Opt::NetWidget, Opt::CompactStats);
            for o in [Opt::StartFirst, Opt::NoStore, Opt::StartGrid] {
                crate::set_opt(o, 1);
            }
            crate::set_power_shown(true);
            refresh_buttons();
            second::invalidate();
            relook(true);
        }
        4 => {
            crate::set_stick(false);
            st::set_alttab_per_monitor(false);
            off!(Opt::OwnMonitor, Opt::MenuClick, Opt::GroupClick, Opt::MidNew, Opt::NoDragSnap, Opt::NoKill, Opt::BigAltTab, Opt::NoAltHover, Opt::NoToasts, Opt::SecondNoStart, Opt::SecondNoPins, Opt::SecondNoTray, Opt::SecondNoClock);
            crate::barmon::set_chosen("");
            second::set_enabled(true);
            second::invalidate();
            crate::refresh_windows();
            relook(false);
        }
        5 => {
            off!(Opt::Island, Opt::IslandNotch, Opt::IslandStats, Opt::IslandSpeed, Opt::IslandDelay, Opt::IslandQuiet, Opt::IslandFullscreen);
            island::update();
        }
        6 => off!(Opt::NoSnip, Opt::ShotAlways, Opt::PrtScRegion, Opt::ShotNoClip, Opt::ShotNoFile, Opt::ShotFormat, Opt::ShotQuality, Opt::ShotUpload, Opt::ShotKey),
        7 => {
            // the default is Windows' own display language: the choice file goes away, the reload follows Windows
            if let Some(f) = std::env::var_os("ProgramData").map(|p| std::path::PathBuf::from(p).join("WinRust").join("lang.txt")) {
                _ = std::fs::remove_file(f);
            }
            i18n::reload_lang();
            InvalidateRect(BAR.load(Relaxed) as HWND, null(), 0);
        }
        // the Bar menu section: its order, lock and hints, nothing else
        9 => {
            _ = std::fs::remove_file(crate::barmenu::file());
            _ = std::fs::remove_file(crate::arrange::lock_file());
            crate::arrange::LOCK.store(0xFF, Relaxed);
            off!(Opt::NoMenuHints);
        }
        // the Reset section: everything at once, the way its own row does
        _ => {
            i18n::style::reset_all();
            crate::OPTS.iter().for_each(|o| crate::set_opt(o.0, 0));
            crate::barmon::set_chosen("");
            crate::set_power_shown(true);
            crate::set_stick(false);
            second::set_enabled(true);
            second::invalidate();
            reset_shown();
            crate::refresh_windows();
            relook(true);
        }
    }
    RESET_ARMED.set(false);
    InvalidateRect(h, null(), 0);
}


/// True when the "Prevent changes to Taskbar and Start Menu Settings" GPO is on: the bar's settings are read-only.
pub(crate) fn bar_settings_locked() -> bool {
    i18n::policy::read_shell_policy().no_set_taskbar
}

/// A setting answers the search when the typed text is part of its label or its hint (case does not matter).
fn row_matches(label: &str, hint: &str, q: &str) -> bool {
    let q = q.trim().to_lowercase();
    !q.is_empty() && (label.to_lowercase().contains(&q) || hint.to_lowercase().contains(&q))
}

/// The rows the content shows: the chosen section's, or, while there is text in the search, every setting of every
/// section whose label or hint carries it — each one an action that opens the row in its own section, in view and
/// with the focus ring on.
unsafe fn current_rows() -> Vec<Row> {
    let q = Q.with_borrow(|q| q.clone());
    if q.trim().is_empty() {
        return rows(SEC.get());
    }
    let secs = sections();
    let mut v: Vec<Row> = Vec::new();
    for s in 0..secs.len() {
        for (i, r) in rows(s).into_iter().enumerate() {
            if r.live() && row_matches(&r.label, &r.hint, &q) {
                let name = secs[s].1;
                v.push(Row::new(r.label, Kind::Action, move |_| {
                    let h = WIN.get();
                    Q.with_borrow_mut(|q| q.clear()); // the list is the row's own section's rows again
                    SEARCH_F.set(false);
                    goto(h, s); // a change of section clears the focus and the scroll
                    IN_SIDE.set(false);
                    KEYS.set(true);
                    FOCUS.set(Some(i)); // the found row, in view at once
                    SEEK.set(Some(i)); // its real tops are the next paint's: a note may be taller than a row
                    InvalidateRect(h, null(), 0);
                })
                .hint(name));
            }
        }
    }
    if v.is_empty() {
        v.push(head(t!("Ничего не найдено", "Nothing found", ja: "見つかりません", pt: "Nada encontrado", zh: "未找到任何设置", es: "No se encontró nada", de: "Nichts gefunden", fr: "Aucun résultat", tr: "Bir şey bulunamadı", tw: "找不到任何設定", ko: "결과가 없습니다", uk: "Нічого не знайдено", ar: "لم يتم العثور على شيء", pl: "Nic nie znaleziono")));
    }
    v
}



thread_local! {
    static WIN: Cell<HWND> = const { Cell::new(null_mut()) };
    static SEC: Cell<usize> = const { Cell::new(0) };
    static FOCUS: Cell<Option<usize>> = const { Cell::new(None) }; // the keyboard's row in the content
    static IN_SIDE: Cell<bool> = const { Cell::new(true) }; // the keyboard is in the section list
    static KEYS: Cell<bool> = const { Cell::new(false) }; // the last input was a key: the focus ring shows
    static HOVER: Cell<Option<Hit>> = const { Cell::new(None) };
    static SCROLL: Cell<i32> = const { Cell::new(0) }; // logical px
    static ARMED: Cell<bool> = const { Cell::new(false) }; // a confirm row was clicked once
    static RESET_ARMED: Cell<bool> = const { Cell::new(false) }; // the section reset was clicked once (it asks twice)
    static Q: RefCell<String> = const { RefCell::new(String::new()) }; // what is typed to find a setting
    static SEARCH_F: Cell<bool> = const { Cell::new(false) }; // the search field holds the keyboard (its caret shows)
    static SLIDE: Cell<u32> = const { Cell::new(0) }; // the section names' slide: ms since it began
    static ANIM: Cell<bool> = const { Cell::new(false) }; // the last paint drew a sliding name
    static SLIDE_T: Cell<bool> = const { Cell::new(false) }; // the slide timer is armed
    static MID_ON: Cell<bool> = const { Cell::new(false) }; // the middle button's autoscroll is on
    static MIDS: Cell<(i32, i32)> = const { Cell::new((0, 0)) }; // its anchor (device px)
    static MID_V: Cell<i32> = const { Cell::new(0) }; // the last step it took (logical px a tick)
    static SEEK: Cell<Option<usize>> = const { Cell::new(None) }; // a search result to bring into view on the next paint (its real tops)
    static HITS: RefCell<Vec<(RECT, Hit)>> = const { RefCell::new(Vec::new()) }; // what the last paint drew where
    static TOPS: RefCell<Vec<i32>> = const { RefCell::new(Vec::new()) }; // the last paint's row tops (logical px from the first row), and the end
}

fn snip_toggle_label(snip: i18n::shortcuts::Shortcut, shot: i18n::shortcuts::Shortcut) -> String {
    match (snip.is_none(), shot.is_none()) {
        (true, true) => t!("Перехватывать снимки экрана", "Intercept screenshots", ja: "スクリーンショットを横取り", pt: "Interceptar capturas de tela", zh: "接管截图", tw: "接管截圖", ar: "اعتراض لقطات الشاشة", uk: "Перехоплювати знімки екрана", pl: "Przechwytuj zrzuty ekranu").into(),
        (true, false) => tf!("Перехватывать {}", "Intercept {}", ja: "{} を横取り", pt: "Interceptar {}", zh: "接管 {}", tw: "接管 {}", ar: "اعتراض {}", uk: "Перехоплювати {}", pl: "Przechwytuj {}", shot.format()),
        (false, true) => tf!("Перехватывать {}", "Intercept {}", ja: "{} を横取り", pt: "Interceptar {}", zh: "接管 {}", tw: "接管 {}", ar: "اعتراض {}", uk: "Перехоплювати {}", pl: "Przechwytuj {}", snip.format()),
        (false, false) => tf!("Перехватывать {} / {}", "Intercept {} / {}", ja: "{} / {} を横取り", pt: "Interceptar {} / {}", zh: "接管 {} / {}", tw: "接管 {} / {}", ar: "اعتراض {} / {}", uk: "Перехоплювати {} / {}", pl: "Przechwytuj {} / {}", snip.format(), shot.format()),
    }
}

pub unsafe fn invalidate() {
    let h = WIN.get();
    if !h.is_null() && IsWindow(h) != 0 {
        InvalidateRect(h, null(), 0);
    }
}

fn title() -> &'static str {
    t!("Настройки панели", "Bar settings", ja: "バーの設定", pt: "Configurações da barra", zh: "任务栏设置", es: "Configuración de la barra", de: "Leisteneinstellungen", fr: "Paramètres de la barre", tr: "Çubuk ayarları", tw: "工作列設定", ko: "작업 표시줄 설정", ar: "إعدادات الشريط", uk: "Налаштування панелі", pl: "Ustawienia paska")
}

/// (glyph, name, what it holds) of each section, in order.
fn sections() -> [(&'static str, &'static str, &'static str); 10] {
    [
        ("\u{E790}", t!("Персонализация", "Personalization", ja: "個人用設定", pt: "Personalização", zh: "个性化", cs: "Přizpůsobení", es: "Personalización", de: "Personalisierung", fr: "Personnalisation", tr: "Kişiselleştirme", tw: "個人化", ko: "개인 설정", ar: "التخصيص", uk: "Персоналізація", pl: "Personalizacja"), t!("Режим и цвет акцента", "Mode and accent color", ja: "モードとアクセント カラー", pt: "Modo e cor de destaque", zh: "模式和强调色", cs: "Režim a barva motivu", es: "Modo y color de énfasis", de: "Modus und Akzentfarbe", fr: "Mode et couleur d’accentuation", tr: "Mod ve vurgu rengi", tw: "模式與輔色", ko: "모드 및 강조 색")),
        ("\u{E91B}", t!("Прозрачность", "Transparency", ja: "透明度", pt: "Transparência", zh: "透明度", cs: "Průhlednost", es: "Transparencia", de: "Transparenz", fr: "Transparence", tr: "Saydamlık", tw: "透明度", ko: "투명도", ar: "الشفافية", uk: "Прозорість", pl: "Przezroczystość"), t!("Панель задач", "Taskbar", ja: "タスク バー", pt: "Barra de tarefas", zh: "任务栏", cs: "Hlavní panel", es: "Barra de tareas", de: "Taskleiste", fr: "Barre des tâches", tr: "Görev çubuğu", tw: "工作列", ko: "작업 표시줄", ar: "شريط المهام", uk: "Панель завдань", pl: "Pasek zadań")),
        ("\u{E740}", t!("Положение и размер", "Position and size", ja: "位置とサイズ", pt: "Posição e tamanho", zh: "位置与大小", es: "Posición y tamaño", de: "Position und Größe", fr: "Position et taille", tr: "Konum ve boyut", tw: "位置與大小", ko: "위치 및 크기", ar: "الموضع والحجم", uk: "Положення та розмір", pl: "Położenie i rozmiar"), t!("У какого края экрана и насколько крупно", "Which edge of the screen, and how big", ja: "画面のどの端に置くか、どのくらいの大きさか", pt: "Em qual borda da tela e de que tamanho", zh: "位于屏幕哪一边，以及大小", es: "En qué borde de la pantalla y de qué tamaño", de: "An welchem Bildschirmrand und wie groß", fr: "Bord de l’écran et dimensions", tr: "Ekranın hangi kenarında, ne kadar büyük?", tw: "螢幕的哪一側，以及大小", ko: "작업 표시줄을 둘 화면 가장자리와 크기", ar: "أي حافة من الشاشة، وما حجمها", uk: "Біля якого краю екрана та якого розміру", pl: "Która krawędź ekranu i jak duży")),
        ("\u{E8A9}", t!("Кнопки на панели", "Buttons on the bar", ja: "バーのボタン", pt: "Botões na barra", zh: "任务栏按钮", es: "Botones de la barra", de: "Schaltflächen in der Leiste", fr: "Boutons de la barre", tr: "Çubuktaki düğmeler", tw: "工作列按鈕", ko: "작업 표시줄 버튼", ar: "الأزرار على الشريط", uk: "Кнопки на панелі", pl: "Przyciski na pasku"), t!("Где они стоят и какие видны", "Where they sit and which are shown", ja: "ボタンの位置と表示するもの", pt: "Onde ficam e quais aparecem", zh: "按钮的位置以及显示哪些", es: "Dónde van y cuáles se muestran", de: "Wo sie stehen und welche angezeigt werden", fr: "Leur position et ceux qui sont affichés", tr: "Nerede duracaklar ve hangileri görünecek?", tw: "按鈕的位置與顯示項目", ko: "버튼 위치와 표시할 항목", ar: "مكانها وأيها يُعرض", uk: "Де розташовані та які показано", pl: "Gdzie są i które są widoczne")),
        ("\u{E7F4}", t!("Окна и уведомления", "Windows and notifications", ja: "ウィンドウと通知", pt: "Janelas e notificações", zh: "窗口与通知", es: "Ventanas y notificaciones", de: "Fenster und Benachrichtigungen", fr: "Fenêtres et notifications", tr: "Pencereler ve bildirimler", tw: "視窗與通知", ko: "창 및 알림", ar: "النوافذ والإشعارات", uk: "Вікна та сповіщення", pl: "Okna i powiadomienia"), t!("Как ведут себя окна, мониторы и уведомления", "How windows, monitors and notifications behave", ja: "ウィンドウ、モニター、通知の動作", pt: "Como janelas, monitores e notificações se comportam", zh: "窗口、显示器和通知的行为", es: "Cómo se comportan las ventanas, los monitores y las notificaciones", de: "Wie sich Fenster, Monitore und Benachrichtigungen verhalten", fr: "Comportement des fenêtres, des écrans et des notifications", tr: "Pencereler, ekranlar ve bildirimler nasıl davransın?", tw: "視窗、顯示器與通知的運作方式", ko: "창, 모니터 및 알림 동작 설정", ar: "كيفية تصرف النوافذ والشاشات والإشعارات", uk: "Як поводяться вікна, монітори та сповіщення", pl: "Jak zachowują się okna, monitory i powiadomienia")),
        ("\u{E7F8}", t!("Динамический остров", "Dynamic Island", ja: "ダイナミック アイランド", pt: "Ilha dinâmica", zh: "灵动岛", tw: "動態島", ar: "Dynamic Island", uk: "Динамічний острів", pl: "Dynamiczna wyspa"), t!("Капсула вверху экрана: часы, музыка, батарея", "A pill at the top of the screen: clock, music, battery", ja: "画面上部のピル: 時計、音楽、バッテリー", pt: "Uma cápsula no topo da tela: relógio, música, bateria", zh: "屏幕顶部的胶囊：时钟、音乐、电池", tw: "螢幕頂端的膠囊列：時鐘、音樂、電池", ar: "كبسولة في أعلى الشاشة: الساعة، الموسيقى، البطارية", uk: "Капсула вгорі екрана: годинник, музика, батарея", pl: "Pigułka u góry ekranu: zegar, muzyka, bateria")),
        ("\u{E722}", t!("Снимки экрана", "Screenshots", tw: "螢幕擷取畫面", ar: "لقطات الشاشة", uk: "Знімки екрана", pl: "Zrzuty ekranu"), t!("Клавиша, куда сохранять, формат и загрузка", "Hotkey, where to save, format and upload", tw: "快速鍵、儲存位置、格式與上傳")),
        ("\u{E774}", t!("Язык", "Language", ja: "言語", pt: "Idioma", zh: "语言", es: "Idioma", de: "Sprache", fr: "Langue", tr: "Dil", tw: "語言", ko: "언어", ar: "اللغة", uk: "Мова", pl: "Język"), t!("Язык всех программ ElevenRust", "The language of every ElevenRust program", ja: "すべての ElevenRust プログラムの言語", pt: "O idioma de todos os programas da ElevenRust", zh: "所有 ElevenRust 程序的语言", es: "El idioma de todos los programas de ElevenRust", de: "Die Sprache aller ElevenRust-Programme", fr: "Langue de tous les programmes ElevenRust", tr: "Tüm ElevenRust programlarının dili", tw: "所有 ElevenRust 程式的語言", ko: "모든 ElevenRust 프로그램의 언어")),
        ("\u{E777}", t!("Сброс", "Reset", ja: "リセット", pt: "Restaurar", zh: "重置", es: "Restablecer", de: "Zurücksetzen", fr: "Réinitialiser", tr: "Sıfırla", tw: "重設", ko: "초기화", uk: "Скидання", ar: "إعادة تعيين", pl: "Resetuj"), t!("Тема, цвета, панель. Сохранённые виды останутся", "Theme, colors, bar. Saved looks stay", ja: "テーマ、色、バー。保存した外観は残ります", pt: "Tema, cores, barra. As aparências salvas permanecem", zh: "主题、颜色、任务栏。已保存的外观保留", es: "Tema, colores, barra. Los aspectos guardados se conservan", de: "Design, Farben, Leiste. Gespeicherte Designs bleiben erhalten", fr: "Thème, couleurs et barre. Les apparences enregistrées sont conservées", tr: "Tema, renkler ve çubuk sıfırlanır. Kayıtlı görünümler kalır", tw: "佈景主題、色彩、工作列。已儲存的外觀會保留", ko: "테마, 색상, 작업 표시줄을 초기화합니다. 저장한 모양은 유지됩니다.", ar: "السمة والألوان والشريط. تبقى المظاهر المحفوظة", uk: "Тема, кольори, панель. Збережені вигляди залишаться", pl: "Motyw, kolory, pasek. Zapisane wyglądy zostają")),
        ("\u{E700}", t!("Меню панели", "Bar menu", ja: "バーのメニュー", pt: "Menu da barra", zh: "任务栏菜单", es: "Menú de la barra", de: "Leistenmenü", fr: "Menu de la barre", tr: "Çubuk menüsü", tw: "工作列選單", ko: "작업 표시줄 메뉴", ar: "قائمة الشريط", uk: "Меню панелі", pl: "Menu paska"), t!("Что открывает правый клик по панели, и в каком порядке", "What a right click on the bar opens, and in what order", ja: "バーを右クリックしたときの項目とその順序", pt: "O que um clique direito na barra abre, e em que ordem", zh: "右键点击任务栏打开的内容及其顺序", es: "Lo que abre un clic derecho en la barra, y en qué orden", de: "Was ein Rechtsklick auf die Leiste öffnet, und in welcher Reihenfolge", fr: "Ce qu'ouvre un clic droit sur la barre, et dans quel ordre", tr: "Çubuğa sağ tıklamanın açtığı şey ve sırası", tw: "右鍵點擊工作列會開啟的項目及其順序", ko: "작업 표시줄을 오른쪽 클릭했을 때 열리는 항목과 순서", ar: "ما يفتحه النقر الأيمن على الشريط، وبأي ترتيب", uk: "Що відкриває правий клік по панелі та в якому порядку", pl: "Co otwiera prawy przycisk na pasku i w jakiej kolejności")),
    ]
}

pub(crate) fn side_name(s: i18n::style::Side) -> &'static str {
    use i18n::style::Side::*;
    match s {
        Bottom => t!("Снизу", "Bottom", ja: "下", pt: "Embaixo", zh: "底部", es: "Abajo", de: "Unten", fr: "Bas", tr: "Alt", tw: "底部", ko: "아래", ar: "الأسفل", uk: "Знизу", pl: "Dół"),
        Top => t!("Сверху", "Top", ja: "上", pt: "Em cima", zh: "顶部", es: "Arriba", de: "Oben", fr: "Haut", tr: "Üst", tw: "頂端", ko: "위", ar: "الأعلى", uk: "Зверху", pl: "Góra"),
        Left => t!("Слева", "Left", ja: "左", pt: "Esquerda", zh: "左侧", es: "Izquierda", de: "Links", fr: "Gauche", tr: "Sol", tw: "左側", ko: "왼쪽", pl: "Lewo"),
        Right => t!("Справа", "Right", ja: "右", pt: "Direita", zh: "右侧", es: "Derecha", de: "Rechts", fr: "Droite", tr: "Sağ", tw: "右側", ko: "오른쪽", pl: "Prawo"),
    }
}

pub(crate) fn size_name(n: u8) -> &'static str {
    match n {
        3 => t!("Очень маленькая", "Very small", ja: "極小", pt: "Muito pequena", zh: "极小", es: "Muy pequeña", de: "Sehr klein", fr: "Très petit", tr: "Çok küçük", tw: "極小", ko: "아주 작게", ar: "صغير جدًا", uk: "Дуже мала", pl: "Bardzo mały"),
        0 => t!("Маленькая", "Small", ja: "小", pt: "Pequena", zh: "小", es: "Pequeña", de: "Klein", fr: "Petit", tr: "Küçük", tw: "小", ko: "작게", ar: "صغير", uk: "Мала", pl: "Mały"),
        2 => t!("Большая", "Large", ja: "大", pt: "Grande", zh: "大", es: "Grande", de: "Groß", fr: "Grand", tr: "Büyük", tw: "大", ko: "크게", ar: "كبير", uk: "Велика", pl: "Duży"),
        _ => t!("Обычная", "Normal", ja: "通常", pt: "Normal", zh: "正常", tw: "標準", ko: "보통", ar: "عادي", uk: "Звичайна"),
    }
}

/// Repaints the bar in the new look; `moved` = its place or size may have changed too.
pub(crate) unsafe fn relook(moved: bool) {
    let bar = BAR.load(Relaxed) as HWND;
    if bar.is_null() {
        return; // `--preview settings`: no bar to move, and no work area of anyone else's to reserve
    }
    place(bar);
    if moved {
        bar_anim(bar);
    }
    apply_opacity(bar);
    InvalidateRect(bar, null(), 0);
}

/// Bar transparency. Below 100 % only the background fades: the bar is then drawn with per-pixel alpha (see `present`).
pub(crate) unsafe fn apply_opacity(hwnd: HWND) {
    // a window of Liquid Glass shows its frames with UpdateLayeredWindow itself (liquid.rs)
    if !GetPropW(hwnd, crate::wide("liquid").as_ptr()).is_null() {
        return;
    }
    layer(hwnd, crate::opacity_dialog::opacity() < 100);
}

fn pct(v: impl std::fmt::Display) -> String {
    format!("{v} %")
}

/// Height of the Bar menu editor's picture of the menu, in logical px: the menu's own paddings, its rows, and
/// the room a divider takes above the row it breaks.
fn menu_preview_h() -> i32 {
    let preview = crate::barmenu::shown(&crate::barmenu::order(), |_| true);
    12 + preview.iter().map(|(_, sep)| if *sep { 9 } else { 0 } + crate::fly::menu_row_h()).sum::<i32>()
}

/// The settings window while it waits for a new screenshot hotkey (0: it does not).
static RECORD: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

thread_local! {
    /// Conflict message from the last rejected screenshot shortcut recording.
    static SHOT_CONFLICT: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Rejects a screenshot shortcut assignment if it collides with another active shortcut.
fn check_screenshot_shortcut(s: i18n::shortcuts::Shortcut, table: &i18n::shortcuts::Table, only_installed: bool) -> Result<(), i18n::shortcuts::Action> {
    match i18n::shortcuts::conflict_for(i18n::shortcuts::Action::BarScreenshot, s, table, only_installed) {
        Some(other) => Err(other),
        None => Ok(()),
    }
}

/// Formats the localized conflict message shown when a recorded screenshot shortcut is rejected.
fn shot_conflict_msg(other: i18n::shortcuts::Action) -> String {
    tf!(
        "Конфликт: уже занято действием «{}» ({})",
        "Conflict: already used by \"{}\" ({})",
        ja: "競合: 「{}」({}) で使用中",
        pt: "Conflito: já usado por \"{}\" ({})",
        zh: "冲突：已被「{}」({}) 占用",
        tw: "衝突：已被「{}」({}) 使用", ar: "تعارض: مستخدم بالفعل بواسطة \"{}\" ({})", uk: "Конфлікт: уже зайнято дією «{}» ({})", pl: "Konflikt: już używany przez „{}” ({})",
        other.label(),
        other.tool().name()
    )
}

/// The keyboard hook's key press, while the settings wait for a new hotkey: true = taken. Esc keeps the old one.
pub(crate) unsafe fn record_key(vk: u32) -> bool {
    let h = RECORD.load(Relaxed) as HWND;
    // modifiers come with the key that follows them
    if h.is_null() || matches!(vk, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5 | 0xE8) {
        return false;
    }
    if GetForegroundWindow() != h {
        RECORD.store(0, Relaxed); // the window was left or closed: every key is the user's again
        return false;
    }
    if vk != VK_ESCAPE as u32 {
        let held = |k: u16| GetAsyncKeyState(k as i32) < 0;
        let set = [(VK_CONTROL, shotcfg::CTRL), (VK_SHIFT, shotcfg::SHIFT), (VK_MENU, shotcfg::ALT), (VK_LWIN, shotcfg::WIN), (VK_RWIN, shotcfg::WIN)].into_iter().filter(|&(k, _)| held(k)).fold(vk, |s, (_, bit)| s | bit);
        if !shotcfg::hotkey_allowed(set) {
            return true; // a letter alone: wait for a better one
        }
        let s = shotcfg::to_shortcut(set);
        let current = i18n::shortcuts::snapshot();
        if let Err(other) = check_screenshot_shortcut(s, &current, true) {
            SHOT_CONFLICT.with(|c| *c.borrow_mut() = Some(shot_conflict_msg(other)));
            RECORD.store(0, Relaxed);
            InvalidateRect(h, null(), 0);
            return true;
        }
        SHOT_CONFLICT.with(|c| *c.borrow_mut() = None);
        let _ = i18n::shortcuts::set(i18n::shortcuts::Action::BarScreenshot, s);
        crate::set_opt(Opt::ShotKey, 0);
    } else {
        SHOT_CONFLICT.with(|c| *c.borrow_mut() = None);
    }
    RECORD.store(0, Relaxed);
    InvalidateRect(h, null(), 0);
    true
}

const SHOT_TEMPLATE: &str = "\
# ElevenRust screenshots. Save the file and the next screenshot uses it.
# folder = D:\\Screenshots
# name: %Y %m %d %H %M %S, %window (the program in front), %%
name = Screenshot %Y-%m-%d %H-%M-%S
#
# Upload (switched on in Bar settings > Screenshots). Nothing is sent while there is no url.
# method = POST            (GET, POST, PUT, PATCH)
# body = multipart         (multipart, form, json, xml, binary)
# file_field = file        (multipart: the field the picture goes in)
# field.NAME = value       (multipart and form fields; in form, %base64 is the picture)
# header.NAME = value
# template = {\"image\":\"%base64\",\"name\":\"%name\"}     (the json / xml body)
# link = attachments.0.url (where the address is in a JSON answer; empty: the whole answer is the address)
#
# catbox.moe:
# url = https://catbox.moe/user/api.php
# file_field = fileToUpload
# field.reqtype = fileupload
# field.userhash = your hash
#
# Discord webhook (keep ?wait=true, or Discord answers nothing):
# url = https://discord.com/api/webhooks/ID/TOKEN?wait=true
# link = attachments.0.url
";

fn shot_text() -> String {
    std::fs::read_to_string(shot::cfg_file()).unwrap_or_else(|_| SHOT_TEMPLATE.replace('\n', "\r\n"))
}

/// Opens the tray hide list (one exe name or icon GUID per line) in Notepad, writing a template on first use.
unsafe fn edit_hide_file() {
    let file = appdata_file("topbar-hide-tray-icons.txt");
    if !file.is_file() {
        let _ = std::fs::write(&file, "# Tray icons to hide, one per line: an exe name (steam.exe) or a GUID as 32 hex digits.\n# Restart the bar to apply.\n");
    }
    let notepad = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_default()).join(r"System32\notepad.exe");
    i18n::launch::executable_args(&notepad, &[&file.to_string_lossy()]);
}

/// Opens topbar-shot.txt in Notepad, in the user's own session (the bar runs elevated).
unsafe fn edit_shot_file() {
    let file = shot::cfg_file();
    if !file.is_file() {
        let _ = std::fs::write(&file, shot_text());
    }
    let notepad = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_default()).join(r"System32\notepad.exe");
    i18n::launch::executable_args(&notepad, &[&file.to_string_lossy()]);
}

unsafe fn pick_folder(owner: HWND) -> Option<String> {
    use windows::Win32::{System::Com::*, UI::Shell::*};
    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
    d.SetOptions(d.GetOptions().ok()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
    d.Show(Some(windows::Win32::Foundation::HWND(owner as _))).ok()?;
    let path = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
    let out = path.to_string().ok();
    CoTaskMemFree(Some(path.0 as _));
    out
}

/// The "Screenshots" section.
unsafe fn shot_rows() -> Vec<Row> {
    let c = shot::cfg();
    let on = |o: Opt| crate::opt(o) == 0;
    let key = if RECORD.load(Relaxed) != 0 {
        t!("Нажмите клавиши… (Esc: отмена)", "Press the keys… (Esc cancels)", ja: "キーを押してください… (Esc で中止)", pt: "Pressione as teclas… (Esc cancela)", zh: "请按键…（Esc 取消）", tw: "請按下按鍵…（按 Esc 取消）", ar: "اضغط المفاتيح… (Esc يلغي)", uk: "Натисніть клавіші… (Esc: скасувати)", pl: "Naciśnij klawisze… (Esc anuluje)").to_string()
    } else if let Some(msg) = SHOT_CONFLICT.with(|c| c.borrow().clone()) {
        msg
    } else {
        i18n::shortcuts::get(i18n::shortcuts::Action::BarScreenshot).display()
    };
    let mut v = vec![
        head(t!("Горячая клавиша", "Hotkey", ja: "ホットキー", pt: "Atalho", zh: "快捷键", tw: "快速鍵", ar: "مفتاح الاختصار", uk: "Гаряча клавіша", pl: "Skrót klawiszowy")),
        toggle(snip_toggle_label(i18n::shortcuts::get(i18n::shortcuts::Action::BarSnip), i18n::shortcuts::get(i18n::shortcuts::Action::BarScreenshot)), on(Opt::NoSnip), || flip(Opt::NoSnip)),
        Row::new(t!("Клавиша снимка (с Alt: только окно)", "Screenshot key (with Alt: the window only)", ja: "撮影キー (Alt 併用でウィンドウのみ)", pt: "Tecla de captura (com Alt: só a janela)", zh: "截图键（加 Alt 仅当前窗口）", tw: "截圖按鍵（搭配 Alt 僅擷取目前視窗）"), Kind::Action, |_| {
            SHOT_CONFLICT.with(|c| *c.borrow_mut() = None);
            RECORD.store(WIN.get() as usize, Relaxed);
        }).hint(key),
        toggle(t!("PrtSc и при запущенном Проводнике", "PrtSc under Explorer too", ja: "エクスプローラー起動中も PrtSc", pt: "PrtSc também com o Explorer", zh: "资源管理器运行时也接管 PrtSc", tw: "檔案總管執行時也接管 PrtSc", ar: "PrtSc مع Explorer أيضًا", uk: "PrtSc і коли запущено Провідник", pl: "PrtSc także przy działającym Eksploratorze"), !on(Opt::ShotAlways), || flip(Opt::ShotAlways)),
        toggle(t!("Клавиша снимка выбирает область", "The key captures a region", ja: "PrtSc で範囲を切り取る", pt: "PrtSc captura uma região", zh: "PrtSc 截取所选区域", es: "ImprPant captura una región", de: "PrtSc erfasst einen Bereich", fr: "PrtSc capture une zone", tr: "PrtSc bir bölgeyi yakalar", tw: "按 PrtSc 擷取選取區域", ko: "PrtSc 키로 선택 영역 캡처", ar: "المفتاح يلتقط منطقة", uk: "Клавіша знімка вибирає область", pl: "Klawisz przechwytuje obszar"), crate::prtsc_region(), || crate::set_opt(Opt::PrtScRegion, if crate::prtsc_region() { 2 } else { 1 })).hint(t!("Кнопка острова тоже", "Island button too", ja: "アイランドのボタンも", pt: "Botão da ilha também", zh: "岛按钮也适用", es: "También el botón de la isla", de: "Auch die Insel-Schaltfläche", fr: "Aussi le bouton de l’île", tr: "Ada düğmesi de", tw: "島嶼按鈕也適用", ko: "아일랜드 버튼도", ar: "زر الجزيرة أيضًا", uk: "Кнопка острова також", pl: "Także przycisk wyspy")),
        head(t!("Куда сохранять", "Where it goes", ja: "保存先", pt: "Destino", zh: "保存位置", tw: "儲存位置", ar: "إلى أين يذهب", uk: "Куди зберігати", pl: "Gdzie trafia")),
        toggle(t!("В буфер обмена", "To the clipboard", ja: "クリップボードへ", pt: "Para a área de transferência", zh: "复制到剪贴板", tw: "複製到剪貼簿", ar: "إلى الحافظة", uk: "До буфера обміну", pl: "Do schowka"), on(Opt::ShotNoClip), || {
            flip(Opt::ShotNoClip);
            if crate::opt(Opt::ShotNoClip) != 0 {
                crate::set_opt(Opt::ShotNoFile, 0); // a screenshot has to go somewhere
            }
        }),
        toggle(t!("В файл", "To a file", ja: "ファイルへ", pt: "Para um arquivo", zh: "保存为文件", tw: "儲存為檔案", ar: "إلى ملف", uk: "У файл", pl: "Do pliku"), on(Opt::ShotNoFile), || {
            flip(Opt::ShotNoFile);
            if crate::opt(Opt::ShotNoFile) != 0 {
                crate::set_opt(Opt::ShotNoClip, 0);
            }
        }),
        Row::new(t!("Папка", "Folder", ja: "フォルダー", pt: "Pasta", zh: "文件夹", tw: "資料夾", ar: "المجلد", uk: "Тека", pl: "Folder"), Kind::Action, |_| {
            if let Some(path) = pick_folder(WIN.get()) {
                let _ = std::fs::write(shot::cfg_file(), shotcfg::with_line(&shot_text(), "folder", &path));
            }
        }).hint(shot::folder(&c).to_string_lossy()),
        Row::new(t!("Шаблон имени и загрузка (текстовый файл)", "Name template and upload (text file)", ja: "ファイル名とアップロード (テキスト)", pt: "Nome do arquivo e envio (arquivo de texto)", zh: "文件名模板与上传（文本文件）", tw: "檔名範本與上傳（文字檔）"), Kind::Action, |_| edit_shot_file()).hint(if c.name.is_empty() { shotcfg::DEFAULT_NAME.to_string() } else { c.name.clone() }),
        head(t!("Формат", "Format", ja: "形式", pt: "Formato", zh: "格式", tw: "格式", ar: "التنسيق", uk: "Формат", pl: "Format")),
        choice(t!("Формат файла", "File format", ja: "ファイル形式", pt: "Formato do arquivo", zh: "文件格式", tw: "檔案格式", ar: "تنسيق الملف", uk: "Формат файлу", pl: "Format pliku"), &[(0, "PNG".to_string()), (1, "JPG".to_string()), (2, "WEBP".to_string())], crate::opt(Opt::ShotFormat), |f| crate::set_opt(Opt::ShotFormat, f)),
    ];
    if crate::opt(Opt::ShotFormat) == 1 {
        let q: Vec<_> = [60u32, 75, 85, 90, 95, 100].into_iter().map(|q| (q, q.to_string())).collect();
        v.push(choice(t!("Качество JPG", "JPG quality", ja: "JPG の品質", pt: "Qualidade do JPG", zh: "JPG 质量", tw: "JPG 品質", ar: "جودة JPG", uk: "Якість JPG", pl: "Jakość JPG"), &q, match crate::opt(Opt::ShotQuality) { 0 => 90, q => q }, |q| crate::set_opt(Opt::ShotQuality, q)));
    }
    v.push(head(t!("Запись экрана", "Screen recording", ja: "画面録画", pt: "Gravação de tela", zh: "屏幕录制", cs: "Nahrávání obrazovky", es: "Grabación de pantalla", de: "Bildschirmaufnahme", fr: "Enregistrement d’écran", tr: "Ekran kaydı", tw: "螢幕錄影", ko: "화면 녹화", ar: "تسجيل الشاشة", uk: "Запис екрана", pl: "Nagrywanie ekranu")));
    v.push(toggle(t!("Записывать звук компьютера", "Record the computer's sound", ja: "PC の音声も録音", pt: "Gravar o som do computador", zh: "录制电脑声音", cs: "Nahrávat zvuk počítače", es: "Grabar el sonido del equipo", de: "Ton des Computers aufnehmen", fr: "Enregistrer le son de l’ordinateur", tr: "Bilgisayarın sesini kaydet", tw: "錄製電腦聲音", ko: "컴퓨터 소리 녹음", ar: "تسجيل صوت الكمبيوتر", uk: "Записувати звук комп'ютера", pl: "Nagrywaj dźwięk komputera"), on(Opt::RecNoSound), || flip(Opt::RecNoSound)).hint(i18n::shortcuts::get(i18n::shortcuts::Action::BarRecord).display()));
    v.push(head(t!("Загрузка на сервер", "Upload", ja: "アップロード", pt: "Envio", zh: "上传", tw: "上傳")));
    let url = if c.url.is_empty() { t!("Адрес не задан (в текстовом файле)", "No address yet (in the text file)", ja: "URL 未設定 (テキストファイル)", pt: "Sem endereço (no arquivo de texto)", zh: "未设置网址（见文本文件）", tw: "尚未設定網址（見文字檔）").to_string() } else { c.url.split("://").nth(1).and_then(|r| r.split('/').next()).unwrap_or("").to_string() };
    v.push(toggle(t!("Загружать каждый снимок", "Upload every screenshot", ja: "撮影のたびにアップロード", pt: "Enviar cada captura", zh: "每次截图后上传", tw: "每次截圖後上傳"), !on(Opt::ShotUpload), || flip(Opt::ShotUpload)).hint(url));
    v
}

/// Historical skins only contribute their geometry, never their paint.
fn layout_choice(style: Style) -> Style {
    match style { Style::Mac | Style::Dock => Style::Dock, Style::Tiling => Style::Tiling, _ => Style::Normal }
}

/// The rows of section `s`, with what each one does.
unsafe fn rows(s: usize) -> Vec<Row> {
    use i18n::style::{self as st, Side};
    let mut v = match s {
        0 => vec![Row::new(t!("Режим и цвет акцента", "Mode and accent color", ja: "モードとアクセント カラー", pt: "Modo e cor de destaque", zh: "模式和强调色", cs: "Režim a barva motivu", es: "Modo y color de énfasis", de: "Modus und Akzentfarbe", fr: "Mode et couleur d’accentuation", tr: "Mod ve vurgu rengi", tw: "模式與輔色", ko: "모드 및 강조 색"), Kind::Action, |_| crate::fly::menus::open_appearance())
            .swatch(st::effective_accent())],
        1 => vec![
            Row::new(t!("Прозрачность", "Transparency", ja: "透明度", pt: "Transparência", zh: "透明度", cs: "Průhlednost", es: "Transparencia", de: "Transparenz", fr: "Transparence", tr: "Saydamlık", tw: "透明度", ko: "투명도", ar: "الشفافية", uk: "Прозорість", pl: "Przezroczystość"), Kind::Action, |_| crate::opacity_dialog::open())
                .hint(pct(crate::opacity_slider::transparency(crate::opacity_dialog::opacity()))),
            toggle(t!("Прозрачный фон превью окон", "Transparent preview background", ja: "プレビューの背景を透過", pt: "Fundo transparente nas prévias", zh: "透明预览背景", tw: "視窗預覽透明背景", ar: "خلفية معاينة شفافة", pl: "Przezroczyste tło podglądu"), opt(Opt::PreviewGlass) != 0, || flip(Opt::PreviewGlass)),
        ],
        2 => {
            let sides: Vec<_> = [Side::Bottom, Side::Top, Side::Left, Side::Right].into_iter().map(|s| (s, side_name(s).to_string())).collect();
            let delays: Vec<_> = [500u32, 1000, 2000, 5000].into_iter().map(|ms| (ms, tf!("{} с", "{} s", ja: "{} 秒", pt: "{} s", zh: "{} 秒", tr: "{} sn", tw: "{} 秒", ko: "{}초", ar: "{} ثانية", uk: "{} с", pl: "{} s", ms as f32 / 1000.0))).collect();
            let sizes: Vec<_> = st::BAR_SIZES.iter().map(|&n| (n, size_name(n).to_string())).collect();
            let icons: Vec<_> = [50u8, 60, 70, 80, 90, 100].into_iter().map(|v| (v, pct(v))).collect();
            let mut app_icons = vec![(0u32, t!("Авто", "Auto", ja: "自動", pt: "Auto", zh: "自动", tw: "自動", uk: "Авто", ar: "تلقائي", pl: "Auto").to_string())];
            app_icons.extend(crate::APP_ICON_SIZES.iter().map(|&v| (v, format!("{v} px"))));
            let mut nav_icons = app_icons.clone();
            nav_icons[0].1 = t!("Как у значков", "Use Icons", ja: "連動", pt: "Seguir ícones", zh: "跟随原设置", es: "Usar iconos", de: "Wie Symbole", fr: "Selon les icônes", tr: "Simgeler gibi", tw: "跟隨原設定", ko: "아이콘 기준", ar: "استخدام الأيقونات", uk: "Як у значків", pl: "Jak ikony").to_string();
            let nav = crate::opt(Opt::NavigationIconPx);
            let texts: Vec<_> = [85u32, 100, 110, 125].into_iter().map(|v| (v, pct(v))).collect();
            // room around the app icons (SPACING_AIR), narrowest first
            let spacings: Vec<(u32, String)> = [
                (1, t!("Плотно", "Tight", ja: "狭い", pt: "Apertado", zh: "紧凑", es: "Estrecho", de: "Eng", fr: "Serré", tr: "Sıkı", tw: "緊密", ko: "좁게", ar: "ضيّق", uk: "Щільно", pl: "Ciasno")),
                (2, t!("Чуть плотнее", "Tighter", ja: "やや狭い", pt: "Um pouco apertado", zh: "稍紧", es: "Algo estrecho", de: "Etwas enger", fr: "Plus serré", tr: "Biraz sıkı", tw: "稍緊", ko: "약간 좁게", ar: "أضيق", uk: "Щільніше", pl: "Nieco ciaśniej")),
                (0, t!("Обычно", "Normal", ja: "標準", pt: "Normal", zh: "正常", es: "Normal", de: "Normal", fr: "Normal", tr: "Normal", tw: "正常", ko: "보통", ar: "عادي", uk: "Звичайно", pl: "Normalnie")),
                (3, t!("Шире", "Wide", ja: "広い", pt: "Largo", zh: "宽", es: "Amplio", de: "Weit", fr: "Large", tr: "Geniş", tw: "寬", ko: "넓게", ar: "واسع", uk: "Ширше", pl: "Szeroko")),
                (4, t!("Очень широко", "Very wide", ja: "とても広い", pt: "Muito largo", zh: "很宽", es: "Muy amplio", de: "Sehr weit", fr: "Très large", tr: "Çok geniş", tw: "很寬", ko: "아주 넓게", ar: "واسع جدًا", uk: "Дуже широко", pl: "Bardzo szeroko")),
            ]
            .into_iter()
            .map(|(v, n)| (v, n.to_string()))
            .collect();
            let mut rows = vec![
                head(t!("Положение", "Position", ja: "位置", pt: "Posição", zh: "位置", es: "Posición", tr: "Konum", tw: "位置", ko: "위치", ar: "الموضع", uk: "Положення", pl: "Położenie")),
                choice(t!("Компоновка", "Layout", ja: "レイアウト", pt: "Layout", zh: "布局", cs: "Rozložení", es: "Diseño", de: "Layout", fr: "Disposition", tr: "Düzen", tw: "版面配置", ko: "레이아웃"), &[
                    (Style::Normal, t!("По настройкам", "Bar settings", ja: "バー設定", pt: "Da barra", zh: "按栏设置", cs: "Podle lišty", es: "Según la barra", de: "Leistenoptionen", fr: "Selon la barre", tr: "Çubuğa göre", tw: "依工作列設定", ko: "작업 표시줄 설정").to_string()),
                    (Style::Dock, t!("Док", "Dock", ja: "ドック", pt: "Dock", zh: "程序坞", cs: "Dok", es: "Dock", de: "Dock", fr: "Dock", tr: "Dock", tw: "Dock", ko: "독", ar: "شريط الإرساء", uk: "Док", pl: "Dok").to_string()),
                    (Style::Tiling, t!("Сверху", "Top strip", ja: "上部バー", pt: "Barra superior", zh: "顶栏", cs: "Horní lišta", es: "Barra superior", de: "Obere Leiste", fr: "Barre en haut", tr: "Üst şerit", tw: "上方列", ko: "상단 바").to_string()),
                ], layout_choice(st::layout_style()), |layout| {
                    if st::try_set_layout_style(layout).is_err() {
                        let message = t!("Не удалось сохранить компоновку панели.", "Could not save the bar layout.", ja: "バーのレイアウトを保存できませんでした。", pt: "Não foi possível salvar o layout.", zh: "无法保存任务栏布局。", cs: "Rozložení se nepodařilo uložit.", es: "No se pudo guardar el diseño.", de: "Das Layout konnte nicht gespeichert werden.", fr: "Impossible d’enregistrer la disposition.", tr: "Çubuk düzeni kaydedilemedi.", tw: "無法儲存工作列版面配置。", ko: "레이아웃을 저장할 수 없습니다.");
                        MessageBoxW(WIN.get(), wide(message).as_ptr(), wide("ElevenRust").as_ptr(), MB_OK | MB_ICONWARNING);
                    } else { relook(true); }
                }),
                choice(t!("Где панель", "Where the bar is", ja: "バーの位置", pt: "Onde fica a barra", zh: "任务栏位置", es: "Dónde está la barra", de: "Wo die Leiste ist", fr: "Position de la barre", tr: "Çubuk nerede dursun?", tw: "工作列所在位置", ko: "작업 표시줄 위치"), &sides, st::side(), |s| {
                    st::set_side(s);
                    relook(true);
                }),
                choice(t!("Прятать панель, пока она не нужна", "Hide the bar until needed", ja: "必要なときだけバーを表示", pt: "Esconder a barra até ser necessária", zh: "不用时隐藏任务栏", es: "Ocultar la barra hasta que haga falta", de: "Leiste ausblenden, bis sie gebraucht wird", fr: "Masquer la barre jusqu’à ce qu’elle soit nécessaire", tr: "Gerekene kadar çubuğu gizle", tw: "不使用時自動隱藏工作列", ko: "필요할 때까지 작업 표시줄 숨기기", ar: "إخفاء الشريط حتى الحاجة إليه", uk: "Ховати панель, доки вона не потрібна", pl: "Ukrywaj pasek, gdy nie jest potrzebny"), &[
                    (st::AutoHide::Off, t!("Нет", "Off", ja: "オフ", pt: "Não", zh: "关闭", es: "No", de: "Aus", fr: "Non", tr: "Kapalı", tw: "關閉", ko: "끔", ar: "إيقاف", uk: "Вимк.", pl: "Wył.").to_string()),
                    (st::AutoHide::Smart, t!("Под окном", "Under windows", ja: "重なる時", pt: "Sob janelas", zh: "被遮挡时", es: "Bajo ventanas", de: "Bei Fenstern", fr: "Sous fenêtre", tr: "Pencerede", tw: "被遮擋時", ko: "창에 가릴 때", ar: "أسفل النوافذ", uk: "Під вікном", pl: "Pod oknami").to_string()),
                    (st::AutoHide::Always, t!("Всегда", "Always", ja: "常に", pt: "Sempre", zh: "始终", es: "Siempre", de: "Immer", fr: "Toujours", tr: "Her zaman", tw: "一律", ko: "항상", ar: "دائمًا", uk: "Завжди", pl: "Zawsze").to_string()),
                ], st::autohide_mode(), |m| {
                    st::set_autohide_mode(m); // the reserved strip comes or goes with it
                    relook(true);
                }),
                choice(t!("Прятать, если включено, через", "When hiding is on, hide after", ja: "自動的に隠すまでの時間", pt: "Com ocultação ativa, esconder após", zh: "启用隐藏时，延迟", es: "Con la ocultación activa, ocultar tras", de: "Wenn Ausblenden aktiv ist, ausblenden nach", fr: "Délai avant masquage automatique", tr: "Gizleme açıkken şu süre sonra gizle", tw: "啟用自動隱藏時，延遲隱藏", ko: "자동 숨김 대기 시간", ar: "عند تشغيل الإخفاء، الإخفاء بعد", uk: "Ховати, якщо ввімкнено, через", pl: "Przy włączonym ukrywaniu ukryj po"), &delays, match crate::opt(Opt::HideDelay) { 0 => 2000, v => v }, |ms| {
                    crate::set_opt(Opt::HideDelay, if ms == 2000 { 0 } else { ms })
                }),
                head(t!("Размер", "Size", ja: "サイズ", pt: "Tamanho", zh: "大小", es: "Tamaño", de: "Größe", fr: "Taille", tr: "Boyut", tw: "大小", ko: "크기", ar: "الحجم", uk: "Розмір", pl: "Rozmiar")),
                choice(t!("Панель", "Bar", ja: "バー", pt: "Barra", zh: "任务栏", es: "Barra", de: "Leiste", fr: "Barre", tr: "Çubuk", tw: "工作列", ko: "작업 표시줄", ar: "الشريط", uk: "Панель", pl: "Pasek"), &sizes, st::bar_size(), |n| {
                    st::set_bar_size(n);
                    relook(true);
                }),
                toggle(t!("Длина по содержимому", "Length fits the contents", ja: "内容に合わせた幅", pt: "Comprimento conforme o conteúdo", zh: "宽度适应内容", fr: "Longueur selon le contenu", tw: "長度依內容自動調整"), crate::opt(Opt::FitContent) != 0, || {
                    flip(Opt::FitContent);
                    relook(true);
                }),
                choice(t!("Значки", "Icons", ja: "アイコン", pt: "Ícones", zh: "图标", es: "Iconos", de: "Symbole", fr: "Icônes", tr: "Simgeler", tw: "圖示", ko: "아이콘", ar: "الأيقونات", uk: "Значки", pl: "Ikony"), &icons, st::icon_size(), |v| {
                    st::set_icon_size(v);
                    reload_icons();
                    second::invalidate();
                    relook(false);
                }),
                choice(t!("Значки кнопок панели", "Taskbar button icons", ja: "タスク バーのボタン アイコン", pt: "Ícones dos botões", zh: "任务栏按钮图标", es: "Iconos de los botones", de: "Taskleistensymbole", fr: "Icônes des boutons", tr: "Görev çubuğu düğmeleri", tw: "工作列按鈕圖示", ko: "작업 표시줄 단추 아이콘", ar: "أيقونات أزرار شريط المهام", uk: "Значки кнопок панелі завдань", pl: "Ikony przycisków paska zadań"),
                    &nav_icons, if crate::APP_ICON_SIZES.contains(&nav) { nav } else { 0 }, |v| {
                        crate::set_opt(Opt::NavigationIconPx, v);
                        second::invalidate();
                        relook(false);
                    }),
                choice(t!("Значки трея", "Tray icons", ja: "トレイ アイコン", pt: "Ícones da bandeja", zh: "托盘图标", es: "Iconos de la bandeja", de: "Infobereichsymbole", fr: "Icônes de notification", tr: "Sistem tepsisi simgeleri", tw: "系統匣圖示", ko: "트레이 아이콘", ar: "أيقونات منطقة الإعلام", uk: "Значки трея", pl: "Ikony zasobnika"), &[(0u32, "16".to_string()), (18, "18".to_string()), (20, "20".to_string()), (22, "22".to_string())], crate::opt(Opt::TrayIconPx), |v| {
                    crate::set_opt(Opt::TrayIconPx, v);
                    second::invalidate();
                    let popup = TRAYFLY.get();
                    if !popup.is_null() { InvalidateRect(popup, null(), 0); }
                    relook(false);
                }),
                choice(t!("Значки программ", "App icons", ja: "アプリのアイコン", pt: "Ícones dos aplicativos", zh: "应用图标", tw: "應用程式圖示", ar: "أيقونات التطبيقات", uk: "Значки програм", pl: "Ikony aplikacji"), &app_icons, crate::opt(Opt::AppIconPx), |v| {
                    crate::set_opt(Opt::AppIconPx, v);
                    reload_icons(); // loaded again at exactly the new size: a stretched icon blurs
                    refresh_buttons();
                    second::invalidate();
                    relook(false);
                }),
                toggle(t!("Коррекция контраста значков", "Icon contrast correction", ja: "アイコンのコントラスト補正", pt: "Correção de contraste dos ícones", zh: "图标对比度校正", es: "Corrección de contraste de iconos", de: "Kontrastkorrektur für Symbole", fr: "Correction du contraste des icônes", tr: "Simge kontrast düzeltmesi", tw: "圖示對比度校正", ko: "아이콘 대비 보정", ar: "تصحيح تباين الأيقونات", uk: "Корекція контрасту значків", pl: "Korekcja kontrastu ikon"), crate::opt(Opt::NoIconContrast) == 0, || {
                    flip(Opt::NoIconContrast);
                    second::invalidate();
                    relook(false);
                }).hint(t!("Меняются только одноцветные значки", "Only single-colour icons are adjusted", ja: "単色のアイコンのみ調整します", pt: "Somente ícones de uma cor são ajustados", zh: "仅调整单色图标", tw: "僅調整單色圖示", ar: "تُضبط الأيقونات أحادية اللون فقط", uk: "Змінюються лише одноколірні значки", pl: "Dostosowywane są tylko ikony jednokolorowe")),
                choice(t!("Расстояние между значками", "Space between icons", ja: "アイコンの間隔", pt: "Espaço entre os ícones", zh: "图标间距", es: "Espacio entre iconos", de: "Abstand zwischen Symbolen", fr: "Espace entre les icônes", tr: "Simgeler arası boşluk", tw: "圖示間距", ko: "아이콘 간격", ar: "المسافة بين الأيقونات", uk: "Відстань між значками", pl: "Odstęp między ikonami"), &spacings, crate::opt(Opt::Spacing), |v| {
                    crate::set_opt(Opt::Spacing, v);
                    second::invalidate();
                    relook(true); // a fitted bar changes length with it
                }),
                choice(t!("Метка запущенной программы", "Running app mark", ja: "実行中のアプリの印", pt: "Marca de app em execução", zh: "运行中应用的标记", tw: "執行中應用程式的標記", ar: "علامة التطبيق قيد التشغيل", uk: "Позначка запущеної програми", pl: "Znacznik uruchomionej aplikacji"), &[
                    (0, t!("Полоска", "Pill", ja: "ピル", pt: "Pílula", zh: "短条", tw: "短條", ar: "كبسولة", uk: "Смужка", pl: "Pigułka").to_string()),
                    (1, t!("Точка", "Dot", ja: "ドット", pt: "Ponto", zh: "圆点", tw: "圓點", ar: "نقطة", uk: "Крапка", pl: "Kropka").to_string()),
                    (2, t!("Широкая", "Wide", ja: "ワイド", pt: "Larga", zh: "长条", tw: "寬條", ar: "واسع", uk: "Широка", pl: "Szeroki").to_string()),
                    (3, t!("Нет", "None", ja: "なし", pt: "Nenhuma", zh: "无", tw: "無", ar: "لا شيء", uk: "Немає", pl: "Brak").to_string()),
                ], crate::opt(Opt::IndicatorStyle), |v| {
                    crate::set_opt(Opt::IndicatorStyle, v);
                    second::invalidate();
                    relook(false);
                }),
                choice(t!("Текст", "Text", ja: "文字", pt: "Texto", zh: "文字", es: "Texto", fr: "Texte", tr: "Metin", tw: "文字", ko: "글자 크기", ar: "النص", uk: "Текст", pl: "Tekst"), &texts, match crate::opt(Opt::FontPct) { 0 => 100, p => p }, |v| {
                    crate::set_opt(Opt::FontPct, if v == 100 { 0 } else { v });
                    relook(false);
                }),
            ];
            if st::autohide() && !matches!(st::layout_style(), Style::Dock | Style::Mac) {
                rows.push(toggle(t!("Floating bar", "Floating bar", ja: "フローティングバー", pt: "Barra flutuante", zh: "悬浮任务栏", fr: "Barre flottante", tw: "浮動工作列"), st::floating(), || {
                    st::set_floating(!st::floating());
                    relook(true);
                }));
            }
            // the floating dock works without auto-hide: windows keep the whole screen and the bar floats over them
            if !matches!(st::layout_style(), Style::Dock | Style::Mac) && st::side() == Side::Bottom {
                rows.push(toggle(t!("Плавающий док: панель парит над окнами во весь экран", "Floating dock: the bar floats over full-screen windows", ja: "フローティングドック: 全画面ウィンドウの上にバーを浮かせる", pt: "Doca flutuante: a barra flutua sobre janelas em tela cheia", zh: "悬浮停靠栏：任务栏悬浮在占满全屏的窗口上方", es: "Dock flotante: la barra flota sobre ventanas a pantalla completa", fr: "Dock flottant : la barre flotte au-dessus des fenêtres plein écran", de: "Floating Dock: Leiste schwebt über bildfüllenden Fenstern", ko: "플로팅 도크: 전체 화면 창 위에 작업 표시줄이 떠 있음", tw: "浮動 Dock：工作列浮動於全螢幕視窗上方", ar: "قاعدة عائمة: يطفو الشريط فوق النوافذ بملء الشاشة", uk: "Плавучий док: панель ширяє над вікнами на весь екран", pl: "Pływający dok: pasek unosi się nad oknami pełnoekranowymi"), crate::opt(Opt::FloatDock) != 0, || {
                    flip(Opt::FloatDock);
                    relook(true);
                }));
            }
            rows
        }
        3 => {
            let tb = |f: fn()| move || {
                f();
                relook(true);
            };
            let cpu = [
                (0, t!("Выкл.", "Off", ja: "オフ", pt: "Desligado", zh: "关", tw: "關閉", ar: "إيقاف", uk: "Вимк.", pl: "Wył.").to_string()),
                (1, "%".to_string()),
                (2, t!("График", "Graph", ja: "グラフ", pt: "Gráfico", zh: "波形", tw: "圖表", ar: "رسم بياني", uk: "Графік", pl: "Wykres").to_string()),
            ];
            let align = [(false, t!("По центру, как в Windows 11", "Centered, like Windows 11", ja: "中央 (Windows 11 風)", pt: "No centro, como no Windows 11", zh: "居中，如同 Windows 11", es: "Al centro (Windows 11)", de: "Zentriert wie in Windows 11", fr: "Centré, comme dans Windows 11", tr: "Windows 11 gibi ortada", tw: "置中，如同 Windows 11", ko: "가운데 정렬 (Windows 11 방식)", ar: "في المنتصف، مثل Windows 11", uk: "По центру, як у Windows 11", pl: "Wyśrodkowane, jak w Windows 11").to_string()), (true, t!("Слева, как в Windows 10", "On the left, like Windows 10", ja: "左 (Windows 10 風)", pt: "À esquerda, como no Windows 10", zh: "靠左，如同 Windows 10", es: "A la izquierda (Windows 10)", de: "Links wie in Windows 10", fr: "À gauche, comme dans Windows 10", tr: "Windows 10 gibi solda", tw: "靠左，如同 Windows 10", ko: "왼쪽 정렬 (Windows 10 방식)", ar: "على اليسار، مثل Windows 10", uk: "Ліворуч, як у Windows 10", pl: "Po lewej, jak w Windows 10").to_string())];
            let start = [(false, t!("Вместе с кнопками программ", "With the app buttons", ja: "アプリのボタンと一緒", pt: "Junto com os botões dos aplicativos", zh: "与应用按钮在一起", es: "Junto a los botones de las apps", de: "Zusammen mit den App-Schaltflächen", fr: "Avec les boutons des applications", tr: "Uygulama düğmeleriyle birlikte", tw: "與應用程式按鈕在一起", ko: "앱 버튼과 함께 배치", ar: "مع أزرار التطبيقات", uk: "Разом із кнопками програм", pl: "Z przyciskami aplikacji").to_string()), (true, t!("Отдельно, в самом углу", "On its own, in the corner", ja: "単独で隅に配置", pt: "Sozinho, no canto", zh: "单独放在角落", es: "Aparte, en la esquina", de: "Für sich, in der Ecke", fr: "À part, dans le coin", tr: "Köşede tek başına", tw: "獨立放在角落", ko: "모서리에 따로 배치", ar: "وحده، في الزاوية", uk: "Окремо, у самому кутку", pl: "Osobno, w narożniku").to_string())];
            vec![
                head(t!("Где стоят", "Where they sit", ja: "配置", pt: "Onde ficam", zh: "位置", es: "Dónde van", de: "Wo sie stehen", fr: "Leur position", tr: "Nerede dursunlar?", tw: "位置", ko: "배치", ar: "مكانها", uk: "Де розташовані", pl: "Gdzie się znajdują")),
                choice(t!("Кнопки программ", "App buttons", ja: "アプリのボタン", pt: "Botões dos aplicativos", zh: "应用按钮", es: "Botones de las apps", de: "App-Schaltflächen", fr: "Boutons des applications", tr: "Uygulama düğmeleri", tw: "應用程式按鈕", ko: "앱 버튼", ar: "أزرار التطبيقات", uk: "Кнопки програм", pl: "Przyciski aplikacji"), &align, st::align_left(), |on| {
                    st::set_align_left(on);
                    relook(true);
                }),
                choice(t!("Кнопка Пуск", "Start button", ja: "スタート ボタン", pt: "Botão Iniciar", zh: "开始按钮", es: "Botón Inicio", de: "Start-Schaltfläche", fr: "Bouton Démarrer", tr: "Başlat düğmesi", tw: "「開始」按鈕", ko: "시작 버튼", ar: "زر ابدأ", uk: "Кнопка «Пуск»", pl: "Przycisk Start"), &start, st::start_left(), |on| {
                    st::set_start_left(on);
                    relook(true);
                }),
                toggle(t!("Пуск перед поиском и задачами", "Start before Search and Task View", ja: "スタートを検索とタスク ビューの前に", pt: "Iniciar antes da Pesquisa e da Visão de Tarefas", zh: "开始按钮在搜索和任务视图之前", es: "Inicio antes de Buscar y Vista de tareas", de: "Start vor Suche und Aufgabenansicht", fr: "Démarrer avant Recherche et Affichage des tâches", tr: "Başlat, Arama ve Görev Görünümü'nden önce", tw: "「開始」按鈕位於「搜尋」和「工作檢視」之前", ko: "시작 버튼을 검색 및 작업 보기 앞에 배치", ar: "ابدأ قبل البحث وعرض المهام", uk: "Пуск перед пошуком і завданнями", pl: "Start przed Szukaj i Widokiem zadań"), crate::opt(Opt::StartFirst) != 0, tb(|| flip(Opt::StartFirst))),
                toggle(t!("Не группировать окна (показывать заголовки)", "Never combine taskbar buttons (show labels)", ja: "タスクバーのボタンを結合しない（ラベルを表示）", pt: "Nunca combinar botões (mostrar títulos)", zh: "从不合并任务栏按钮（显示标题）", es: "No combinar nunca los botones de la barra (mostrar etiquetas)", fr: "Ne pas combiner les boutons de la barre des tâches (afficher les libellés)", ko: "작업 표시줄 단추를 합치지 않음 (레이블 표시)", tw: "永不合併工作列按鈕（顯示標籤）", ar: "عدم تجميع أزرار شريط المهام أبدًا (إظهار التسميات)", uk: "Не групувати вікна (показувати заголовки)", pl: "Nigdy nie łącz przycisków paska zadań (pokazuj etykiety)"), crate::opt(Opt::NeverCombine) != 0, || {
                    flip(Opt::NeverCombine);
                    refresh_buttons();
                    second::invalidate();
                    relook(true);
                }),
                head(t!("Какие видны", "Which are shown", ja: "表示するボタン", pt: "Quais aparecem", zh: "显示哪些", es: "Cuáles se muestran", de: "Welche angezeigt werden", fr: "Éléments affichés", tr: "Hangileri görünsün?", tw: "顯示項目", ko: "표시할 항목")),
                toggle(t!("Закреплённые приложения в меню Пуск", "Pinned apps in Start", ja: "スタートのピン留め済みアプリ", pt: "Aplicativos fixados no Iniciar", zh: "开始菜单中的固定应用", cs: "Připnuté aplikace v nabídce Start", es: "Aplicaciones ancladas en Inicio", de: "Angeheftete Apps in Start", fr: "Applications épinglées dans Démarrer", tr: "Başlat'ta sabitlenen uygulamalar", tw: "開始功能表中的釘選應用程式", ko: "시작 메뉴의 고정된 앱", ar: "التطبيقات المثبّتة في قائمة ابدأ", uk: "Закріплені програми в меню «Пуск»", pl: "Przypięte aplikacje w menu Start"), crate::opt(Opt::NoStartPins) == 0, tb(|| {
                    flip(Opt::NoStartPins);
                    unsafe { crate::fly::pinned_page_option_changed() };
                })),
                toggle(t!("Поиск", "Search", ja: "検索", pt: "Pesquisa", zh: "搜索", es: "Buscar", de: "Suche", fr: "Recherche", tr: "Ara", tw: "搜尋", ko: "검색", ar: "البحث", uk: "Пошук", pl: "Szukaj"), crate::opt(Opt::NoSearch) == 0, tb(|| flip(Opt::NoSearch))),
                toggle(t!("Широкое поле поиска", "Wide search field", ja: "幅の広い検索ボックス", pt: "Campo de pesquisa largo", zh: "宽搜索框", es: "Campo de búsqueda ancho", de: "Breites Suchfeld", fr: "Champ de recherche large", tr: "Geniş arama alanı", tw: "寬搜尋方塊", ko: "넓은 검색창", ar: "حقل بحث واسع", uk: "Широке поле пошуку", pl: "Szerokie pole wyszukiwania"), crate::opt(Opt::SearchPill) != 0, tb(|| flip(Opt::SearchPill))),
                toggle(t!("Представление задач", "Task View", ja: "タスク ビュー", pt: "Visão de Tarefas", zh: "任务视图", es: "Vista de tareas", de: "Aufgabenansicht", fr: "Affichage des tâches", tr: "Görev Görünümü", tw: "工作檢視", ko: "작업 보기", ar: "عرض المهام", uk: "Подання завдань", pl: "Widok zadań"), crate::opt(Opt::NoTaskView) == 0, tb(|| flip(Opt::NoTaskView))),
                toggle(t!("Кнопки перезагрузки и выключения", "Restart and shut down buttons", ja: "再起動とシャットダウンのボタン", pt: "Botões de reiniciar e desligar", zh: "重启和关机按钮", es: "Botones de reiniciar y apagar", de: "Schaltflächen für Neustart und Herunterfahren", fr: "Boutons Redémarrer et Arrêter", tr: "Yeniden başlat ve kapat düğmeleri", tw: "重新啟動與關機按鈕", ko: "다시 시작 및 종료 버튼", ar: "زرا إعادة التشغيل وإيقاف التشغيل", uk: "Кнопки перезавантаження та вимкнення", pl: "Przyciski ponownego uruchamiania i zamykania"), crate::power_shown(), tb(|| crate::set_power_shown(!crate::power_shown()))),
                // six chips only fit as the buttons' first letters (full names would be over 1000 px wide at the default window width)
                choice(t!("Порядок кнопок питания", "Power button order", tw: "電源按鈕順序", uk: "Порядок кнопок живлення", ar: "ترتيب أزرار الطاقة", pl: "Kolejność przycisków zasilania"), &[
                    [POW_R, POW_H, POW_S],
                    [POW_R, POW_S, POW_H],
                    [POW_H, POW_R, POW_S],
                    [POW_H, POW_S, POW_R],
                    [POW_S, POW_H, POW_R],
                    [POW_S, POW_R, POW_H],
                ].into_iter().enumerate().map(|(i, ks)| {
                    (i as u32, ks.iter().map(|&k| crate::power_name(k).chars().next().unwrap_or('?').to_string()).collect::<Vec<_>>().join(", "))
                }).collect::<Vec<_>>(), crate::opt(Opt::PowerOrder), |v| {
                    crate::set_opt(Opt::PowerOrder, v);
                    relook(true);
                }),
                toggle(t!("Баннер магазина модов в Пуске", "Mod store banner in Start", ja: "スタートの MOD ストア バナー", pt: "Faixa da loja de mods no Iniciar", zh: "开始菜单里的模组商店横幅", es: "Banner de la tienda de mods en Inicio", de: "Mod-Store-Banner im Start", fr: "Bannière de la boutique de mods dans Démarrer", tr: "Başlat'ta mod mağazası afişi", tw: "「開始」功能表中的模組商店橫幅", ko: "시작 메뉴의 모드 스토어 배너", ar: "لافتة متجر الإضافات في قائمة ابدأ", uk: "Банер крамниці модів у Пуску", pl: "Baner sklepu z modami w menu Start"), crate::opt(Opt::NoStore) == 0, tb(|| flip(Opt::NoStore))),
                toggle(t!("Пуск плиткой, как в Windows 11", "Start as a grid, like Windows 11", ja: "スタートをグリッド表示 (Windows 11 風)", pt: "Iniciar em grade, como no Windows 11", zh: "开始菜单网格布局，如同 Windows 11", tw: "「開始」功能表以格狀顯示，如同 Windows 11", ar: "قائمة ابدأ كشبكة، مثل Windows 11", uk: "Пуск плиткою, як у Windows 11", pl: "Start jako siatka, jak w Windows 11"), crate::opt(Opt::StartGrid) != 0, tb(|| flip(Opt::StartGrid))),
                choice(t!("Недавние приложения в Пуске", "Recent apps in Start", zh: "开始菜单的最近应用", tw: "開始功能表的最近應用程式", ar: "التطبيقات الحديثة في قائمة ابدأ", uk: "Нещодавні програми в Пуску", pl: "Ostatnie aplikacje w menu Start"), &[
                    (crate::StartRecentLayout::Off, t!("Выкл", "Off", zh: "关闭", tw: "關閉", ar: "إيقاف", uk: "Вимк", pl: "Wył.").into()),
                    (crate::StartRecentLayout::Horizontal, t!("Значки в ряд", "Horizontal icons", zh: "横排图标", tw: "橫排圖示", ar: "أيقونات أفقية", uk: "Значки в ряд", pl: "Ikony w rzędzie").into()),
                    (crate::StartRecentLayout::Vertical, t!("Список", "Vertical list", zh: "竖排列表", tw: "直向清單", ar: "قائمة عمودية", uk: "Список", pl: "Lista pionowa").into()),
                ], crate::start_recent_layout(), crate::fly::set_windows_recent_layout)
                    .hint(t!("Только приложения из этого меню. История очищается при выключении настройки или выходе панели.", "Only apps opened from this Start menu. Off or exiting the bar clears this session's history.", zh: "仅记录从此开始菜单打开的应用。关闭此设置或退出任务栏会清空本次记录。", tw: "僅記錄從此開始功能表開啟的應用程式。關閉此設定或結束工作列會清除這次的記錄。", ar: "التطبيقات المفتوحة من قائمة ابدأ هذه فقط. إيقاف هذا أو الخروج من الشريط يمسح محفوظات هذه الجلسة.", uk: "Лише програми з цього меню «Пуск». Історія очищується після вимкнення параметра або виходу з панелі.", pl: "Tylko aplikacje otwarte z tego menu Start. Wyłączenie lub zamknięcie paska czyści historię tej sesji.")),
                // off: every shortcut of the Start menu folders, manuals and uninstallers too, as before
                toggle(t!("Список приложений как в Пуске Windows", "App list like Windows' Start", ja: "Windows のスタートと同じアプリ一覧", pt: "Lista de apps como no Iniciar do Windows", zh: "应用列表与 Windows 开始菜单一致", es: "Lista de aplicaciones como en el Inicio de Windows", de: "App-Liste wie im Windows-Start", fr: "Liste d’applications comme dans Démarrer de Windows", tr: "Windows Başlat'taki gibi uygulama listesi", tw: "應用程式清單與 Windows 開始功能表一致", ko: "Windows 시작 메뉴와 같은 앱 목록", ar: "قائمة تطبيقات مثل قائمة ابدأ في Windows", uk: "Список програм як у меню «Пуск» Windows", pl: "Lista aplikacji jak w menu Start systemu Windows"), crate::opt(Opt::StartAll) == 0, tb(|| {
                    flip(Opt::StartAll);
                    std::thread::spawn(crate::fly::load_apps); // the list follows at once
                })),
                toggle(t!("Число непрочитанных у Discord", "Discord's unread count", ja: "Discord の未読数", pt: "Contagem de não lidas do Discord", zh: "Discord 未读数", tw: "Discord 未讀數", ar: "عدد غير المقروء في Discord", uk: "Кількість непрочитаних у Discord", pl: "Liczba nieprzeczytanych na Discordzie"), crate::opt(Opt::NoDiscordCount) == 0, tb(|| flip(Opt::NoDiscordCount))),
                toggle(t!("Сенсорная клавиатура", "Touch keyboard", ja: "タッチ キーボード", pt: "Teclado virtual", zh: "触摸键盘", es: "Teclado táctil", de: "Touchtastatur", fr: "Clavier tactile", tr: "Dokunmatik klavye", tw: "觸控式鍵盤", ko: "터치 키보드", ar: "لوحة مفاتيح اللمس", uk: "Сенсорна клавіатура", pl: "Klawiatura dotykowa"), crate::opt(Opt::Keyboard) != 0, tb(|| flip(Opt::Keyboard))),
                // Windows 10's "Always show all icons" is its default, Windows 11's per-icon choices seed the list instead
                toggle(t!("Все значки трея на панели", "Every tray icon on the bar", ja: "すべてのトレイ アイコンをバーに表示", pt: "Todos os ícones da bandeja na barra", zh: "所有托盘图标都显示在任务栏上", tw: "在工作列上顯示所有系統匣圖示", ar: "كل أيقونات منطقة الإعلام على الشريط", uk: "Усі значки трею на панелі", pl: "Wszystkie ikony zasobnika na pasku"), st::tray_all(), tb(|| st::set_tray_all(!st::tray_all()))),
                // this window stays one right click on the bar away
                toggle(t!("Шестерёнка", "Settings gear", ja: "設定の歯車", pt: "Engrenagem", zh: "设置齿轮", es: "Engranaje de configuración", de: "Zahnrad für Einstellungen", fr: "Engrenage des paramètres", tr: "Ayar dişlisi", tw: "設定齒輪圖示", ko: "설정 톱니바퀴", ar: "ترس الإعدادات", uk: "Шестірня", pl: "Koło zębate ustawień"), crate::opt(Opt::NoGear) == 0, tb(|| flip(Opt::NoGear))).hint(t!("эти настройки есть и по ПКМ на панели", "also on right-click on the bar", ja: "バーの右クリックでも開けます", pt: "também no botão direito da barra", zh: "右键任务栏也可打开", es: "también con clic derecho en la barra", de: "auch per Rechtsklick auf die Leiste", fr: "également par clic droit sur la barre", tr: "çubuğun sağ tık menüsünde de var", tw: "在工作列上按右鍵也可開啟", ko: "작업 표시줄을 우클릭해도 열 수 있습니다", ar: "أيضًا عند النقر الأيمن على الشريط", uk: "ці налаштування також є по ПКМ на панелі", pl: "także pod prawym przyciskiem na pasku")),
                toggle(t!("Корзина на панели", "Recycle Bin button", ja: "ごみ箱ボタン", pt: "Botão da Lixeira", zh: "回收站按钮", es: "Botón de la Papelera", de: "Papierkorb-Schaltfläche", fr: "Bouton Corbeille", tr: "Geri Dönüşüm Kutusu düğmesi", tw: "資源回收筒按鈕", ko: "휴지통 버튼", ar: "زر سلة المحذوفات", uk: "Кошик на панелі", pl: "Przycisk Kosza"), crate::opt(Opt::RecycleBin) != 0, tb(|| flip(Opt::RecycleBin))),
                // the hide list is a text file: one exe name or icon GUID per line (#1214)
                Row::new(t!("Скрытые значки трея (текстовый файл)", "Hidden tray icons (text file)", ja: "非表示にするトレイ アイコン (テキスト ファイル)", pt: "Ícones da bandeja ocultos (arquivo de texto)", zh: "隐藏的托盘图标（文本文件）", es: "Iconos de bandeja ocultos (archivo de texto)", de: "Ausgeblendete Taskleistensymbole (Textdatei)", fr: "Icônes de la barre masquées (fichier texte)", tr: "Gizlenen tray simgeleri (metin dosyası)", tw: "隱藏的通知列圖示 (文字檔)", ko: "숨길 트레이 아이콘 (텍스트 파일)", ar: "أيقونات علبة النظام المخفية (ملف نصي)", uk: "Приховані значки трея (текстовий файл)", pl: "Ukryte ikony zasobnika (plik tekstowy)"), Kind::Action, |_| edit_hide_file()).hint(t!("по одному имени программы или GUID на строку", "one exe name or GUID per line", ja: "行ごとに 1 つの exe 名または GUID", pt: "um nome exe ou GUID por linha", zh: "每行一个程序名或 GUID", es: "un nombre exe o GUID por línea", de: "ein exe-Name oder eine GUID pro Zeile", fr: "un nom exe ou un GUID par ligne", tr: "satır başına bir exe adı veya GUID", tw: "每行一個程式名稱或 GUID", ko: "줄마다 exe 이름 또는 GUID 하나", ar: "اسم exe واحد أو GUID في كل سطر", uk: "по одній назві exe або GUID на рядок", pl: "jedna nazwa exe lub GUID w wierszu")),
                head(t!("Параметры", "Settings", ja: "設定", pt: "Configurações", zh: "设置", es: "Configuración", de: "Einstellungen", fr: "Paramètres", tw: "設定", ar: "الإعدادات", uk: "Параметри", pl: "Ustawienia")),
                choice(t!("Win+I открывает", "Win+I opens", ja: "Win+I で開くもの", pt: "Win+I abre", zh: "Win+I 打开", es: "Win+I abre", de: "Win+I öffnet", fr: "Win+I ouvre", tw: "按下 Win+I 時開啟", ar: "Win+I يفتح", uk: "Win+I відкриває", pl: "Win+I otwiera"),
                    &[(false, t!("Параметры ElevenRust", "ElevenRust Settings", tw: "ElevenRust 設定").to_string()), (true, t!("Параметры Windows", "Windows Settings", ja: "Windows の設定", pt: "Configurações do Windows", zh: "Windows 设置", es: "Configuración de Windows", de: "Windows-Einstellungen", fr: "Paramètres Windows", tw: "Windows 設定", ar: "إعدادات Windows", uk: "Параметри Windows", pl: "Ustawienia systemu Windows").to_string())],
                    winrust_common::settings::native(), winrust_common::settings::set_native),
                choice(t!("Сочетание Win+D (рабочий стол)", "Show desktop shortcut (Win+D)", ja: "デスクトップの表示ショートカット (Win+D)", pt: "Atalho Mostrar área de trabalho (Win+D)", zh: "显示桌面快捷键 (Win+D)", cs: "Zkratka Zobrazit plochu (Win+D)", es: "Atajo Mostrar escritorio (Win+D)", de: "Tastenkürzel Desktop anzeigen (Win+D)", fr: "Raccourci Afficher le bureau (Win+D)", tr: "Masaüstünü göster kısayolu (Win+D)", tw: "顯示桌面快速鍵 (Win+D)", ko: "바탕 화면 보기 단축키 (Win+D)", ar: "اختصار إظهار سطح المكتب (Win+D)", uk: "Сполучення Win+D (робочий стіл)", pl: "Skrót pokazywania pulpitu (Win+D)"),
                    &[(false, t!("Все мониторы", "All monitors", ja: "すべてのモニター", pt: "Todos os monitores", zh: "所有显示器", cs: "Všechny monitory", es: "Todos los monitores", de: "Alle Monitore", fr: "Tous les écrans", tr: "Tüm monitörler", tw: "所有顯示器", ko: "모든 모니터", uk: "Усі монітори", pl: "Wszystkie monitory", ar: "كل الشاشات").to_string()), (true, t!("Только основной монитор", "Primary monitor only", ja: "メイン モニターのみ", pt: "Apenas o monitor principal", zh: "仅主显示器", cs: "Jen hlavní monitor", es: "Solo el monitor principal", de: "Nur Hauptmonitor", fr: "Écran principal uniquement", tr: "Yalnızca ana monitör", tw: "僅主要顯示器", ko: "주 모니터만", uk: "Лише основний монітор", pl: "Tylko główny monitor", ar: "الشاشة الأساسية فقط").to_string())],
                    winrust_common::desktop::primary_only(), winrust_common::desktop::set_primary_only),
                head(t!("Виджеты", "Widgets", ja: "ウィジェット", pt: "Widgets", zh: "小组件", tr: "Araçlar", tw: "小工具", ko: "위젯", ar: "الأدوات المصغّرة", uk: "Віджети", pl: "Widżety")),
                choice(t!("Загрузка процессора", "Processor load", ja: "CPU 使用率", pt: "Uso do processador", zh: "处理器占用", es: "Carga del procesador", de: "Prozessorauslastung", fr: "Charge du processeur", tr: "İşlemci yükü", tw: "處理器使用率", ko: "CPU 사용량", ar: "حِمل المعالج", uk: "Завантаження процесора", pl: "Obciążenie procesora"), &cpu, crate::opt(Opt::CpuWidget), |v| {
                    crate::set_opt(Opt::CpuWidget, v);
                    crate::widgets::poll();
                    relook(true);
                }),
                toggle(t!("Занятая память", "Memory in use", ja: "メモリ使用率", pt: "Memória em uso", zh: "内存占用", es: "Memoria en uso", de: "Belegter Arbeitsspeicher", fr: "Mémoire utilisée", tr: "Kullanılan bellek", tw: "記憶體使用率", ko: "메모리 사용량", ar: "الذاكرة قيد الاستخدام", uk: "Зайнята пам'ять", pl: "Zajęta pamięć"), crate::opt(Opt::MemWidget) != 0, tb(|| {
                    flip(Opt::MemWidget);
                    crate::widgets::poll();
                })),
                toggle(t!("Загрузка видеокарты", "Graphics card load", ja: "GPU 使用率", pt: "Uso da placa de vídeo", zh: "显卡占用", es: "Carga de la GPU", de: "GPU-Auslastung", fr: "Charge du GPU", tr: "Ekran kartı yükü", tw: "GPU 使用率", ko: "GPU 사용량", ar: "حِمل بطاقة الرسومات", uk: "Завантаження відеокарти", pl: "Obciążenie karty graficznej"), crate::opt(Opt::GpuWidget) != 0, tb(|| {
                    flip(Opt::GpuWidget);
                    crate::widgets::poll();
                })),
                toggle(t!("Занятая видеопамять", "Graphics card memory", ar: "ذاكرة بطاقة الرسومات", ja: "GPU メモリ使用率", pt: "Memória da placa de vídeo", zh: "显存占用", es: "Memoria de la GPU", de: "GPU-Speicher", fr: "Mémoire du GPU", tr: "Ekran kartı belleği", tw: "GPU 記憶體使用率", ko: "GPU 메모리 사용량", uk: "Зайнята відеопам'ять", pl: "Pamięć karty graficznej"), crate::opt(Opt::VramWidget) != 0, tb(|| {
                    flip(Opt::VramWidget); crate::widgets::poll();
                })),
                toggle(t!("Скорость сети", "Network speed", ja: "ネットワーク速度", pt: "Velocidade da rede", zh: "网速", es: "Velocidad de red", de: "Netzwerkgeschwindigkeit", fr: "Débit réseau", tr: "Ağ hızı", tw: "網路速度", ko: "네트워크 속도", ar: "سرعة الشبكة", uk: "Швидкість мережі", pl: "Szybkość sieci"), crate::opt(Opt::NetWidget) != 0, tb(|| {
                    flip(Opt::NetWidget);
                    crate::widgets::poll();
                })),
                // compact: the two readings share one pill, CPU over RAM, instead of two pills of the row
                toggle(t!("CPU и RAM в одной кнопке", "Compact CPU and RAM", ja: "CPU と RAM を 1 枚に", pt: "CPU e RAM compactos", zh: "CPU 与 RAM 合并为一张卡片", es: "CPU y RAM compactos", de: "CPU und RAM kompakt", fr: "CPU et RAM compacts", tr: "Kompakt CPU ve RAM", tw: "CPU 與 RAM 合併為一張卡片", ko: "CPU·RAM 한 장으로", ar: "CPU وRAM مضغوطان", uk: "CPU і RAM в одній кнопці", pl: "Kompaktowe CPU i RAM"), crate::opt(Opt::CompactStats) != 0, tb(|| {
                    flip(Opt::CompactStats);
                    crate::widgets::poll();
                    relook(true);
                })).hint(t!("одна кнопка: процессор над памятью", "one pill: the processor over the memory", ja: "1 枚に: CPU の上にメモリ", pt: "um cartão: CPU sobre a memória", zh: "一张卡片：处理器在上，内存在下", es: "una tarjeta: CPU sobre la memoria", de: "eine Karte: Prozessor über dem Speicher", fr: "une carte : CPU au-dessus de la mémoire", tr: "tek kart: işlemci belleğin üstünde", tw: "一張卡片：處理器在上，記憶體在下", ko: "한 장: CPU 위, 메모리 아래", ar: "كبسولة واحدة: المعالج فوق الذاكرة", uk: "одна кнопка: процесор над пам'яттю", pl: "jedna pigułka: procesor nad pamięcią")),
            ]
        }
        4 => {
            let group_clicks = [
                (0u32, t!("Обычно", "Default", ja: "既定", pt: "Padrão", zh: "默认", es: "Por defecto", de: "Standard", fr: "Par défaut", tr: "Varsayılan", tw: "預設", ko: "기본값", ar: "افتراضي", uk: "Типово", pl: "Domyślnie").to_string()),
                (1, t!("Свернуть", "Minimize", ja: "最小化", pt: "Minimizar", zh: "最小化", es: "Minimizar", de: "Minimieren", fr: "Réduire", tr: "Küçült", tw: "最小化", ko: "최소화", ar: "تصغير", uk: "Згорнути", pl: "Minimalizuj").to_string()),
                (2, t!("Цикл", "Cycle", ja: "切替", pt: "Alternar", zh: "切换", es: "Alternar", de: "Wechseln", fr: "Alterner", tr: "Döngü", tw: "切換", ko: "전환", ar: "دوري", uk: "Цикл", pl: "Przełączaj kolejno").to_string()),
            ];
            // the monitor of the main bar: one chip per monitor; no choice stored = the primary one
            let (mut devs, mut mons, mut primary) = (Vec::new(), Vec::new(), 0u32);
            for (i, (dev, r, is_primary)) in unsafe { crate::barmon::all() }.into_iter().enumerate() {
                if is_primary {
                    primary = i as u32;
                }
                devs.push(dev);
                mons.push((i as u32, tf!("Экран {} — {} × {}", "Display {} — {} × {}", ja: "ディスプレイ {} — {} × {}", pt: "Tela {} — {} × {}", zh: "显示器 {} — {} × {}", tw: "顯示器 {} — {} × {}", i + 1, r[2] - r[0], r[3] - r[1])));
            }
            let cur = crate::barmon::chosen().and_then(|c| devs.iter().position(|d| *d == c)).unwrap_or(primary as usize) as u32;
            let dev_row = devs.clone();
            let bar_mon = choice(t!("Монитор панели", "Bar's monitor", ja: "バーのモニター", pt: "Monitor da barra", zh: "任务栏所在的显示器", es: "Monitor de la barra", de: "Monitor der Leiste", fr: "Écran de la barre", tr: "Çubuğun ekranı", tw: "工作列所在顯示器", ko: "작업 표시줄 모니터", ar: "شاشة الشريط", uk: "Монітор панелі", pl: "Monitor paska"), &mons, cur, move |v| {
                let dev = dev_row.get(v as usize).cloned().unwrap_or_default();
                crate::barmon::set_chosen(&dev);
                crate::refresh_windows();
                crate::island::update();
                relook(true);
            });
            let mut v = vec![
            head(t!("Окна", "Windows", ja: "ウィンドウ", pt: "Janelas", zh: "窗口", es: "Ventanas", de: "Fenster", fr: "Fenêtres", tr: "Pencereler", tw: "視窗", ko: "창", uk: "Вікна", pl: "Windows", ar: "النوافذ")),
            toggle(t!("Разворачивать и делить экран перетаскиванием к краю", "Drag a window to a screen edge to snap it", ja: "画面の端へドラッグしてスナップ", pt: "Arrastar até a borda da tela para encaixar", zh: "拖到屏幕边缘时贴靠窗口", es: "Arrastrar al borde de la pantalla para acoplar", de: "Fenster durch Ziehen an den Rand andocken", fr: "Ancrer en glissant au bord de l’écran", tr: "Ekran kenarına sürükleyince yasla", tw: "拖曳到螢幕邊緣時貼齊視窗", ko: "화면 가장자리로 끌어 창 맞춤", ar: "اسحب نافذة إلى حافة الشاشة لإرسائها", uk: "Розгортати й ділити екран перетягуванням до краю", pl: "Przeciągnij okno do krawędzi ekranu, aby je przyciągnąć"), crate::opt(Opt::NoDragSnap) == 0, || flip(Opt::NoDragSnap)),
            toggle(t!("Прилипают к краям экрана и друг к другу", "Snap to screen edges and to each other", ja: "画面の端やほかのウィンドウに吸着", pt: "Grudam nas bordas da tela e umas nas outras", zh: "吸附到屏幕边缘和其他窗口", es: "Ajustar a los bordes de la pantalla y entre sí", de: "An Bildschirmränder und aneinander andocken", fr: "Ancrer aux bords de l’écran et entre elles", tr: "Ekran kenarlarına ve birbirine yasla", tw: "貼齊螢幕邊緣與其他視窗", ko: "창을 화면 가장자리 및 서로 맞춰 붙이기", uk: "Прилипають до країв екрана й одне до одного", ar: "الإرساء إلى حواف الشاشة وإلى بعضها بعضًا", pl: "Przyciągaj do krawędzi ekranu i do siebie nawzajem"), crate::stick(), || crate::set_stick(!crate::stick())),
            Row::new(t!("Разложить открытые окна плиткой", "Tile the open windows", ja: "開いているウィンドウを並べて表示", pt: "Organizar as janelas abertas lado a lado", zh: "平铺打开的窗口", es: "Organizar en mosaico las ventanas abiertas", de: "Offene Fenster kacheln", fr: "Disposer les fenêtres ouvertes en mosaïque", tr: "Açık pencereleri döşe", tw: "並排顯示開啟的視窗", ko: "열린 창을 나란히 배치", ar: "ترتيب النوافذ المفتوحة جنبًا إلى جنب", uk: "Розкласти відкриті вікна плиткою", pl: "Ułóż otwarte okna w kafelki"), Kind::Action, |_| {
                DestroyWindow(WIN.get()); // an action on the windows: this one gets out of the way, as the menu did
                tile_windows();
            })
            .hint(i18n::shortcuts::get(i18n::shortcuts::Action::BarTile).display()),
            Row::new(t!("Горячие клавиши…", "Keyboard shortcuts…", ja: "キーボード ショートカット…", pt: "Atalhos de teclado…", zh: "快捷键设置…", tw: "鍵盤快速鍵…", ar: "اختصارات لوحة المفاتيح…", uk: "Сполучення клавіш…", pl: "Skróty klawiszowe…"), Kind::Action, |_| {
                let _ = i18n::shortcuts::open_tool(None);
            })
            .hint("›"),
            head(t!("Несколько мониторов", "Several monitors", ja: "複数のモニター", pt: "Vários monitores", zh: "多显示器", es: "Varios monitores", de: "Mehrere Monitore", fr: "Plusieurs écrans", tr: "Birden çok ekran", tw: "多顯示器", ko: "다중 모니터", ar: "عدة شاشات", uk: "Кілька моніторів", pl: "Kilka monitorów")),
            bar_mon,
            toggle(t!("Панель на каждом мониторе", "A bar on every monitor", ja: "すべてのモニターにバー", pt: "Uma barra em cada monitor", zh: "每个显示器都有任务栏", es: "Una barra en cada monitor", de: "Eine Leiste auf jedem Monitor", fr: "Une barre sur chaque écran", tr: "Her ekranda bir çubuk", tw: "每個顯示器都顯示工作列", ko: "모든 모니터에 작업 표시줄 표시", uk: "Панель на кожному моніторі", ar: "شريط على كل شاشة", pl: "Pasek na każdym monitorze"), second::enabled(), || {
                second::set_enabled(!second::enabled());
                relook(true);
            }),
            toggle(t!("Панель каждого монитора: только его окна", "Each bar shows only its monitor's windows", ja: "各モニターのバーはそのモニターのウィンドウだけ", pt: "Cada barra mostra só as janelas do seu monitor", zh: "每个任务栏只显示本显示器的窗口", es: "Cada barra muestra solo las ventanas de su monitor", de: "Jede Leiste zeigt nur die Fenster ihres Monitors", fr: "Chaque barre affiche uniquement les fenêtres de son écran", tr: "Her çubuk yalnızca kendi ekranının pencerelerini gösterir", tw: "每個工作列僅顯示該顯示器的視窗", ko: "각 모니터의 작업 표시줄에 해당 모니터의 창만 표시", ar: "يُظهر كل شريط نوافذ شاشته فقط", uk: "Панель кожного монітора: лише його вікна", pl: "Każdy pasek pokazuje tylko okna swojego monitora"), crate::opt(Opt::OwnMonitor) != 0, || flip(Opt::OwnMonitor)),
            ];
            // what the other monitors' bars leave out: only while there are such bars
            if second::enabled() {
                v.extend([
                    toggle(t!("Кнопка «Пуск» на других мониторах", "Start button on other monitors", ja: "他のモニターのスタート ボタン", pt: "Botão Iniciar nos outros monitores", zh: "其他显示器上的“开始”按钮", cs: "Tlačítko Start na ostatních monitorech", es: "Botón Inicio en los demás monitores", de: "Start-Schaltfläche auf den anderen Monitoren", fr: "Bouton Démarrer sur les autres écrans", tr: "Diğer ekranlarda Başlat düğmesi", tw: "其他顯示器上的「開始」按鈕", ko: "다른 모니터의 시작 단추", uk: "Кнопка «Пуск» на інших моніторах", ar: "زر ابدأ على الشاشات الأخرى", pl: "Przycisk Start na innych monitorach"), crate::opt(Opt::SecondNoStart) == 0, || {
                        flip(Opt::SecondNoStart);
                        second::invalidate();
                    }),
                    toggle(t!("Незапущенные закреплённые приложения на других мониторах", "Unopened pinned apps on other monitors", ja: "他のモニターの開いていないピン留めアプリ", pt: "Apps fixados não abertos nos outros monitores", zh: "其他显示器上未打开的固定应用", cs: "Neotevřené připnuté aplikace na ostatních monitorech", es: "Aplicaciones ancladas sin abrir en los demás monitores", de: "Nicht geöffnete angeheftete Apps auf den anderen Monitoren", fr: "Applications épinglées non ouvertes sur les autres écrans", tr: "Diğer ekranlarda açık olmayan sabitlenmiş uygulamalar", tw: "其他顯示器上未開啟的釘選應用程式", ko: "다른 모니터의 실행되지 않은 고정 앱", ar: "التطبيقات المثبّتة غير المفتوحة على الشاشات الأخرى", uk: "Незапущені закріплені програми на інших моніторах", pl: "Nieotwarte przypięte aplikacje na innych monitorach"), crate::opt(Opt::SecondNoPins) == 0, || {
                        flip(Opt::SecondNoPins);
                        second::invalidate();
                    }),
                    toggle(t!("Значки в трее и скрытые значки на других мониторах", "Tray icons and overflow on other monitors", ja: "他のモニターのトレイ アイコンとオーバーフロー", pt: "Ícones da bandeja e excedentes nos outros monitores", zh: "其他显示器上的托盘图标和溢出区", cs: "Ikony v oznamovací oblasti a přetečení na ostatních monitorech", es: "Iconos de la bandeja y desbordamiento en los demás monitores", de: "Infobereich-Symbole und Überlauf auf den anderen Monitoren", fr: "Icônes de la zone de notification et dépassement sur les autres écrans", tr: "Diğer ekranlarda tepsi simgeleri ve taşma alanı", tw: "其他顯示器上的系統匣圖示與溢位區", ko: "다른 모니터의 트레이 아이콘 및 오버플로", ar: "أيقونات علبة النظام والفائض على الشاشات الأخرى", uk: "Значки в треї та приховані значки на інших моніторах", pl: "Ikony zasobnika i ukryte ikony na innych monitorach"), crate::opt(Opt::SecondNoTray) == 0, || {
                        flip(Opt::SecondNoTray);
                        second::invalidate();
                    }),
                    toggle(t!("Часы на других мониторах", "Clock on other monitors", ja: "他のモニターの時計", pt: "Relógio nos outros monitores", zh: "其他显示器上的时钟", cs: "Hodiny na ostatních monitorech", es: "Reloj en los demás monitores", de: "Uhr auf den anderen Monitoren", fr: "Horloge sur les autres écrans", tr: "Diğer ekranlarda saat", tw: "其他顯示器上的時鐘", ko: "다른 모니터의 시계", uk: "Годинник на інших моніторах", ar: "الساعة على الشاشات الأخرى", pl: "Zegar na innych monitorach"), crate::opt(Opt::SecondNoClock) == 0, || {
                        flip(Opt::SecondNoClock);
                        second::invalidate();
                    }),
                ]);
            }
            v.extend([
            toggle(t!("Alt+Tab показывает окна только своего монитора", "Alt+Tab shows only the windows of its monitor", ja: "Alt+Tab はそのモニターのウィンドウだけを表示", pt: "Alt+Tab mostra só as janelas do próprio monitor", zh: "Alt+Tab 只显示本显示器上的窗口", es: "Alt+Tab muestra solo las ventanas de su monitor", de: "Alt+Tab zeigt nur die Fenster des eigenen Monitors", fr: "Alt+Tab affiche uniquement les fenêtres de l’écran concerné", tr: "Alt+Tab yalnızca bulunduğu ekranın pencerelerini gösterir", tw: "Alt+Tab 僅顯示目前顯示器的視窗", ko: "Alt+Tab에 현재 모니터의 창만 표시", ar: "يعرض Alt+Tab نوافذ شاشته فقط", uk: "Alt+Tab показує вікна лише свого монітора", pl: "Alt+Tab pokazuje tylko okna swojego monitora"), st::alttab_per_monitor(), || st::set_alttab_per_monitor(!st::alttab_per_monitor())),
            toggle(t!("Клик по кнопке с несколькими окнами показывает превью", "Clicking a button with several windows shows previews", ja: "複数ウィンドウのボタンをクリックするとプレビュー", pt: "Clicar num botão com várias janelas mostra miniaturas", zh: "点击多窗口按钮时显示预览", es: "Hacer clic en un botón con varias ventanas muestra vistas previas", de: "Ein Klick auf eine Schaltfläche mit mehreren Fenstern zeigt Vorschauen", fr: "Cliquer sur un bouton associé à plusieurs fenêtres affiche leurs aperçus", tr: "Birden çok penceresi olan düğmeye tıklayınca önizlemeleri göster", tw: "按一下包含多個視窗的按鈕時顯示預覽", ko: "여러 창이 있는 단추를 클릭하면 미리 보기 표시", ar: "النقر على زر بعدة نوافذ يعرض معاينات", uk: "Клацання по кнопці з кількома вікнами показує мініатюри", pl: "Kliknięcie przycisku z kilkoma oknami pokazuje podglądy"), crate::opt(Opt::MenuClick) == 0, || flip(Opt::MenuClick)).hint(if crate::opt(Opt::GroupClick) != 0 { t!("только в обычном режиме", "Default mode only", ja: "既定モードのみ", pt: "apenas no modo Padrão", zh: "仅默认模式生效", es: "solo en modo Por defecto", de: "nur im Standardmodus", fr: "mode Par défaut uniquement", tr: "yalnızca Varsayılan modda", tw: "僅預設模式生效", ko: "기본값 모드에서만", ar: "الوضع الافتراضي فقط", uk: "лише в типовому режимі", pl: "Tylko w trybie domyślnym") } else { "" }),
            choice(t!("Клик по группе окон", "Grouped icon click", ja: "グループアイコンのクリック", pt: "Clique em ícone agrupado", zh: "点击分组图标", es: "Clic en icono agrupado", de: "Klick auf Gruppensymbol", fr: "Clic sur icône groupée", tr: "Gruplanmış simge tıklaması", tw: "點擊群組圖示", ko: "그룹 아이콘 클릭", uk: "Клацання по групі вікон", ar: "النقر على الأيقونة المجمّعة", pl: "Kliknięcie zgrupowanej ikony"), &group_clicks, crate::opt(Opt::GroupClick), |v| crate::set_opt(Opt::GroupClick, v)),
            choice(t!("Средний клик по кнопке", "Middle click on a button", ja: "ボタンの中クリック", pt: "Clique do meio num botão", zh: "鼠标中键点击按钮", es: "Clic central en un botón", de: "Mittelklick auf eine Schaltfläche", fr: "Clic du milieu sur un bouton", tr: "Düğmeye orta tıklama", tw: "在按鈕上按中鍵", ko: "단추에서 마우스 가운데 클릭", uk: "Середній клік по кнопці", ar: "النقر الأوسط على زر", pl: "Środkowy przycisk na ikonie"), &[(0u32, t!("Закрыть окно", "Close window", ja: "ウィンドウを閉じる", pt: "Fechar janela", zh: "关闭窗口", es: "Cerrar ventana", de: "Fenster schließen", fr: "Fermer la fenêtre", tr: "Pencereyi kapat", tw: "關閉視窗", ko: "창 닫기", ar: "إغلاق النافذة", uk: "Закрити вікно", pl: "Zamknij okno").to_string()), (1, t!("Новое окно приложения", "Open new instance", ja: "アプリの新しいウィンドウを開く", pt: "Abrir nova instância", zh: "打开新实例", es: "Abrir nueva instancia", de: "Neue Instanz öffnen", fr: "Ouvrir une nouvelle instance", tr: "Yeni örnek aç", tw: "開啟新應用程式視窗", ko: "새 인스턴스 열기", ar: "فتح نسخة جديدة", uk: "Нове вікно програми", pl: "Otwórz nowe okno aplikacji").to_string())], crate::opt(Opt::MidNew), |v| crate::set_opt(Opt::MidNew, v)),
            choice(t!("Отмена перетаскивания", "Cancel a drag", ja: "ドラッグの取り消し", pt: "Cancelar um arrasto", zh: "取消拖拽", es: "Cancelar un arrastre", fr: "Annuler un glissement", tr: "Sürüklemeyi iptal et", tw: "取消拖曳", ko: "드래그 취소", de: "Ziehen abbrechen", uk: "Скасування перетягування", ar: "إلغاء السحب", pl: "Anulowanie przeciągania"), &[
                (0, t!("Правой кнопкой", "Right button", ja: "右ボタン", pt: "Botão direito", zh: "右键", es: "Botón derecho", fr: "Bouton droit", tr: "Sağ tuş", tw: "滑鼠右鍵", ko: "오른쪽 버튼", de: "Rechte Maustaste", ar: "الزر الأيمن", uk: "Правою кнопкою", pl: "Prawy przycisk").to_string()),
                (1, t!("Средней кнопкой", "Middle button", ja: "中ボタン", pt: "Botão do meio", zh: "中键", es: "Botón central", fr: "Bouton du milieu", tr: "Orta tuş", tw: "滑鼠中鍵", ko: "가운데 버튼", de: "Mittlere Maustaste", ar: "الزر الأوسط", uk: "Середньою кнопкою", pl: "Środkowy przycisk").to_string()),
                (2, t!("Выключено", "Off", ja: "オフ", pt: "Desligado", zh: "关", es: "Apagado", fr: "Désactivé", tr: "Kapalı", tw: "關閉", ko: "끄기", de: "Aus", ar: "إيقاف", uk: "Вимкнено", pl: "Wył.").to_string()),
            ], crate::opt(Opt::DragCancel), |v| crate::set_opt(Opt::DragCancel, v)).hint(t!("когда перетаскивание висит над панелью", "while something is dragged over the bar", ja: "バーの上に何かをドラッグしている間", pt: "enquanto algo é arrastado sobre a barra", zh: "当有东西拖到任务栏上时", de: "wenn etwas über die Leiste gezogen wird", tr: "bir şey çubuğun üzerine sürüklenirken", tw: "有東西拖放到工具列上方時", ko: "항목이 작업 표시줄 위로 드래그되는 동안", ar: "أثناء سحب شيء فوق الشريط", uk: "коли щось перетягується над панеллю", pl: "gdy coś jest przeciągane nad paskiem")),
            toggle(t!("«Завершить процесс» в меню значка", "End process in the app menu", ja: "アプリのメニューに「プロセスを終了」", pt: "Finalizar processo no menu do app", zh: "应用菜单中显示“结束进程”", es: "Finalizar proceso en el menú de la app", fr: "Terminer le processus dans le menu de l’application", ko: "앱 메뉴에 '프로세스 종료' 표시", tw: "在應用程式功能表中顯示「結束處理程序」", uk: "«Завершити процес» у меню значка", ar: "إنهاء العملية في قائمة التطبيق", pl: "Zakończ proces w menu aplikacji"), crate::opt(Opt::NoKill) == 0, || flip(Opt::NoKill)),
            toggle(t!("Крупные карточки Alt+Tab", "Large Alt+Tab cards", ja: "Alt+Tab のカードを大きく", pt: "Cartões grandes no Alt+Tab", zh: "Alt+Tab 大卡片", es: "Tarjetas de Alt+Tab grandes", de: "Große Alt+Tab-Karten", fr: "Grandes vignettes Alt+Tab", tr: "Büyük Alt+Tab kartları", tw: "大型 Alt+Tab 卡片", ko: "Alt+Tab 미리 보기 크게 표시", ar: "بطاقات Alt+Tab كبيرة", uk: "Великі картки Alt+Tab", pl: "Duże karty Alt+Tab"), crate::opt(Opt::BigAltTab) != 0, || flip(Opt::BigAltTab)),
            toggle(t!("Alt+Tab: выбор окна мышью при наведении", "Alt+Tab: hovering picks a window", ja: "Alt+Tab: ポインターを重ねて選択", pt: "Alt+Tab: passar o mouse seleciona", zh: "Alt+Tab：鼠标悬停即选中", es: "Alt+Tab: pasar el ratón elige una ventana", de: "Alt+Tab: Zeigen wählt ein Fenster aus", fr: "Alt+Tab : survolez pour sélectionner une fenêtre", tr: "Alt+Tab: üzerine gelince pencereyi seç", tw: "Alt+Tab：滑鼠懸停即選取視窗", ko: "Alt+Tab에서 마우스를 올려 창 선택", ar: "Alt+Tab: التمرير يختار نافذة", uk: "Alt+Tab: вибір вікна наведенням миші", pl: "Alt+Tab: najechanie wybiera okno"), crate::opt(Opt::NoAltHover) == 0, || flip(Opt::NoAltHover)),
            head(t!("Уведомления", "Notifications", ja: "通知", pt: "Notificações", zh: "通知", es: "Notificaciones", de: "Benachrichtigungen", tr: "Bildirimler", tw: "通知", ko: "알림", ar: "الإشعارات", uk: "Сповіщення", pl: "Powiadomienia")),
            toggle(t!("Всплывают у часов (без Проводника)", "Pop up by the clock (without Explorer)", ja: "時計のそばに表示 (エクスプローラーなし)", pt: "Aparecem perto do relógio (sem o Explorer)", zh: "在时钟旁弹出（无资源管理器时）", es: "Aparecen junto al reloj (sin el Explorador)", de: "Erscheinen an der Uhr (ohne Explorer)", fr: "Afficher près de l’horloge (sans l’Explorateur)", tr: "Saatin yanında bildirim aç (Explorer olmadan)", tw: "在時鐘旁彈出（無檔案總管時）", ko: "Explorer 없이 시계 옆에 알림 표시", ar: "يظهر بجانب الساعة (دون Explorer)", uk: "Спливають біля годинника (без Провідника)", pl: "Dymki przy zegarze (bez Eksploratora)"), crate::opt(Opt::NoToasts) == 0, || flip(Opt::NoToasts)),
            ]);
            v
        }
        5 => {
            let shapes = [(0u32, t!("Остров (парит)", "Island (floating)", ja: "アイランド (浮遊)", pt: "Ilha (flutuante)", zh: "岛（悬浮）", tw: "動態島（懸浮）", ar: "جزيرة (عائمة)", uk: "Острів (ширяє)", pl: "Wyspa (pływająca)").to_string()), (1, t!("Вырез (у края)", "Notch (on the edge)", ja: "ノッチ (端に接する)", pt: "Entalhe (na borda)", zh: "刘海（贴边）", tw: "瀏海（貼齊邊緣）", ar: "نتوء (على الحافة)", uk: "Виріз (біля краю)", pl: "Wcięcie (przy krawędzi)").to_string())];
            let rests = [(0u32, t!("Тонкая черта", "A tiny line", tw: "細線", ar: "خط صغير جدًا", uk: "Тонка риска", pl: "Cienka kreska").to_string()), (1, t!("Ничего", "Nothing", tw: "無", ar: "لا شيء", uk: "Нічого", pl: "Nic").to_string()), (2, t!("Часы", "The clock", tw: "時鐘", ar: "الساعة", uk: "Годинник", pl: "Zegar").to_string())];
            let speeds = [(0u32, t!("Обычная", "Normal", ja: "標準", pt: "Normal", zh: "正常", cs: "Normální", es: "Normal", de: "Normal", fr: "Normale", tr: "Normal", tw: "正常", ko: "보통", ar: "عادي", uk: "Звичайна").to_string()), (1, t!("Быстрая", "Fast", ja: "速い", pt: "Rápida", zh: "快", cs: "Rychlá", es: "Rápida", de: "Schnell", fr: "Rapide", tr: "Hızlı", tw: "快", ko: "빠르게", ar: "سريع", uk: "Швидка", pl: "Szybka").to_string()), (2, t!("Медленная", "Slow", ja: "遅い", pt: "Lenta", zh: "慢", cs: "Pomalá", es: "Lenta", de: "Langsam", fr: "Lente", tr: "Yavaş", tw: "慢", ko: "느리게", ar: "بطيء", uk: "Повільна", pl: "Wolna").to_string())];
            let delays = [(0u32, t!("Обычная", "Normal", ja: "標準", pt: "Normal", zh: "正常", cs: "Normální", es: "Normal", de: "Normal", fr: "Normal", tr: "Normal", tw: "正常", ko: "보통", ar: "عادي", uk: "Звичайна").to_string()), (1, t!("Короткая", "Short", ja: "短い", pt: "Curto", zh: "短", cs: "Krátká", es: "Corto", de: "Kurz", fr: "Court", tr: "Kısa", tw: "短", ko: "짧게", ar: "قصير", uk: "Коротка", pl: "Krótkie").to_string()), (2, t!("Длинная", "Long", ja: "長い", pt: "Longo", zh: "长", cs: "Dlouhá", es: "Largo", de: "Lang", fr: "Long", tr: "Uzun", tw: "長", ko: "길게", ar: "طويل", uk: "Довга", pl: "Długie").to_string())];
            vec![
                head(t!("Остров", "Island", ja: "アイランド", pt: "Ilha", zh: "岛", tw: "動態島", ar: "الجزيرة", uk: "Острів", pl: "Wyspa")),
                toggle(t!("Показывать вверху экрана", "Show at the top of the screen", ja: "画面上部に表示", pt: "Mostrar no topo da tela", zh: "在屏幕顶部显示", tw: "顯示於螢幕頂端", ar: "إظهار أعلى الشاشة", uk: "Показувати вгорі екрана", pl: "Pokazuj u góry ekranu"), crate::opt(Opt::Island) != 0, || {
                    flip(Opt::Island);
                    island::update();
                }),
                choice(t!("Форма", "Shape", ja: "形", pt: "Forma", zh: "形状", tw: "形狀", ar: "الشكل", uk: "Форма", pl: "Kształt"), &shapes, crate::opt(Opt::IslandNotch), |v| {
                    crate::set_opt(Opt::IslandNotch, v);
                    island::update();
                }),
                choice(t!("В покое", "At rest", tw: "閒置時"), &rests, crate::opt(Opt::IslandRest), |v| {
                    crate::set_opt(Opt::IslandRest, v);
                    island::update();
                }),
                toggle(t!("Показывать на миг: громкость, яркость, Caps Lock, Num Lock, устройство звука, зарядку, новую песню", "Show for a moment: volume, brightness, Caps Lock, Num Lock, sound output, charger, new track", zh: "短暂显示音量、亮度、大写锁定、数字锁定、音频输出、充电和新曲目", tw: "短暫顯示：音量、亮度、Caps Lock、Num Lock、音效輸出、充電狀態、新曲目"), crate::opt(Opt::IslandQuiet) == 0, || {
                    flip(Opt::IslandQuiet);
                    island::update();
                }),
                toggle(t!("Показывать процессор, память и сеть", "Show the processor, memory and network", ja: "プロセッサ、メモリ、ネットワークを表示", pt: "Mostrar o processador, a memória e a rede", zh: "显示处理器、内存和网络", cs: "Zobrazit procesor, paměť a síť", es: "Mostrar el procesador, la memoria y la red", de: "Prozessor, Arbeitsspeicher und Netzwerk anzeigen", fr: "Afficher le processeur, la mémoire et le réseau", tr: "İşlemciyi, belleği ve ağı göster", tw: "顯示處理器、記憶體和網路", ko: "프로세서, 메모리, 네트워크 표시", ar: "إظهار المعالج والذاكرة والشبكة", uk: "Показувати процесор, пам'ять і мережу", pl: "Pokazuj procesor, pamięć i sieć"), crate::opt(Opt::IslandStats) != 0, || {
                    flip(Opt::IslandStats);
                    island::update();
                }),
                choice(t!("Скорость анимации", "Animation speed", ja: "アニメーションの速度", pt: "Velocidade da animação", zh: "动画速度", cs: "Rychlost animace", es: "Velocidad de la animación", de: "Animationsgeschwindigkeit", fr: "Vitesse d’animation", tr: "Animasyon hızı", tw: "動畫速度", ko: "애니메이션 속도", ar: "سرعة الرسوم المتحركة", uk: "Швидкість анімації", pl: "Szybkość animacji"), &speeds, crate::opt(Opt::IslandSpeed), |v| crate::set_opt(Opt::IslandSpeed, v)),
                choice(t!("Задержка перед раскрытием", "Delay before it opens", ja: "開くまでの待ち時間", pt: "Atraso antes de abrir", zh: "展开前的延迟", cs: "Prodleva před otevřením", es: "Retraso antes de abrirse", de: "Verzögerung vor dem Öffnen", fr: "Délai avant l’ouverture", tr: "Açılmadan önceki gecikme", tw: "展開前的延遲", ko: "열리기 전 지연 시간", ar: "التأخير قبل فتحه", uk: "Затримка перед розкриттям", pl: "Opóźnienie przed otwarciem"), &delays, crate::opt(Opt::IslandDelay), |v| crate::set_opt(Opt::IslandDelay, v)),
                toggle(t!("Показывать и над полноэкранными приложениями", "Show over full-screen apps too", ja: "全画面アプリの上にも表示", pt: "Mostrar também sobre aplicativos em tela cheia", zh: "在全屏应用上也显示", cs: "Zobrazit i nad aplikacemi na celé obrazovce", es: "Mostrar también sobre aplicaciones a pantalla completa", de: "Auch über Vollbild-Apps anzeigen", fr: "Afficher aussi par-dessus les applications en plein écran", tr: "Tam ekran uygulamaların üzerinde de göster", tw: "在全螢幕應用程式上也顯示", ko: "전체 화면 앱 위에도 표시", ar: "الإظهار فوق تطبيقات ملء الشاشة أيضًا", uk: "Показувати й над повноекранними програмами", pl: "Pokazuj także nad aplikacjami pełnoekranowymi"), crate::opt(Opt::IslandFullscreen) != 0, || {
                    flip(Opt::IslandFullscreen);
                    island::update();
                }),
                Row::new(t!("Задержите указатель у верхнего края экрана, чтобы раскрыть; клик удерживает его на десять секунд, правый клик закрывает", "Rest the pointer on the top edge of the screen to open it; a click keeps it open for ten seconds, a right click closes it", tw: "將游標停在螢幕頂端邊緣即可展開；按一下可維持展開十秒，按右鍵可關閉", ar: "أبقِ المؤشر على الحافة العليا للشاشة لفتحها؛ النقر يبقيها مفتوحة عشر ثوانٍ، والنقر الأيمن يغلقها", uk: "Затримайте вказівник біля верхнього краю екрана, щоб розкрити; клацання утримує панель на десять секунд, праве клацання закриває її", pl: "Zatrzymaj wskaźnik na górnej krawędzi ekranu, aby otworzyć; kliknięcie utrzymuje otwarcie przez dziesięć sekund, prawy przycisk zamyka"), Kind::Note, |_| {}),
            ]
        }
        6 => shot_rows(),
        7 => {
            use i18n::Lang::*;
            let mut v = vec![head(t!(
                "Язык интерфейса", "Interface language",
                ja: "表示言語", pt: "Idioma da interface", zh: "界面语言", cs: "Jazyk rozhraní",
                es: "Idioma de la interfaz", de: "Sprache der Oberfläche", fr: "Langue de l’interface",
                tr: "Arayüz dili", tw: "介面語言", ko: "인터페이스 언어", ar: "لغة الواجهة", uk: "Мова інтерфейсу", pl: "Język interfejsu",
            ))];
            v.extend([En, Ru, Ja, Pt, Zh, Cs, Es, De, Fr, Tr, ZhTw, Ko].into_iter().map(|l| {
                radio(l.name(), l == lang!(), move || {
                    if !i18n::set_lang(l) {
                        let message = t!(
                            "Не удалось сохранить язык интерфейса.", "Could not save the interface language.",
                            ja: "表示言語を保存できませんでした。", pt: "Não foi possível salvar o idioma da interface.",
                            zh: "无法保存界面语言。", cs: "Jazyk rozhraní se nepodařilo uložit.",
                            es: "No se pudo guardar el idioma de la interfaz.", de: "Die Oberflächensprache konnte nicht gespeichert werden.",
                            fr: "Impossible d’enregistrer la langue de l’interface.", tr: "Arayüz dili kaydedilemedi.",
                            tw: "無法儲存介面語言。", ko: "인터페이스 언어를 저장하지 못했습니다.",
                        );
                        MessageBoxW(WIN.get(), wide(message).as_ptr(), wide("ElevenRust").as_ptr(), MB_OK | MB_ICONWARNING);
                    }
                    InvalidateRect(BAR.load(Relaxed) as HWND, null(), 0);
                })
            }));
            v
        }
        9 => {
            let op = i18n::style::bar_opacity();
            let entries = crate::barmenu::order();
            // the menu's own picture, edited where it stands: the chips sit on the rows of the menu itself
            let mut v = vec![head(t!("Меню при правом клике", "The menu as a right click shows it", ja: "右クリックで表示されるメニュー", pt: "O menu como um clique direito o mostra", zh: "右键看到的菜单", es: "El menú tal como lo muestra un clic derecho", de: "Das Menü, wie ein Rechtsklick es zeigt", fr: "Le menu tel qu'un clic droit l'affiche", tr: "Sağ tıklamanın gösterdiği menü", tw: "右鍵顯示的選單", ko: "오른쪽 클릭으로 보이는 메뉴", ar: "القائمة كما يعرضها النقر الأيمن", uk: "Меню під час правого клацання", pl: "Menu takie, jakie pokazuje prawy przycisk")).hint(t!("✕ — убрать · ↑↓ — передвинуть · ─ — разделитель над строкой", "✕ — remove · ↑↓ — move · ─ — a divider over the row", ja: "✕ — 削除 · ↑↓ — 移動 · ─ — 行の上に区切り線", pt: "✕ — tira · ↑↓ — move · ─ — um separador sobre a linha", zh: "✕ — 移除 · ↑↓ — 移动 · ─ — 在该行上方加分隔线", es: "✕ — quita · ↑↓ — mueve · ─ — un separador sobre la fila", de: "✕ — entfernen · ↑↓ — verschieben · ─ — Trennlinie über der Zeile", fr: "✕ — retire · ↑↓ — déplace · ─ — un séparateur au-dessus de la ligne", tr: "✕ — kaldır · ↑↓ — taşı · ─ — satırın üstüne ayraç", tw: "✕ — 移除 · ↑↓ — 移動 · ─ — 在該列上方加分隔線", ko: "✕ — 제거 · ↑↓ — 이동 · ─ — 행 위에 구분선", ar: "✕ — إزالة · ↑↓ — نقل · ─ — فاصل فوق الصف", uk: "✕ — прибрати · ↑↓ — пересунути · ─ — роздільник над рядком", pl: "✕ — usuń · ↑↓ — przenieś · ─ — separator nad wierszem"))];
            v.push(Row::new(String::new(), Kind::MenuList, move |code| {
                // a chip of the picture: its row and its action packed together (the row × 4 + the action)
                let (e, a) = (code / 4, code % 4);
                let preview = crate::barmenu::shown(&crate::barmenu::order(), |_| true);
                let Some(&(item, _)) = preview.get(e) else { return };
                let mut entries = crate::barmenu::order();
                match a {
                    0 => entries.retain(|en| !matches!(en, crate::barmenu::Entry::Item(x) if *x == item)),
                    1 => _ = crate::barmenu::shifted(&mut entries, item, true),
                    2 => _ = crate::barmenu::shifted(&mut entries, item, false),
                    _ => _ = crate::barmenu::divided(&mut entries, item),
                }
                crate::barmenu::save(&entries);
            }));
            let hidden: Vec<crate::barmenu::Item> = crate::barmenu::CATALOG.iter().copied().filter(|i| !entries.iter().any(|e| matches!(e, crate::barmenu::Entry::Item(x) if x == i))).collect();
            if !hidden.is_empty() {
                v.push(head(t!("Вне меню", "Not in the menu", ja: "メニューにない項目", pt: "Fora do menu", zh: "不在菜单中", es: "Fuera del menú", de: "Nicht im Menü", fr: "Hors du menu", tr: "Menüde yok", tw: "不在選單中", ko: "메뉴에 없음", ar: "ليس في القائمة", uk: "Поза меню", pl: "Poza menu")));
                for i in hidden {
                    v.push(Row::new(crate::fly::menus::bar_menu_label(i, op), Kind::Action, move |_| {
                        let mut entries = crate::barmenu::order();
                        entries.push(crate::barmenu::Entry::Item(i));
                        crate::barmenu::save(&entries);
                    }).hint(t!("Нажмите, чтобы вернуть", "Click to put it back", ja: "クリックで戻す", pt: "Clique para devolver", zh: "点击以放回", es: "Haz clic para devolverlo", de: "Klicken, um es zurückzuholen", fr: "Cliquez pour le remettre", tr: "Geri almak için tıkla", tw: "點擊以放回", ko: "클릭하여 되돌리기", uk: "Натисніть, щоб повернути", ar: "انقر لإعادته", pl: "Kliknij, aby przywrócić")));
                }
            }
            if !crate::mac() {
                v.push(Row { confirm: true, ..Row::new(t!("Меню ElevenRust по умолчанию", "Default ElevenRust menu", ja: "ElevenRust の既定のメニュー", pt: "Menu padrão do ElevenRust", zh: "ElevenRust 默认菜单", tw: "ElevenRust 預設選單"), Kind::Action, |_| {
                    if let Err(e) = std::fs::remove_file(crate::barmenu::file()) && e.kind() != std::io::ErrorKind::NotFound {
                        MessageBoxW(null_mut(), wide(&e.to_string()).as_ptr(), wide(t!("Не удалось сбросить меню", "Could not reset the menu", ja: "メニューをリセットできません", pt: "Não foi possível restaurar o menu", zh: "无法重置菜单", tw: "無法重設選單")).as_ptr(), MB_OK | MB_ICONWARNING);
                    }
                }).hint(t!("Возвращает группы и отменяет свой порядок", "Restores groups and discards the custom order", ja: "既定のグループに戻し、並び順をリセット", pt: "Restaura os grupos e descarta a ordem personalizada", zh: "恢复分组并重置自定义顺序", tw: "還原群組並清除自訂順序")) });
            }
            v.push(Row::new(t!("Порядок как в Windows 10", "The order as in Windows 10", ja: "Windows 10 と同じ順序", pt: "A ordem como no Windows 10", zh: "与 Windows 10 相同的顺序", es: "El orden como en Windows 10", de: "Die Reihenfolge wie in Windows 10", fr: "L'ordre comme dans Windows 10", tr: "Windows 10'daki gibi sıra", tw: "與 Windows 10 相同的順序", ko: "Windows 10과 같은 순서", ar: "الترتيب كما في Windows 10", uk: "Порядок як у Windows 10", pl: "Kolejność jak w Windows 10"), Kind::Action, |_| {
                crate::barmenu::save(&crate::barmenu::default_order());
            }));
            v.push(toggle(t!("Сочетания клавиш в меню", "Keyboard shortcuts in the menu", ja: "メニューのショートカット キー", pt: "Atalhos de teclado no menu", zh: "菜单中的快捷键", es: "Atajos de teclado en el menú", de: "Tastenkürzel im Menü", fr: "Raccourcis clavier dans le menu", tr: "Menüde kısayol tuşları", tw: "選單中的鍵盤快速鍵", ko: "메뉴의 키보드 단축키", ar: "اختصارات لوحة المفاتيح في القائمة", uk: "Сполучення клавіш у меню", pl: "Skróty klawiszowe w menu"), crate::opt(Opt::NoMenuHints) == 0, || flip(Opt::NoMenuHints)).hint(t!("Win+D у «Показать рабочий стол» и другие", "Win+D by 'Show the desktop' and the others", ja: "「デスクトップの表示」の Win+D など", pt: "Win+D em 'Mostrar a área de trabalho' e outros", zh: "“显示桌面”旁的 Win+D 等", es: "Win+D en 'Mostrar el escritorio' y otros", de: "Win+D bei „Desktop anzeigen“ und andere", fr: "Win+D à côté de « Afficher le Bureau », entre autres", tr: "'Masaüstünü göster' yanındaki Win+D ve diğerleri", tw: "「顯示桌面」旁的 Win+D 等", ko: "'바탕 화면 보이기'의 Win+D 등", ar: "Win+D بواسطة 'إظهار سطح المكتب' والبقية", uk: "Win+D біля «Показати робочий стіл» та інші", pl: "Win+D przy „Pokaż pulpit” i inne")));
            v
        }
        _ => vec![
            head(t!("По умолчанию", "Defaults", ja: "既定値", pt: "Padrões", zh: "默认值", es: "Valores predeterminados", de: "Standardwerte", fr: "Valeurs par défaut", tr: "Varsayılanlar", tw: "預設值", ko: "기본값", ar: "الافتراضيات", uk: "За замовчуванням", pl: "Domyślne")),
            Row {
                confirm: true,
                ..Row::new(t!("Сбросить всё по умолчанию", "Reset everything to defaults", ja: "すべて初期設定に戻す", pt: "Restaurar tudo ao padrão", zh: "将所有设置恢复默认", es: "Restablecer todo a los valores predeterminados", de: "Alles auf Standard zurücksetzen", fr: "Tout réinitialiser aux valeurs par défaut", tr: "Her şeyi varsayılana sıfırla", tw: "將所有設定重設為預設值", ko: "모든 설정을 기본값으로 초기화", ar: "إعادة تعيين كل شيء إلى الإعدادات الافتراضية", uk: "Скинути все до типових", pl: "Przywróć wszystkie wartości domyślne"), Kind::Danger, |_| {
                    i18n::style::reset_all();
                    crate::OPTS.iter().for_each(|o| crate::set_opt(o.0, 0));
                    crate::barmon::set_chosen("");
                    crate::set_power_shown(true);
                    crate::set_stick(false);
                    _ = std::fs::remove_file(crate::barmenu::file()); // the menu's order and the lock go back to their own defaults too
                    _ = std::fs::remove_file(crate::arrange::lock_file());
                    crate::arrange::LOCK.store(0xFF, Relaxed);
                    second::set_enabled(true);
                    second::invalidate();
                    reset_shown();
                    crate::refresh_windows();
                    relook(true);
                })
            },
        ],
    };
    if bar_settings_locked() && s != 7 {
        v.insert(0, Row::new(t!("Настройки панели заблокированы политикой (NoSetTaskbar)", "Bar settings are locked by policy (NoSetTaskbar)", ja: "ポリシー (NoSetTaskbar) によりバー設定はロックされています", pt: "Configurações da barra bloqueadas pela política (NoSetTaskbar)", zh: "任务栏设置已被策略 (NoSetTaskbar) 锁定", tw: "工作列設定已由原則 (NoSetTaskbar) 鎖定", ar: "إعدادات الشريط مقفلة بموجب السياسة (NoSetTaskbar)", uk: "Налаштування панелі заблоковано політикою (NoSetTaskbar)", pl: "Ustawienia paska są zablokowane przez zasady (NoSetTaskbar)"), Kind::Note, |_| {}));
    }
    v
}

/// The Windows colour dialog, starting at `now`; None when cancelled.
pub(crate) unsafe fn ask_color(owner: HWND, now: u32) -> Option<u32> {
    use windows_sys::Win32::UI::Controls::Dialogs::{CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW, ChooseColorW};
    static CUST: std::sync::Mutex<[u32; 16]> = std::sync::Mutex::new([0xFFFFFF; 16]);
    // a copy: the dialog runs a message loop, and a second one opened from the bar meanwhile would wait on the lock forever
    let mut cust = *CUST.lock().unwrap();
    let mut cc: CHOOSECOLORW = zeroed();
    cc.lStructSize = size_of::<CHOOSECOLORW>() as u32;
    cc.hwndOwner = owner;
    cc.rgbResult = now;
    cc.lpCustColors = cust.as_mut_ptr();
    cc.Flags = CC_RGBINIT | CC_FULLOPEN;
    let ok = ChooseColorW(&mut cc) != 0;
    *CUST.lock().unwrap() = cust;
    ok.then_some(cc.rgbResult)
}

/// The next row the keyboard can stand on after `from`, downwards or upwards; stays put at the ends.
fn step(live: &[bool], from: Option<usize>, down: bool) -> Option<usize> {
    let mut i = from;
    loop {
        i = match (i, down) {
            (None, true) => Some(0),
            (None, false) => live.len().checked_sub(1),
            (Some(k), true) => (k + 1 < live.len()).then_some(k + 1),
            (Some(k), false) => k.checked_sub(1),
        };
        match i {
            None => return from.or_else(|| live.iter().position(|&l| l)),
            Some(k) if live[k] => return Some(k),
            _ => {}
        }
    }
}

/// Where each row starts, from the heights of the rows (logical px from the first row), with the end of the last one.
fn row_tops(heights: &[i32]) -> Vec<i32> {
    let mut v = Vec::with_capacity(heights.len() + 1);
    let mut y = 0;
    v.push(y);
    for h in heights {
        y += h;
        v.push(y);
    }
    v
}

/// How far rows `total` logical px tall can scroll in a content area `h` logical px high.
fn max_scroll(total: i32, h: i32) -> i32 {
    (TOP + total + 24 - h).max(0)
}

/// The scroll that shows the row from `top` to `bottom` (logical px from the first row) whole, moving as little as
/// possible from `now`.
fn keep_visible(now: i32, top: i32, bottom: i32, h: i32) -> i32 {
    now.min(top).max(TOP + bottom + 12 - h)
}

/// The height in logical px of `s` wrapped at `w` device px in the font selected into `dc`.
unsafe fn wrapped_h(dc: HDC, s: &str, w: i32) -> i32 {
    let ws = wide(s);
    let mut r = RECT { left: 0, top: 0, right: w.max(1), bottom: 0 };
    DrawTextW(dc, ws.as_ptr(), -1, &mut r, DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX | DT_LEFT);
    (r.bottom as f32 / SCALE.get()).ceil() as i32
}

pub(crate) unsafe fn bar_settings() {
    let w = WIN.get();
    if !w.is_null() && IsWindow(w) != 0 {
        if IsIconic(w) != 0 {
            ShowWindow(w, SW_RESTORE);
        }
        SetForegroundWindow(w);
        return;
    }
    fly::close(); // a flyout still open (the clock's, a menu) fades out
    let (hi, class) = (GetModuleHandleW(null()), wide(CLASS));
    let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi, hIcon: LoadIconW(hi, 1 as _), hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: class.as_ptr(), ..zeroed() };
    RegisterClassW(&wc); // 0 the second time: the class is there already
    // in the middle of the monitor the bar is on
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    GetMonitorInfoW(MonitorFromWindow(BAR.load(Relaxed) as HWND, MONITOR_DEFAULTTOPRIMARY), &mut mi);
    let a = mi.rcWork;
    let (ww, wh) = (sc(840).min(a.right - a.left), sc(600).min(a.bottom - a.top));
    SEC.set(0); FOCUS.set(None); IN_SIDE.set(true); SCROLL.set(0); ARMED.set(false); HOVER.set(None);
    let h = CreateWindowExW(0, class.as_ptr(), wide(title()).as_ptr(), WS_OVERLAPPEDWINDOW & !WS_MAXIMIZEBOX, a.left + (a.right - a.left - ww) / 2, a.top + (a.bottom - a.top - wh) / 2, ww, wh, null_mut(), null_mut(), hi, null());
    if h.is_null() {
        return;
    }
    WIN.set(h);
    frame(h);
    winrust_common::icons::apply(h, 1);
    ShowWindow(h, SW_SHOW);
    SetForegroundWindow(h);
    // This is the taskbar's message thread: don't leave the first frame (and its
    // click targets) queued behind unrelated shell work.
    UpdateWindow(h);
}

/// Title bar and border in the style's colours (Windows 11; older Windows keeps its own), as in rust-settings.
unsafe fn frame(h: HWND) {
    let p = pal();
    let set = |attr: u32, v: u32| windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(h, attr, &v as *const u32 as _, 4);
    set(20, !style().light() as u32); // dark caption buttons, except on the light styles
    set(35, mix(p.bg, p.text, 0.03)); // caption: one surface with the section list
    set(36, p.text);
    set(34, mix(p.bg, p.text, 0.1));
    set(33, if style().square() { 1 } else { 2 });
}

/// The content height in logical px.
unsafe fn content_h(h: HWND) -> i32 {
    let mut rc: RECT = zeroed();
    GetClientRect(h, &mut rc);
    (rc.bottom as f32 / SCALE.get()) as i32
}

unsafe fn goto(h: HWND, s: usize) {
    RESET_ARMED.set(false); // a reset that was asked for the last section stays behind
    if s != SEC.get() {
        SEC.set(s); FOCUS.set(None); SCROLL.set(0); ARMED.set(false);
    }
    if Q.with_borrow(|q| !q.is_empty()) {
        Q.with_borrow_mut(|q| q.clear()); // a section picked while the search is on: its own rows come back
        SEARCH_F.set(false);
        SCROLL.set(0);
    }
    InvalidateRect(h, null(), 0);
}

/// Runs row `i` (chip `opt` of a row of choices; a click beside the chips only puts the focus there) and shows the result.
unsafe fn activate(h: HWND, i: usize, opt: Option<usize>) {
    if bar_settings_locked() && SEC.get() != 7 {
        return; // the policy forbids changing bar settings
    }
    let Some(r) = current_rows().into_iter().nth(i).filter(Row::live) else { return };
    let armed = ARMED.replace(false);
    if r.confirm && !armed {
        ARMED.set(true);
    } else if opt.is_some() || !matches!(r.kind, Kind::Choice(..) | Kind::MenuList) {
        (r.act)(opt.unwrap_or(0));
    }
    if IsWindow(h) == 0 {
        return; // the action closed the window
    }
    SetWindowTextW(h, wide(title()).as_ptr()); // the language may have changed
    frame(h);
    InvalidateRect(h, null(), 0);
}

unsafe fn key(h: HWND, vk: u16) {
    let rs = current_rows();
    let live: Vec<bool> = rs.iter().map(Row::live).collect();
    let n = sections().len();
    FOCUS.set(FOCUS.get().filter(|&i| i < live.len())); // a deleted template took its row away
    KEYS.set(true);
    match vk {
        VK_ESCAPE => {
            if Q.with_borrow(|q| !q.is_empty()) {
                // the search goes first: Esc clears it, the next Esc closes the window
                Q.with_borrow_mut(|q| q.clear());
                SEARCH_F.set(false);
                SCROLL.set(0);
                FOCUS.set(None);
            } else {
                DestroyWindow(h);
                return;
            }
        }
        VK_TAB => IN_SIDE.set(!IN_SIDE.get()),
        VK_UP | VK_DOWN if IN_SIDE.get() => goto(h, if vk == VK_UP { SEC.get().saturating_sub(1) } else { (SEC.get() + 1).min(n - 1) }),
        VK_RIGHT | VK_RETURN if IN_SIDE.get() => IN_SIDE.set(false),
        VK_UP | VK_DOWN | VK_HOME | VK_END if !IN_SIDE.get() => {
            let to = match vk {
                VK_HOME => step(&live, None, true),
                VK_END => step(&live, None, false),
                _ => step(&live, FOCUS.get(), vk == VK_DOWN),
            };
            FOCUS.set(to);
        }
        VK_LEFT | VK_RIGHT if !IN_SIDE.get() => match FOCUS.get().and_then(|i| rs.get(i).map(|r| (i, &r.kind))) {
            Some((i, Kind::Choice(o, cur))) if cur.is_some() => {
                let c = cur.unwrap_or(0);
                let to = if vk == VK_LEFT { c.saturating_sub(1) } else { (c + 1).min(o.len() - 1) };
                if Some(to) != *cur {
                    activate(h, i, Some(to));
                }
            }
            _ if vk == VK_LEFT => IN_SIDE.set(true),
            _ => {}
        },
        VK_RETURN if !IN_SIDE.get() => {
            if let Some(i) = FOCUS.get() {
                activate(h, i, None);
            }
        }
        // Space switches too — unless it belongs to the search: typing there never runs a row
        VK_SPACE if !IN_SIDE.get() && !SEARCH_F.get() && Q.with_borrow(|q| q.is_empty()) => {
            if let Some(i) = FOCUS.get() {
                activate(h, i, None);
            }
        }
        _ => return,
    }
    if !IN_SIDE.get() {
        FOCUS.set(FOCUS.get().or_else(|| step(&live, None, true)));
        if let Some(i) = FOCUS.get() {
            // the rows as the last paint laid them out (a note may be taller than a row)
            let (t, b) = TOPS.with_borrow(|v| match (v.get(i), v.get(i + 1)) {
                (Some(&t), Some(&b)) => (t, b),
                _ => (ROW * i as i32, ROW * (i as i32 + 1)),
            });
            SCROLL.set(keep_visible(SCROLL.get(), t, b, content_h(h)));
        }
    }
    InvalidateRect(h, null(), 0);
}

unsafe fn hit(x: i32, y: i32) -> Option<Hit> {
    HITS.with_borrow(|v| pick(v, x, y))
}

// This particular window composes an opaque GDI back buffer, unlike translucent
// flyouts. Draw directly into it instead of binding and flushing a Direct2D DC
// render target separately for each label. Use the same selected font for both
// measuring and painting so sliders, keyboard focus and ellipses stay aligned.
unsafe fn text(dc: HDC, s: &str, mut r: RECT, color: u32, flags: u32) {
    if s.is_empty() || r.right <= r.left || r.bottom <= r.top { return }
    SetTextColor(dc, color);
    DrawTextW(dc, wide(s).as_ptr(), -1, &mut r, flags | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS);
}

unsafe fn text_size(dc: HDC, font: HFONT, s: &str) -> (i32, i32) {
    SelectObject(dc, font);
    if s.is_empty() { return (0, 0) }
    let mut r: RECT = zeroed();
    DrawTextW(dc, wide(s).as_ptr(), -1, &mut r, DT_SINGLELINE | DT_NOPREFIX | DT_CALCRECT);
    (r.right, r.bottom)
}

/// What is under (x, y). A chip lies inside its row's rectangle, and the row alone does nothing on a row of choices,
/// so a chip wins whatever order the rectangles were recorded in (#414, #420, #432).
fn pick(v: &[(RECT, Hit)], x: i32, y: i32) -> Option<Hit> {
    let inside = |r: &RECT| x >= r.left && x < r.right && y >= r.top && y < r.bottom;
    let mut under = v.iter().rev().filter(|(r, _)| inside(r)).map(|&(_, h)| h);
    let first = under.next()?;
    Some(if matches!(first, Hit::Chip(..)) { first } else { under.find(|h| matches!(h, Hit::Chip(..))).unwrap_or(first) })
}

unsafe fn paint(h: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let wdc = BeginPaint(h, &mut ps);
    let mut cr: RECT = zeroed();
    GetClientRect(h, &mut cr);
    let (cw, ch) = (cr.right, cr.bottom);
    let (dc, bmp) = (CreateCompatibleDC(wdc), CreateCompatibleBitmap(wdc, cw, ch));
    let old = SelectObject(dc, bmp);
    SetBkMode(dc, TRANSPARENT as i32);
    let p = pal();
    let (card, side, line) = (card(), mix(p.bg, p.text, 0.03), mix(p.bg, p.text, 0.1));
    let hover_c = mix(card, p.text, 0.06);
    let (face, gface) = (wide(ui_face()), wide(winrust_common::style::icon_face()));
    let font = |f: &[u16], px: i32, wt: i32| CreateFontW(-sc(px), 0, 0, 0, wt, 0, 0, 0, 1, 0, 0, 5, 0, f.as_ptr());
    let (f_body, f_title, f_small, f_head, f_glyph, f_menu) = (font(&face, 14, 400), font(&face, 24, 600), font(&face, 12, 400), font(&face, 13, 600), font(&gface, 15, 400), font(&face, 13, 400));
    let f_gs = font(&gface, 11, 400); // the menu rows' own glyph size (the flyout draws its × and chevrons at 11)
    let of = SelectObject(dc, f_body);
    let hov = HOVER.get();
    let keys = KEYS.get();
    let ring = |r: RECT, rad: i32| {
        fill(dc, r, p.accent, rad);
        fill(dc, RECT { left: r.left + sc(2), top: r.top + sc(2), right: r.right - sc(2), bottom: r.bottom - sc(2) }, card, rad - sc(4));
    };
    let mut hits = Vec::new();
    ANIM.set(false);
    fill(dc, cr, p.bg, 0);
    winrust_common::style::backdrop(dc, RECT { left: sc(SIDE_W), ..cr }, SCALE.get());
    fill(dc, RECT { right: sc(SIDE_W), ..cr }, side, 0);
    fill(dc, RECT { left: sc(SIDE_W), right: sc(SIDE_W) + 1, ..cr }, line, 0);

    // the section list
    let secs = sections();
    for (i, (glyph, name, _)) in secs.iter().enumerate() {
        let r = RECT { left: sc(10), top: sc(NAV_TOP + NAV_H * i as i32), right: sc(SIDE_W - 10), bottom: sc(NAV_TOP + NAV_H * (i as i32 + 1) - 2) };
        let sel = i == SEC.get();
        if sel || hov == Some(Hit::Side(i)) {
            fill(dc, r, if sel { line } else { mix(side, p.text, 0.05) }, rr(16));
        }
        if sel {
            fill(dc, RECT { left: r.left, top: r.top + sc(10), right: r.left + sc(3), bottom: r.bottom - sc(10) }, p.accent, sc(3));
        }
        if sel && keys && IN_SIDE.get() {
            fill(dc, RECT { top: r.bottom - sc(2), ..r }, p.accent, 0);
        }
        SelectObject(dc, f_glyph);
        text(dc, glyph, RECT { left: r.left + sc(12), right: r.left + sc(36), ..r }, if sel { p.accent } else { p.dim }, DT_CENTER);
        SelectObject(dc, f_body);
        // a name longer than its place slides inside it while it is the one on stage (or under the pointer):
        // out to the end of its room and back, clipped, so it never steps out of its area
        let tr = RECT { left: r.left + sc(46), ..r };
        let (tw, _) = text_size(dc, f_body, name);
        let name_c = if sel { p.text } else { mix(p.dim, p.text, 0.5) };
        if tw > tr.right - tr.left && (sel || hov == Some(Hit::Side(i))) {
            let off = slide_offset(tw - (tr.right - tr.left), SLIDE.get());
            ANIM.set(true);
            let csaved = SaveDC(dc);
            IntersectClipRect(dc, tr.left, tr.top, tr.right, tr.bottom);
            text(dc, name, RECT { left: tr.left - off, right: tr.left - off + tw + sc(2), ..tr }, name_c, DT_LEFT);
            RestoreDC(dc, csaved);
        } else {
            text(dc, name, tr, name_c, DT_LEFT);
        }
        hits.push((r, Hit::Side(i)));
    }

    // the settings search, at the foot of the section list: what is typed finds a setting in every section at once
    let q = Q.with_borrow(|q| q.clone());
    let sb = RECT { left: sc(10), top: ch - sc(46), right: sc(SIDE_W - 10), bottom: ch - sc(10) };
    fill(dc, sb, if SEARCH_F.get() { mix(side, p.text, 0.10) } else if hov == Some(Hit::Search) { mix(side, p.text, 0.06) } else { mix(side, p.text, 0.045) }, rr(18));
    SelectObject(dc, f_glyph);
    text(dc, "\u{E721}", RECT { left: sb.left + sc(8), right: sb.left + sc(34), ..sb }, if SEARCH_F.get() { p.accent } else { p.dim }, DT_CENTER);
    SelectObject(dc, f_body);
    let tx = RECT { left: sb.left + sc(40), right: sb.right - sc(10), ..sb };
    if q.is_empty() {
        text(dc, t!("Найти настройку", "Find a setting", ja: "設定を検索", pt: "Localizar uma configuração", zh: "查找设置", es: "Buscar una configuración", de: "Einstellung suchen", fr: "Rechercher un paramètre", tr: "Bir ayar bul", tw: "尋找設定", ko: "설정 검색", ar: "البحث عن إعداد", uk: "Знайти налаштування", pl: "Znajdź ustawienie"), tx, p.dim, DT_LEFT);
    } else {
        text(dc, &q, tx, p.text, DT_LEFT);
        if SEARCH_F.get() {
            let qw = text_size(dc, f_body, &q).0.min(tx.right - tx.left - sc(8));
            fill(dc, RECT { left: tx.left + qw + sc(1), top: tx.top + sc(7), right: tx.left + qw + sc(2), bottom: tx.bottom - sc(7) }, p.accent, 0);
        }
    }
    hits.push((sb, Hit::Search));

    // the chosen section (or, while the search has text, what it found)
    let (cl, crt) = (sc(SIDE_W + 28), cw - sc(28));
    let (name, sub) = if q.is_empty() {
        let (_, n, s) = secs[SEC.get().min(secs.len() - 1)];
        (n, s)
    } else {
        (t!("Найдено в настройках", "Search results", ja: "検索結果", pt: "Resultados da busca", zh: "搜索结果", es: "Resultados de la búsqueda", de: "Suchergebnisse", fr: "Résultats de la recherche", tr: "Arama sonuçları", tw: "搜尋結果", ko: "검색 결과", ar: "نتائج البحث", uk: "Знайдено в налаштуваннях", pl: "Wyniki wyszukiwania"), t!("Клик по строке открывает настройку в её разделе", "A click opens the setting in its section", ja: "クリックでその設定のセクションを開きます", pt: "Um clique abre a configuração em sua seção", zh: "点击后在对应分区中打开该设置", es: "Un clic abre la configuración en su sección", de: "Ein Klick öffnet die Einstellung in ihrem Bereich", fr: "Un clic ouvre le réglage dans sa section", tr: "Tıklama, ayarı kendi bölümünde açar", tw: "點擊後在其分類中開啟該設定", ko: "클릭하면 해당 설정의 섹션에서 엽니다", ar: "النقر يفتح الإعداد في قسمه", uk: "Клацання по рядку відкриває налаштування в його розділі", pl: "Kliknięcie otwiera ustawienie w jego sekcji"))
    };
    let can_reset = q.is_empty() && SEC.get() != 0;
    let reset_w = if can_reset { sc(104) } else { 0 };
    SelectObject(dc, f_title);
    text(dc, name, RECT { left: cl, top: sc(14), right: crt - reset_w, bottom: sc(48) }, p.text, DT_LEFT);
    SelectObject(dc, f_small);
    text(dc, sub, RECT { left: cl, top: sc(46), right: crt, bottom: sc(66) }, p.dim, DT_LEFT);
    // the section's reset, at the top right corner: the first click asks (the pill turns red), the second puts
    // every setting of the section back to how a fresh install shows them. The search's list has no section.
    if can_reset {
        let armed = RESET_ARMED.get();
        let reset_rc = RECT { left: crt - sc(96), top: sc(15), right: crt, bottom: sc(45) };
        let pill_c = if armed { mix(card, i18n::style::BAD, 0.18) } else if hov == Some(Hit::Reset) { mix(card, p.text, 0.09) } else { mix(side, p.text, 0.03) };
        fill(dc, reset_rc, pill_c, rr(15));
        SelectObject(dc, f_glyph);
        text(dc, "\u{E777}", RECT { left: reset_rc.left + sc(6), right: reset_rc.left + sc(30), ..reset_rc }, if armed { i18n::style::BAD } else { p.dim }, DT_CENTER);
        SelectObject(dc, f_small);
        text(dc, t!("Сброс", "Reset", ja: "リセット", pt: "Restaurar", zh: "重置", es: "Restablecer", de: "Zurücksetzen", fr: "Réinitialiser", tr: "Sıfırla", tw: "重設", ko: "초기화", uk: "Скидання", ar: "إعادة تعيين", pl: "Resetuj"), RECT { left: reset_rc.left + sc(30), right: reset_rc.right - sc(10), ..reset_rc }, if armed { i18n::style::BAD } else { mix(p.dim, p.text, 0.4) }, DT_LEFT);
        hits.push((reset_rc, Hit::Reset));
    }
    let rs = current_rows();
    // a note wraps to the width of the content and its row grows to fit; every other row is ROW high
    SelectObject(dc, f_small);
    let note = |rc: RECT| RECT { left: cl + sc(4), top: rc.top + sc(10), right: crt - sc(4), bottom: rc.bottom };
    let heights: Vec<i32> = rs.iter().map(|r| match r.kind {
        Kind::Note => ROW.max(wrapped_h(dc, &r.label, crt - cl - sc(8)) + 20),
        Kind::MenuList => menu_preview_h(),
        _ => ROW,
    }).collect();
    let tops = row_tops(&heights);
    let scroll = SCROLL.get().min(max_scroll(tops[rs.len()], (ch as f32 / SCALE.get()) as i32));
    SCROLL.set(scroll);
    let saved = SaveDC(dc);
    IntersectClipRect(dc, sc(SIDE_W) + 1, sc(TOP - 8), cw, ch);
    let y_of = |i: usize| sc(TOP + tops[i] - scroll);
    // one card behind each run of rows between captions
    let mut i = 0;
    while i < rs.len() {
        if !rs[i].live() {
            i += 1;
            continue;
        }
        let s = i;
        while i < rs.len() && rs[i].live() {
            i += 1;
        }
        fill(dc, RECT { left: cl, top: y_of(s), right: crt, bottom: y_of(i) }, card, rr(16));
    }
    for (i, r) in rs.iter().enumerate() {
        let rc = RECT { left: cl, top: y_of(i), right: crt, bottom: y_of(i + 1) };
        if rc.bottom < 0 || rc.top > ch {
            continue;
        }
        if let Kind::Head = r.kind {
            SelectObject(dc, f_head);
            text(dc, &r.label, RECT { left: cl + sc(4), top: rc.bottom - sc(30), right: crt, bottom: rc.bottom - sc(6) }, p.dim, DT_LEFT);
            continue;
        }
        if let Kind::Note = r.kind {
            SelectObject(dc, f_small);
            SetTextColor(dc, p.dim);
            let ws = wide(&r.label);
            let mut nr = note(rc);
            DrawTextW(dc, ws.as_ptr(), -1, &mut nr, DT_WORDBREAK | DT_NOPREFIX | DT_LEFT);
            continue;
        }
        if let Kind::MenuList = r.kind {
            paint_menu_list(dc, rc, cl, crt, i, f_menu, f_small, f_gs, &mut hits, hov);
            continue;
        }
        // Reverse hit testing gives the choice chips priority over their enclosing row.
        if i > 0 && rs[i - 1].live() {
            fill(dc, RECT { left: cl + sc(16), top: rc.top, right: crt - sc(16), bottom: rc.top + 1 }, line, 0);
        }
        let focused = keys && !IN_SIDE.get() && FOCUS.get() == Some(i);
        let inner = RECT { left: rc.left + sc(4), top: rc.top + sc(3), right: rc.right - sc(4), bottom: rc.bottom - sc(3) };
        if focused {
            ring(inner, rr(12));
        }
        if hov == Some(Hit::Row(i)) && !matches!(r.kind, Kind::Choice(..)) {
            fill(dc, if focused { RECT { left: inner.left + sc(2), top: inner.top + sc(2), right: inner.right - sc(2), bottom: inner.bottom - sc(2) } } else { inner }, hover_c, rr(10));
        }
        let (mut lx, mut rx) = (rc.left + sc(16), rc.right - sc(16));
        let cy = (rc.top + rc.bottom) / 2;
        hits.push((rc, Hit::Row(i))); // first: hit() takes the last match, so the chips below win over their row
        if let Some(c) = r.swatch {
            let d = sc(9);
            fill(dc, RECT { left: lx, top: cy - d, right: lx + 2 * d, bottom: cy + d }, line, 2 * d); // ring: the dot shows on any background
            fill(dc, RECT { left: lx + 1, top: cy - d + 1, right: lx + 2 * d - 1, bottom: cy + d - 1 }, c, 2 * d);
            lx += sc(30);
        }
        let mut label_c = p.text;
        match &r.kind {
            Kind::Radio(on) => {
                let d = sc(9);
                fill(dc, RECT { left: rx - 2 * d, top: cy - d, right: rx, bottom: cy + d }, if *on { p.accent } else { mix(card, p.text, 0.35) }, 2 * d);
                fill(dc, RECT { left: rx - 2 * d + sc(2), top: cy - d + sc(2), right: rx - sc(2), bottom: cy + d - sc(2) }, card, 2 * d);
                if *on {
                    fill(dc, RECT { left: rx - d - sc(4), top: cy - sc(4), right: rx - d + sc(4), bottom: cy + sc(4) }, p.accent, sc(8));
                    label_c = p.accent;
                }
                rx -= sc(30);
            }
            Kind::Toggle(on) => {
                let (w, th) = (sc(40), sc(22));
                let tr = RECT { left: rx - w, top: cy - th / 2, right: rx, bottom: cy - th / 2 + th };
                fill(dc, tr, if *on { p.accent } else { mix(card, p.text, 0.2) }, th);
                let k = th - sc(6);
                let kx = if *on { tr.right - k - sc(3) } else { tr.left + sc(3) };
                fill(dc, RECT { left: kx, top: tr.top + sc(3), right: kx + k, bottom: tr.top + sc(3) + k }, if *on { on_accent() } else { p.text }, k);
                rx -= w + sc(14);
            }
            Kind::Choice(opts, cur) => {
                let label_w = text_size(dc, f_body, &r.label).0;
                SelectObject(dc, f_small);
                let natural: Vec<i32> = opts.iter().map(|o| (text_size(dc, f_small, o).0 + sc(22)).max(sc(48))).collect();
                let total: i32 = natural.iter().sum();
                // a narrow window shrinks the chips (their text ends in "…") instead of pushing the row's label out;
                // the reservation matches what the drawing below takes off `rx` (a gap after every chip, then 12 px)
                let room = rx - lx - label_w - sc(4) * natural.len() as i32 - sc(12);
                let avail = room.max(sc(48) * natural.len() as i32);
                let ws: Vec<i32> = if total <= avail { natural } else { natural.iter().map(|&w| (w * avail / total.max(1)).max(sc(48))).collect() };
                let mut x = rx - ws.iter().sum::<i32>() - sc(4) * (ws.len() as i32 - 1).max(0);
                let pill = sc(28);
                for (k, o) in opts.iter().enumerate() {
                    let pr = RECT { left: x, top: cy - pill / 2, right: x + ws[k], bottom: cy - pill / 2 + pill };
                    let on = *cur == Some(k);
                    let bg = if on { p.accent } else if hov == Some(Hit::Chip(i, k)) { mix(card, p.text, 0.12) } else { mix(card, p.text, 0.06) };
                    fill(dc, pr, bg, rr(14));
                    text(dc, o, pr, if on { on_accent() } else { p.text }, DT_CENTER);
                    hits.push((pr, Hit::Chip(i, k)));
                    x += ws[k] + sc(4);
                }
                rx -= ws.iter().sum::<i32>() + sc(4) * opts.len() as i32 + sc(12);
            }
            Kind::Action => {
                SelectObject(dc, f_glyph);
                text(dc, "\u{E76C}", RECT { left: rx - sc(16), right: rx, ..rc }, p.dim, DT_RIGHT);
                rx -= sc(26);
            }
            Kind::Danger => label_c = i18n::style::BAD,
            Kind::Head | Kind::Note => {}
            Kind::MenuList => {} // the picture draws itself (and its own chips) above
        }
        let hint = if r.confirm && ARMED.get() { t!("Нажмите ещё раз, чтобы подтвердить", "Click again to confirm", ja: "もう一度クリックして確定", pt: "Clique de novo para confirmar", zh: "再次点击以确认", es: "Haz clic otra vez para confirmar", de: "Zum Bestätigen erneut klicken", fr: "Cliquez à nouveau pour confirmer", tr: "Onaylamak için tekrar tıkla", tw: "再按一下以確認", ko: "한 번 더 눌러 확인", uk: "Натисніть ще раз, щоб підтвердити", ar: "انقر مرة أخرى للتأكيد", pl: "Kliknij ponownie, aby potwierdzić") } else { r.hint.as_str() };
        let mut hint_w = 0;
        if !hint.is_empty() {
            SelectObject(dc, f_small);
            hint_w = text_size(dc, f_small, hint).0.min((rx - lx) / 2);
            text(dc, hint, RECT { left: rx - hint_w, right: rx, ..rc }, if hint == "BETA" { rgb(255, 59, 48) } else if r.confirm { i18n::style::BAD } else { p.dim }, DT_RIGHT);
            hint_w += sc(12);
        }
        SelectObject(dc, f_body);
        text(dc, &r.label, RECT { left: lx, right: rx - hint_w, ..rc }, label_c, DT_LEFT);
    }
    RestoreDC(dc, saved);
    let top = sc(TOP - 8); // rows scrolled under the title take no clicks
    hits.retain(|(r, h)| matches!(h, Hit::Side(_) | Hit::Search | Hit::Reset) || r.bottom > top);
    // the autoscroll's mark: where the middle click anchored, its chevrons light in the direction it moves
    if MID_ON.get() {
        let (ax, ay) = MIDS.get();
        let d = sc(16);
        let ar = RECT { left: ax - d, top: ay - d, right: ax + d, bottom: ay + d };
        fill(dc, ar, line, d);
        fill(dc, RECT { left: ar.left + 1, top: ar.top + 1, right: ar.right - 1, bottom: ar.bottom - 1 }, card, d - 1);
        let cy = (ar.top + ar.bottom) / 2;
        SelectObject(dc, f_glyph);
        text(dc, "\u{E70E}", RECT { left: ar.left, top: ar.top - sc(3), right: ar.right, bottom: cy }, if MID_V.get() < 0 { p.accent } else { p.dim }, DT_CENTER);
        text(dc, "\u{E70D}", RECT { left: ar.left, top: cy, right: ar.right, bottom: ar.bottom + sc(3) }, if MID_V.get() > 0 { p.accent } else { p.dim }, DT_CENTER);
    }
    // the slide timer runs only while a name is actually sliding (arm it or retire it once, not on every paint)
    if ANIM.get() != SLIDE_T.replace(ANIM.get()) {
        if ANIM.get() {
            SetTimer(h, SLIDE_TIMER, 33, None);
        } else {
            KillTimer(h, SLIDE_TIMER);
        }
    }
    let seek = SEEK.replace(None).and_then(|i| match (tops.get(i), tops.get(i + 1)) {
        (Some(&t), Some(&b)) => Some(keep_visible(SCROLL.get(), t, b, content_h(h))),
        _ => None,
    });
    HITS.set(hits);
    TOPS.set(tops);
    if let Some(to) = seek {
        if SCROLL.replace(to) != to {
            InvalidateRect(h, null(), 0); // the seeked row comes into view on the next frame
        }
    }
    BitBlt(wdc, 0, 0, cw, ch, dc, 0, 0, SRCCOPY);
    SelectObject(dc, of);
    for f in [f_body, f_title, f_small, f_head, f_glyph, f_menu, f_gs] {
        DeleteObject(f);
    }
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
    EndPaint(h, &ps);
}

/// The Bar menu editor's picture of the menu (the section's MenuList row): the menu drawn as a right click
/// shows it — the flyout's own panel, row heights, dividers, colours and words — with the edit chips on every
/// row, so the user edits what they are looking at. ✕ takes the row out, ↑↓ walk it past its neighbours, ─ puts
/// a divider over the row or takes it back (the chip is lit while one stands). A row the bar cannot show right
/// now (Oxid without the glass style, the junk row without the cleaner installed) stands dimmed and says so,
/// but keeps its place: it is the user's to arrange all the same.
unsafe fn paint_menu_list(dc: HDC, rc: RECT, cl: i32, crt: i32, ml_i: usize, f_menu: HFONT, f_small: HFONT, f_gs: HFONT, hits: &mut Vec<(RECT, Hit)>, hov: Option<Hit>) {
    let p = pal();
    let entries = crate::barmenu::order();
    let preview = crate::barmenu::shown(&entries, |_| true);
    let op = i18n::style::bar_opacity();
    let rh = sc(crate::fly::menu_row_h());
    let (x0, w) = (cl + sc(8), sc(crate::fly::menu_width() + 84).min(crt - cl - sc(16)));
    // the menu's own surface: the raised panel the flyout draws, its corners and hairline edge as well
    let panel = RECT { left: x0, top: rc.top, right: x0 + w, bottom: rc.top + sc(menu_preview_h()) };
    fill(dc, panel, if style().light() { mix(p.bg, p.dim, 0.3) } else { mix(p.bg, p.text, 0.12) }, sc(16));
    fill(dc, RECT { left: panel.left + 1, top: panel.top + 1, right: panel.right - 1, bottom: panel.bottom - 1 }, p.bg, sc(16));
    let (cw, gap) = (sc(24), sc(2));
    let mut y = panel.top + sc(6);
    for (e, (item, sep)) in preview.iter().enumerate() {
        if *sep {
            y += sc(9); // the room the divider takes above the row it breaks (the menu draws it 5 up)
            fill(dc, RECT { left: panel.left + sc(6), top: y - sc(5), right: panel.right - sc(6), bottom: y - sc(5) + 1 }, p.line, 0);
        }
        let row = RECT { left: panel.left + sc(6), top: y, right: panel.right - sc(6), bottom: y + rh };
        y += rh;
        let danger = matches!(item, crate::barmenu::Item::CloseBar);
        let shown_now = crate::fly::menus::available(*item);
        let hot_row = hov == Some(Hit::MenuRow(e)) || matches!(hov, Some(Hit::Chip(ci, k)) if ci == ml_i && k / 4 == e);
        if hot_row {
            fill(dc, row, if danger { mix(p.bg, i18n::style::BAD, 0.22) } else { p.hover }, sc(8));
        }
        hits.push((row, Hit::MenuRow(e)));
        let cy = (row.top + row.bottom) / 2;
        let mut cx = row.right - sc(8) - cw * 4 - gap * 3;
        let chip_x0 = cx; // where the edit chips start: the words keep left of this
        for (a, glyph) in [(0usize, "\u{E711}"), (1, "\u{E70E}"), (2, "\u{E70D}"), (3, "\u{E921}")] {
            let chip = RECT { left: cx, top: cy - sc(11), right: cx + cw, bottom: cy + sc(11) };
            let hot_chip = hov == Some(Hit::Chip(ml_i, e * 4 + a));
            let on = a == 3 && crate::barmenu::has_divider_above(&entries, *item);
            if hot_chip {
                fill(dc, chip, if danger { mix(p.bg, i18n::style::BAD, 0.22) } else { mix(p.bg, p.text, 0.12) }, sc(7));
            } else if on {
                fill(dc, chip, mix(p.bg, p.accent, 0.14), sc(7));
            }
            SelectObject(dc, f_gs);
            text(dc, glyph, chip, if hot_chip { p.text } else if on { p.accent } else { mix(p.dim, p.bg, 0.2) }, DT_CENTER);
            hits.push((chip, Hit::Chip(ml_i, e * 4 + a)));
            cx += cw + gap;
        }
        // the check of Lock the taskbar, where the menu draws its own
        if matches!(item, crate::barmenu::Item::Lock) && crate::arrange::locked() {
            let d = sc(4);
            fill(dc, RECT { left: chip_x0 - sc(8) - 2 * d, top: cy - d, right: chip_x0 - sc(8), bottom: cy + d }, p.accent, 2 * d);
        }
        // the row's words: why the row is dimmed, at the right end, left of the chips. The menu's shortcut hints
        // (Win+D and friends) stay on the menu itself — beside these arrows they only stood in their way.
        let hint = if shown_now { String::new() } else { t!("на этой панели его нет", "not on this bar", ja: "このバーには表示されない", pt: "não nesta barra", zh: "此任务栏不显示", es: "no en esta barra", de: "nicht auf dieser Leiste", fr: "pas sur cette barre", tr: "bu çubukta yok", tw: "此工作列不顯示", ko: "이 작업 표시줄에는 없음", ar: "ليس على هذا الشريط", uk: "на цій панелі цього немає", pl: "nie na tym pasku").to_string() };
        let mut right = chip_x0 - sc(8);
        if !hint.is_empty() {
            SelectObject(dc, f_small);
            right -= text_size(dc, f_small, &hint).0 + sc(8);
            text(dc, &hint, RECT { left: row.left + sc(14), right: chip_x0 - sc(8), ..row }, mix(p.dim, p.bg, 0.25), DT_RIGHT);
        }
        SelectObject(dc, f_menu);
        text(dc, &crate::fly::menus::bar_menu_label(*item, op), RECT { left: row.left + sc(14), right, ..row }, if danger { i18n::style::BAD } else if !shown_now { mix(p.text, p.bg, 0.55) } else { p.text }, DT_LEFT);
    }
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let (x, y) = ((lp & 0xFFFF) as i16 as i32, (lp >> 16 & 0xFFFF) as i16 as i32);
    match msg {
        WM_PAINT => paint(h),
        WM_ERASEBKGND => return 1,
        WM_SIZE => {
            InvalidateRect(h, null(), 0);
        }
        WM_DPICHANGED => {
            if lp != 0 {
                let r = &*(lp as *const RECT);
                SetWindowPos(h, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            InvalidateRect(h, null(), 0);
        }
        WM_GETMINMAXINFO => {
            let mm = &mut *(lp as *mut MINMAXINFO);
            mm.ptMinTrackSize = POINT { x: sc(620), y: sc(480) }; // the section list and the search field under it
        }
        WM_MOUSEMOVE => {
            let mut te = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
            TrackMouseEvent(&mut te);
            let now = hit(x, y);
            if HOVER.replace(now) != now {
                InvalidateRect(h, null(), 0);
            }
        }
        WM_MOUSELEAVE => {
            if HOVER.replace(None).is_some() {
                InvalidateRect(h, null(), 0);
            }
        }
        WM_LBUTTONDOWN => {
            KEYS.set(false);
            autoscroll(h, false, x, y);
            let clicked = hit(x, y);
            match clicked {
                Some(Hit::Search) => {
                    SEARCH_F.set(true); // the caret comes up: what is typed goes to the search
                    IN_SIDE.set(false);
                    InvalidateRect(h, null(), 0);
                }
                Some(Hit::Reset) => {
                    // the first click asks (the pill turns red), the second resets this section's settings
                    if RESET_ARMED.replace(false) {
                        let sec = SEC.get().min(sections().len() - 1);
                        reset_section(h, sec);
                        if IsWindow(h) != 0 {
                            SetWindowTextW(h, wide(title()).as_ptr()); // the language may have changed
                            frame(h);
                        }
                    } else {
                        RESET_ARMED.set(true);
                        InvalidateRect(h, null(), 0);
                    }
                }
                Some(Hit::Side(s)) => {
                    RESET_ARMED.set(false);
                    IN_SIDE.set(true);
                    goto(h, s);
                }
                Some(Hit::Row(i)) => {
                    SEARCH_F.set(false);
                    IN_SIDE.set(false); FOCUS.set(Some(i));
                    activate(h, i, None);
                }
                Some(Hit::MenuRow(_)) => {} // a row of the menu's picture: only its chips edit it
                Some(Hit::Chip(i, k)) => {
                    SEARCH_F.set(false);
                    IN_SIDE.set(false); FOCUS.set(Some(i));
                    activate(h, i, Some(k));
                }
                None => {
                    SEARCH_F.set(false); // a click outside the field blurs it
                    InvalidateRect(h, null(), 0);
                }
            }
        }
        WM_MBUTTONDOWN => {
            KEYS.set(false);
            autoscroll(h, true, x, y);
        }
        WM_MBUTTONUP | WM_RBUTTONDOWN => {
            autoscroll(h, false, x, y);
        }
        WM_CAPTURECHANGED => {
            MID_ON.set(false);
            KillTimer(h, MID_TIMER);
            InvalidateRect(h, null(), 0);
        }
        WM_TIMER => {
            if wp == MID_TIMER as WPARAM && MID_ON.get() {
                // the pointer's distance from the anchor is the speed: near it nothing moves, at the dead
                // zone's edge it crawls, further out it runs (about a screen of rows in a second and a half)
                let mut pt: POINT = zeroed();
                GetCursorPos(&mut pt);
                _ = ScreenToClient(h, &mut pt);
                let dy = ((pt.y - MIDS.get().1) as f32 / SCALE.get()) as i32;
                let dead = sc(8);
                MID_V.set(if dy.abs() <= dead { 0 } else { (dy - dead * dy.signum()) / 5 });
                if MID_V.get() != 0 {
                    let total = TOPS.with_borrow(|v| v.last().copied().unwrap_or(0));
                    let max = max_scroll(total, content_h(h));
                    SCROLL.set((SCROLL.get() + MID_V.get()).clamp(0, max));
                    HOVER.set(None);
                    InvalidateRect(h, null(), 0);
                }
            } else if wp == SLIDE_TIMER as WPARAM && ANIM.get() {
                SLIDE.set(SLIDE.get().wrapping_add(33));
                InvalidateRect(h, null(), 0);
            }
        }
        WM_MOUSEWHEEL => {
            let d = (wp >> 16) as i16 as i32;
            SCROLL.set((SCROLL.get() - d * ROW / 120 * 2).max(0)); // paint clamps the bottom end
            HOVER.set(None);
            InvalidateRect(h, null(), 0);
        }
        winrust_common::touch::WM_GESTURENOTIFY => {
            winrust_common::touch::allow_vertical_pan(h);
            return DefWindowProcW(h, msg, wp, lp);
        }
        winrust_common::touch::WM_GESTURE => {
            if let Some(dy) = winrust_common::touch::vertical_pan_logical(h, lp, crate::sc(96).max(96) as u32) {
                if dy != 0 {
                    SCROLL.set(SCROLL.get().saturating_add(dy).max(0)); // paint clamps the bottom end
                    HOVER.set(None);
                    InvalidateRect(h, null(), 0);
                }
                return 0;
            }
            return DefWindowProcW(h, msg, wp, lp);
        }
        WM_KEYDOWN => {
            autoscroll(h, false, 0, 0); // any key lets go of the autoscroll, Esc included
            key(h, wp as u16);
        }
        WM_CHAR => {
            RESET_ARMED.set(false); // the search's list has no section to reset
            // the search takes what is typed wherever the keyboard sits: Backspace erases, Enter and Esc stay WM_KEYDOWN's
            let c = wp as u32;
            match c {
                8 => {
                    Q.with_borrow_mut(|q| { q.pop(); });
                }
                13 | 27 => {}
                _ => if let Some(ch) = char::from_u32(c).filter(|_| c >= 32) {
                    Q.with_borrow_mut(|q| if q.chars().count() < 64 { q.push(ch) });
                }
            }
            SEARCH_F.set(true);
            IN_SIDE.set(false);
            FOCUS.set(None);
            SCROLL.set(0);
            InvalidateRect(h, null(), 0);
        }
        WM_DESTROY => {
            autoscroll(h, false, 0, 0);
            KillTimer(h, SLIDE_TIMER);
            SLIDE_T.set(false);
            WIN.set(null_mut());
            HITS.set(Vec::new());
            Q.with_borrow_mut(|q| q.clear()); // the next window opens on a section, not on the last search
            SEARCH_F.set(false);
        }
        m if m == i18n::style::msg() => {
            i18n::style::reload(); // the bar's own window procedure may not have run yet
            SetWindowTextW(h, wide(title()).as_ptr());
            frame(h);
            winrust_common::icons::apply(h, 1);
            InvalidateRect(h, null(), 0);
        }
        m if m == i18n::shortcuts::msg() => {
            i18n::shortcuts::reload();
            InvalidateRect(h, null(), 0);
        }
        _ => return DefWindowProcW(h, msg, wp, lp),
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_first_frame_is_ready_before_the_bar_dispatches_other_work() {
        use std::time::Instant;
        use windows_sys::Win32::{
            System::{StationsAndDesktops::*, Threading::{GetCurrentProcessId, GetCurrentThreadId}},
            UI::Input::Ime::ImmDisableIME,
        };
        // Never create a taskbar or switch the interactive desktop. Exercise the real window,
        // paint, and hit map without dispatching the main shell's timers or touching its settings.
        unsafe {
            let tid = GetCurrentThreadId();
            let old = GetThreadDesktop(tid);
            let desk = CreateDesktopW(wide(&format!("ElevenRustPanelFixture_{}_{}", GetCurrentProcessId(), tid)).as_ptr(),
                null(), null(), 0, DESKTOP_CREATEWINDOW | DESKTOP_READOBJECTS | DESKTOP_WRITEOBJECTS, null());
            assert!(!desk.is_null());
            assert_ne!(SetThreadDesktop(desk), 0);
            ImmDisableIME(tid);
            let saved_scale = SCALE.replace(1.0);
            let mut token = 0;
            let mut gdi: GdiplusStartupInput = zeroed();
            gdi.GdiplusVersion = 1;
            assert_eq!(GdiplusStartup(&mut token, &gdi, null_mut()), 0);
            let mut all_ready = true;
            for pass in 0..4 {
                let start = Instant::now();
                bar_settings();
                let h = WIN.get();
                assert!(!h.is_null());
                let open = start.elapsed();
                let before_pump = HITS.with_borrow(|hits| hits.iter().any(|x| x.1 == Hit::Side(0)));
                all_ready &= before_pump;
                // Drain only this HWND's pending paint; reports the baseline even when it fails.
                UpdateWindow(h);
                assert!(HITS.with_borrow(|hits| hits.iter().any(|x| x.1 == Hit::Side(0))));
                eprintln!("panel click through first usable client frame, pass {pass}: {:?}; open handler {open:?}; ready on return: {before_pump}", start.elapsed());
                bar_settings();
                assert_eq!(WIN.get(), h, "second invocation must reuse the existing window");
                SendMessageW(h, WM_KEYDOWN, VK_DOWN as _, 0);
                assert_eq!(SEC.get(), 1, "sidebar responds to keyboard immediately");
                DestroyWindow(h);
            }
            SCALE.set(saved_scale);
            windows_sys::Win32::Graphics::GdiPlus::GdiplusShutdown(token);
            SetThreadDesktop(old);
            CloseDesktop(desk);
            assert!(all_ready, "the client frame and hit targets must be ready before draining unrelated shell messages");
        }
    }

    #[test]
    fn the_slide_stays_inside_its_area_and_comes_back() {
        // out to the end of its room at 24 px/s, then back to the start, again and again, never past the span
        assert_eq!(slide_offset(0, 100_000), 0);
        assert_eq!(slide_offset(-5, 0), 0);
        assert_eq!(slide_offset(100, 0), 0);
        assert_eq!(slide_offset(100, 1000), 24);
        assert_eq!(slide_offset(100, 4167), 100); // the end of its room
        assert_eq!(slide_offset(100, 5000), 80); // on the way back
        assert_eq!(slide_offset(100, 8334), 0); // home again: 8334 ms is a full out-and-back
        assert_eq!(slide_offset(100, 20_000), 80); // the second run, still inside
        assert!(slide_offset(37, 123_456) <= 37);
    }

    #[test]
    fn keys_skip_captions_and_stop_at_the_ends() {
        let live = [false, true, true, false, true];
        assert_eq!(step(&live, None, true), Some(1)); // the caption on top is skipped
        assert_eq!(step(&live, Some(2), true), Some(4));
        assert_eq!(step(&live, Some(4), true), Some(4)); // the last row stays
        assert_eq!(step(&live, Some(1), false), Some(1)); // so does the first
        assert_eq!(step(&live, None, false), Some(4));
        assert_eq!(step(&[false], None, true), None);
    }

    #[test]
    fn scrolling_keeps_the_focused_row_in_view() {
        let tops = row_tops(&[ROW; 20]);
        assert_eq!(max_scroll(tops[3], 600), 0);
        assert_eq!(max_scroll(tops[20], 600), TOP + ROW * 20 + 24 - 600);
        assert_eq!(keep_visible(0, tops[2], tops[3], 600), 0); // already in view
        let s = keep_visible(0, tops[19], tops[20], 600);
        assert!(TOP + ROW * 20 - s <= 600 && s > 0); // scrolled down just enough
        assert_eq!(keep_visible(s, tops[0], tops[1], 600), 0); // and back up for the first row
    }

    #[test]
    fn a_tall_note_pushes_the_rows_after_it_down() {
        let tops = row_tops(&[ROW, 90, ROW]);
        assert_eq!(tops, vec![0, ROW, ROW + 90, 2 * ROW + 90]);
        assert_eq!(max_scroll(tops[3], 100), TOP + 2 * ROW + 90 + 24 - 100); // the whole note can be scrolled into view
        assert_eq!(keep_visible(0, tops[2], tops[3], 200), TOP + 2 * ROW + 90 + 12 - 200);
    }

    #[test]
    fn a_click_on_a_chip_picks_the_chip_not_its_row() {
        let rc = |l, t, r, b| RECT { left: l, top: t, right: r, bottom: b };
        // the order paint() records them in: the side list, then each chip of a row, then the whole row on top
        let v = [(rc(0, 0, 100, 400), Hit::Side(0)), (rc(300, 10, 350, 30), Hit::Chip(2, 0)), (rc(360, 10, 410, 30), Hit::Chip(2, 1)), (rc(120, 0, 420, 40), Hit::Row(2)), (rc(120, 40, 420, 80), Hit::Row(3))];
        assert!(pick(&v, 380, 20) == Some(Hit::Chip(2, 1)));
        assert!(pick(&v, 310, 20) == Some(Hit::Chip(2, 0)));
        assert!(pick(&v, 200, 20) == Some(Hit::Row(2)), "beside the chips: the row");
        assert!(pick(&v, 355, 20) == Some(Hit::Row(2)), "the gap between two chips: the row");
        assert!(pick(&v, 200, 60) == Some(Hit::Row(3)));
        assert!(pick(&v, 50, 60) == Some(Hit::Side(0)));
        assert!(pick(&v, 500, 500).is_none());
    }

    #[test]
    fn the_search_answers_a_part_of_the_label_or_hint_and_ignores_blank_text() {
        assert!(row_matches("Restart and shut down buttons", "", "shut"));
        assert!(row_matches("Restart and shut down buttons", "", "RESTART"));
        assert!(row_matches("Tile the open windows", "Ctrl+Alt+T", "ctrl"));
        assert!(!row_matches("Tile the open windows", "Ctrl+Alt+T", "restart"));
        assert!(!row_matches("Anything at all", "hint", "   "));
        assert!(!row_matches("Anything at all", "", ""));
    }

    #[test]
    fn every_section_has_a_title_and_rows() {
        assert_eq!(title(), "Настройки панели");
        for s in 0..sections().len() {
            assert!(unsafe { rows(s) }.iter().any(Row::live), "section {s} has nothing to change");
        }
    }

    #[test]
    fn navigation_icons_have_a_separate_size_picker() {
        let page = unsafe { rows(2) };
        let row = page.iter().find(|r| r.label == "Значки кнопок панели").expect("navigation icon size picker");
        let Kind::Choice(values, _) = &row.kind else { panic!("expected size choices") };
        assert_eq!(values, &["Как у значков", "16 px", "20 px", "24 px", "28 px", "32 px"]);
    }

    #[test]
    fn position_exposes_layout_without_exposing_retired_skins() {
        let page = unsafe { rows(2) };
        assert!(page.iter().any(|r| matches!(&r.kind, Kind::Choice(labels, Some(_))
            if labels.len() == 3 && labels[1] == "Док" && labels[2] == "Сверху")));
        assert_eq!(layout_choice(Style::Mac), Style::Dock);
        assert_eq!(layout_choice(Style::Tiling), Style::Tiling);
        assert_eq!(layout_choice(Style::Ruby), Style::Normal);
    }

    #[test]
    fn appearance_is_one_link_and_opacity_is_independent() {
        let appearance = unsafe { rows(0) };
        assert_eq!(appearance.iter().filter(|r| r.live()).count(), 1);
        assert!(appearance.iter().any(|r| matches!(r.kind, Kind::Action) && r.swatch.is_some()));
        let opacity = unsafe { rows(1) };
        assert!(opacity.iter().any(|r| matches!(r.kind, Kind::Action)));
        assert!(!opacity.iter().any(|r| r.swatch.is_some()));
    }

    #[test]
    fn snip_toggle_label_follows_snip_shortcut() {
        use i18n::shortcuts::{Action, MOD_CONTROL, MOD_SHIFT, NONE, Shortcut};
        let shot = Action::BarScreenshot.default();
        let snip = Action::BarSnip.default();
        assert!(snip_toggle_label(snip, shot).contains("Win+Shift+S / PrtSc"));
        assert!(snip_toggle_label(Shortcut::new(MOD_CONTROL | MOD_SHIFT, b'4' as u32), shot).contains("Ctrl+Shift+4 / PrtSc"));
        assert!(snip_toggle_label(snip, Shortcut::new(MOD_CONTROL | MOD_SHIFT, b'P' as u32)).contains("Win+Shift+S / Ctrl+Shift+P"));
        let snip_off = snip_toggle_label(NONE, shot);
        assert!(!snip_off.contains("Win+Shift+S") && !snip_off.contains("none") && snip_off.contains("PrtSc"), "{snip_off}");
        let shot_off = snip_toggle_label(snip, NONE);
        assert!(shot_off.contains("Win+Shift+S") && !shot_off.contains("PrtSc") && !shot_off.contains("none"), "{shot_off}");
        let both_off = snip_toggle_label(NONE, NONE);
        assert!(!both_off.contains("Win+Shift+S") && !both_off.contains("PrtSc") && !both_off.contains("none"), "{both_off}");
    }

    #[test]
    fn screenshot_shortcut_rejects_conflicts() {
        use i18n::shortcuts::{Action, MOD_CONTROL, MOD_SHIFT, Shortcut};
        let t = i18n::shortcuts::defaults();
        assert_eq!(check_screenshot_shortcut(Action::BarSnip.default(), &t, false), Err(Action::BarSnip));
        assert_eq!(check_screenshot_shortcut(Action::BarTile.default(), &t, false), Err(Action::BarTile));
        assert_eq!(check_screenshot_shortcut(Action::BarScreenshot.default(), &t, false), Ok(()));
        assert_eq!(check_screenshot_shortcut(Shortcut::new(MOD_CONTROL | MOD_SHIFT, b'P' as u32), &t, false), Ok(()));
        assert!(shot_conflict_msg(Action::BarSnip).contains(Action::BarSnip.label()));
    }
}
