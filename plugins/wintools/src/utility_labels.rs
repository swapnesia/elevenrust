//! Shared labels for the native accessory workspaces.
use winrust_common::t;

pub fn calculator() -> &'static str {
    t!("Калькулятор", "Calculator", ja: "電卓", pt: "Calculadora", zh: "计算器", cs: "Kalkulačka", es: "Calculadora", de: "Rechner", fr: "Calculatrice", tr: "Hesap Makinesi", tw: "小算盤", ko: "계산기")
}

pub fn event_viewer() -> &'static str {
    t!("Просмотр событий", "Event Viewer", ja: "イベント ビューアー", pt: "Visualizador de Eventos", zh: "事件查看器", cs: "Prohlížeč událostí", es: "Visor de eventos", de: "Ereignisanzeige", fr: "Observateur d’événements", tr: "Olay Görüntüleyicisi", tw: "事件檢視器", ko: "이벤트 뷰어", ar: "عارض الأحداث", uk: "Перегляд подій", pl: "Podgląd zdarzeń")
}

pub fn history() -> &'static str {
    t!("Журнал", "History", ja: "履歴", pt: "Histórico", zh: "历史记录", cs: "Historie", es: "Historial", de: "Verlauf", fr: "Historique", tr: "Geçmiş", tw: "歷程記錄", ko: "기록", uk: "Журнал", pl: "Historia")
}

pub fn no_calculations_yet() -> &'static str {
    t!("Вычислений пока нет", "No calculations yet", ja: "まだ計算はありません", pt: "Nenhum cálculo ainda", zh: "暂无计算记录", cs: "Zatím žádné výpočty", es: "Aún no hay cálculos", de: "Noch keine Berechnungen", fr: "Aucun calcul pour le moment", tr: "Henüz hesaplama yok", tw: "尚無計算記錄", ko: "아직 계산 기록이 없습니다")
}

pub fn activity() -> &'static str {
    t!("Лента событий", "Activity", ja: "アクティビティ", pt: "Atividade", zh: "活动", cs: "Aktivita", es: "Actividad", de: "Aktivität", fr: "Activité", tr: "Etkinlik", tw: "活動", ko: "활동")
}

pub fn event_details() -> &'static str {
    t!("Сведения о событии", "Event details", ja: "イベントの詳細", pt: "Detalhes do evento", zh: "事件详情", cs: "Podrobnosti události", es: "Detalles del evento", de: "Ereignisdetails", fr: "Détails de l’événement", tr: "Olay ayrıntıları", tw: "事件詳細資料", ko: "이벤트 세부 정보")
}

pub fn copy() -> &'static str {
    t!("Копировать", "Copy", ja: "コピー", pt: "Copiar", zh: "复制", cs: "Kopírovat", es: "Copiar", de: "Kopieren", fr: "Copier", tr: "Kopyala", tw: "複製", ko: "복사", ar: "نسخ", uk: "Копіювати", pl: "Kopiuj")
}

pub fn text_label() -> &'static str {
    t!("Текст", "Text", ja: "テキスト", pt: "Texto", zh: "文本", cs: "Text", es: "Texto", de: "Text", fr: "Texte", tr: "Metin", tw: "文字", ko: "텍스트", ar: "النص", uk: "Текст", pl: "Tekst")
}

pub fn select_event_hint() -> &'static str {
    t!("Выберите событие, чтобы посмотреть подробности.", "Select an event to see its details.", ja: "詳細を表示するにはイベントを選択してください。", pt: "Selecione um evento para ver os detalhes.", zh: "选择事件以查看详情。", cs: "Vyberte událost a zobrazte její podrobnosti.", es: "Selecciona un evento para ver sus detalles.", de: "Wählen Sie ein Ereignis aus, um Details anzuzeigen.", fr: "Sélectionnez un événement pour en voir les détails.", tr: "Ayrıntıları görmek için bir olay seçin.", tw: "選取事件以查看詳細資料。", ko: "세부 정보를 보려면 이벤트를 선택하세요.")
}

pub fn no_matching_events() -> &'static str {
    t!("Подходящих событий нет", "No matching events", ja: "一致するイベントはありません", pt: "Nenhum evento correspondente", zh: "没有匹配的事件", cs: "Žádné odpovídající události", es: "No hay eventos coincidentes", de: "Keine passenden Ereignisse", fr: "Aucun événement correspondant", tr: "Eşleşen olay yok", tw: "沒有符合的事件", ko: "일치하는 이벤트가 없습니다")
}

pub fn search_events_hint() -> &'static str {
    t!("Поиск по источнику, коду или тексту", "Search by source, ID or text", ja: "ソース、ID、テキストで検索", pt: "Buscar por origem, ID ou texto", zh: "按来源、ID 或文本搜索", cs: "Hledat podle zdroje, ID nebo textu", es: "Buscar por origen, ID o texto", de: "Nach Quelle, ID oder Text suchen", fr: "Rechercher par source, ID ou texte", tr: "Kaynağa, kimliğe veya metne göre ara", tw: "依來源、識別碼或文字搜尋", ko: "원본, ID 또는 텍스트로 검색")
}

pub fn events() -> &'static str {
    t!("События", "Events", ja: "イベント", pt: "Eventos", zh: "事件", cs: "Události", es: "Eventos", de: "Ereignisse", fr: "Événements", tr: "Olaylar", tw: "事件", ko: "이벤트")
}

pub fn standard() -> &'static str {
    t!("Обычный", "Standard", ja: "標準", pt: "Padrão", zh: "标准", cs: "Standardní", es: "Estándar", de: "Standard", fr: "Standard", tr: "Standart", tw: "標準", ko: "표준")
}

pub fn scientific() -> &'static str {
    t!("Инженерный", "Scientific", ja: "関数電卓", pt: "Científica", zh: "科学", cs: "Vědecká", es: "Científica", de: "Wissenschaftlich", fr: "Scientifique", tr: "Bilimsel", tw: "工程", ko: "공학용")
}

pub fn programmer() -> &'static str {
    t!("Программист", "Programmer", ja: "プログラマー", pt: "Programador", zh: "程序员", cs: "Programátorská", es: "Programador", de: "Programmierer", fr: "Programmeur", tr: "Programcı", tw: "程式設計師", ko: "프로그래머")
}

pub fn converter() -> &'static str {
    t!("Конвертер", "Converter", ja: "単位換算", pt: "Conversor", zh: "单位换算", cs: "Převodník", es: "Conversor", de: "Umrechner", fr: "Convertisseur", tr: "Dönüştürücü", tw: "單位轉換", ko: "단위 변환")
}

pub fn all_levels() -> &'static str {
    t!("Все уровни", "All levels", ja: "すべてのレベル", pt: "Todos os níveis", zh: "所有级别", cs: "Všechny úrovně", es: "Todos los niveles", de: "Alle Stufen", fr: "Tous les niveaux", tr: "Tüm düzeyler", tw: "所有層級", ko: "모든 수준", ar: "كل المستويات", uk: "Усі рівні", pl: "Wszystkie poziomy")
}

pub fn critical_errors() -> &'static str {
    t!("Критические и ошибки", "Critical and errors", ja: "重大とエラー", pt: "Críticos e erros", zh: "严重和错误", cs: "Kritické a chyby", es: "Críticos y errores", de: "Kritisch und Fehler", fr: "Critiques et erreurs", tr: "Kritik ve hata", tw: "重大與錯誤", ko: "위험 및 오류", ar: "الحرج والأخطاء", uk: "Критичні та помилки", pl: "Krytyczne i błędy")
}

pub fn warnings() -> &'static str {
    t!("Предупреждения", "Warnings", ja: "警告", pt: "Avisos", zh: "警告", cs: "Varování", es: "Advertencias", de: "Warnungen", fr: "Avertissements", tr: "Uyarılar", tw: "警告", ko: "경고", ar: "التحذيرات", uk: "Попередження", pl: "Ostrzeżenia")
}

pub fn information() -> &'static str {
    t!("Сведения", "Information", ja: "情報", pt: "Informações", zh: "信息", cs: "Informace", es: "Información", de: "Information", fr: "Informations", tr: "Bilgi", tw: "資訊", ko: "정보", ar: "المعلومات", uk: "Відомості", pl: "Informacje")
}

pub fn verbose() -> &'static str {
    t!("Подробно", "Verbose", ja: "詳細", pt: "Detalhado", zh: "详细", cs: "Podrobné", es: "Detallado", de: "Ausführlich", fr: "Détaillé", tr: "Ayrıntılı", tw: "詳細", ko: "자세히", ar: "مفصّل", uk: "Докладно", pl: "Pełne")
}

pub fn critical() -> &'static str {
    t!("Критический", "Critical", ja: "重大", pt: "Crítico", zh: "严重", cs: "Kritická", es: "Crítico", de: "Kritisch", fr: "Critique", tr: "Kritik", tw: "重大", ko: "위험", ar: "حرج", uk: "Критичний", pl: "Krytyczny")
}

pub fn error() -> &'static str {
    t!("Ошибка", "Error", ja: "エラー", pt: "Erro", zh: "错误", cs: "Chyba", es: "Error", de: "Fehler", fr: "Erreur", tr: "Hata", tw: "錯誤", ko: "오류", ar: "خطأ", uk: "Помилка", pl: "Błąd")
}

pub fn warning() -> &'static str {
    t!("Предупреждение", "Warning", ja: "警告", pt: "Aviso", zh: "警告", cs: "Varování", es: "Advertencia", de: "Warnung", fr: "Avertissement", tr: "Uyarı", tw: "警告", ko: "경고", ar: "تحذير", uk: "Попередження", pl: "Ostrzeżenie")
}
