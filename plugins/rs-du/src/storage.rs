//! Read-only disk capacity and cleanup estimates. No command from this window can run the cleaner.
use super::*;
use std::{io, ptr::{null, null_mut}};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::Gdi::{DEFAULT_GUI_FONT, DC_BRUSH, GetStockObject, SetDCBrushColor, SetBkColor, SetTextColor, RedrawWindow, RDW_INVALIDATE, RDW_ALLCHILDREN, RDW_FRAME},
    Storage::FileSystem::GetDiskFreeSpaceExW,
    System::{LibraryLoader::GetModuleHandleW, SystemInformation::GetSystemWindowsDirectoryW},
    UI::{Input::KeyboardAndMouse::SetFocus, WindowsAndMessaging::*},
};

pub struct Estimate {
    pub label: String,
    pub note: &'static str,
    pub bytes: u64,
}

fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() }

fn capacity(drive: char) -> io::Result<(u64, u64)> {
    let (mut available, mut total) = (0, 0);
    let root = wide(&format!(r"{drive}:\"));
    if unsafe { GetDiskFreeSpaceExW(root.as_ptr(), &mut available, &mut total, null_mut()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if total == 0 || available > total {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid volume capacity"));
    }
    Ok((total, available))
}

pub fn windows_root() -> Option<PathBuf> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};
    let mut buf = [0u16; 1024];
    let len = unsafe { GetSystemWindowsDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if len == 0 || len >= buf.len() { return None; }
    fs::canonicalize(PathBuf::from(OsString::from_wide(&buf[..len]))).ok()
}

fn report(drive: char, space: Result<(u64, u64), String>, estimates: Result<Vec<Estimate>, String>) -> String {
    use std::fmt::Write;
    let mut out = tf!("Диск {drive}:\r\n", "Drive {drive}:\r\n");
    match space {
        Ok((total, available)) => {
            let _ = writeln!(out, "{}\r", tf!("Занято: {}   Свободно: {}   Всего: {}",
                "Used: {}   Available: {}   Total: {}", human(total.saturating_sub(available)), human(available), human(total)));
        }
        Err(e) => { let _ = writeln!(out, "{}\r", tf!("Ёмкость недоступна: {e}", "Capacity unavailable: {e}")); }
    }
    out.push_str(t!(
        "\r\nТОЛЬКО ПРЕДПРОСМОТР\r\nПоказаны оценки по доступным категориям. Их нельзя складывать или считать обещанием освободить место. Недоступные папки не учитываются; удаление из этого окна невозможно.\r\n\r\n",
        "\r\nPREVIEW ONLY\r\nReadable categories are estimated, not additive and not a promise of space reclaimed. Inaccessible folders are omitted. There is no delete action here.\r\n\r\n"));
    out.push_str(t!("В ОТЧЁТЕ\r\n", "IN THE REPORT\r\n"));
    match estimates {
        Ok(rows) if rows.is_empty() => out.push_str(t!("Подходящих категорий от 1 МБ на этом диске не найдено.\r\n",
            "No eligible categories of at least 1 MB were found on this drive.\r\n")),
        Ok(rows) => {
            for i in rows { let _ = write!(out, "{}    {}\r\n{}\r\n\r\n", i.label, human(i.bytes), i.note); }
        }
        Err(e) => {
            let _ = writeln!(out, "{}\r", tf!("Не удалось прочитать диск: {e}", "Could not read the disc: {e}"));
        }
    }
    out.push_str(t!("\r\nНЕ ВХОДИТ В РАСЧЁТ\r\nЗагрузки, личные файлы и корзина.\r\nУстановочные файлы приложений и игр, папки проектов, node_modules и чужие профили.\r\nСвежие файлы, вложенные папки и точки перенаправления внутри Temp и INetCache.\r\nДля системных папок учитываются только известные категории, перечисленные в отчёте.\r\n",
        "\r\nNOT INCLUDED\r\nDownloads, personal files and Recycle Bin.\r\nApplication and game installations, project folders, node_modules and other users’ profiles.\r\nRecent files, nested folders and reparse points inside Temp and INetCache.\r\nOnly the known system categories listed in the report are counted.\r\n"));
    out
}

fn collect_report(drive: char) -> String {
    if drive.is_ascii_alphabetic() {
        let space = capacity(drive).map_err(|e| e.to_string());
        report(drive, space, Ok(clean::storage_estimates(drive)))
    } else {
        t!("Укажите букву локального диска, например C:.", "Specify a local drive letter, for example C:.").into()
    }
}

pub fn open(drive: char) {
    if let Err(e) = show(drive) {
        let body = wide(&tf!("Не удалось открыть окно анализа диска: {e}", "Could not open the disk analysis window: {e}"));
        eprintln!("{}", String::from_utf16_lossy(&body[..body.len() - 1]));
        unsafe { MessageBoxW(null_mut(), body.as_ptr(), wide(title()).as_ptr(), MB_OK | MB_ICONERROR) };
    }
}

fn title() -> &'static str { t!("Хранилище · Анализ диска", "Storage · Disk analysis") }

unsafe extern "system" fn window(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        use winrust_common::style as theme;
        if theme::is_saved_change(msg, w, l) || theme::is_windows_appearance_change(msg, w)
            || (msg == WM_TIMER && w == 0x4150 && theme::refresh_user_appearance()) {
            theme::reload();
            theme::apply_frame(h);
            RedrawWindow(h, null(), null_mut(), RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_FRAME);
            return 0;
        }
        match msg {
            WM_SIZE => {
                let edit = GetDlgItem(h, 1);
                if !edit.is_null() {
                    let mut r = RECT::default();
                    if GetClientRect(h, &mut r) != 0 { MoveWindow(edit, 0, 0, r.right, r.bottom, 1); }
                }
                0
            }
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT => {
                let (dc, p) = (w as _, theme::pal());
                SetTextColor(dc, p.text);
                SetBkColor(dc, p.bg);
                SetDCBrushColor(dc, p.bg);
                GetStockObject(DC_BRUSH) as LRESULT
            }
            WM_SETFOCUS => {
                let edit = GetDlgItem(h, 1);
                if !edit.is_null() { SetFocus(edit); }
                0
            }
            WM_DESTROY => { PostQuitMessage(0); 0 }
            _ => DefWindowProcW(h, msg, w, l),
        }
    }
}

fn show(drive: char) -> io::Result<()> {
    unsafe {
        let hinst = GetModuleHandleW(null());
        let class = wide("WinRustStoragePreview");
        let wc = WNDCLASSW { lpfnWndProc: Some(window), hInstance: hinst, lpszClassName: class.as_ptr(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW), ..Default::default() };
        if RegisterClassW(&wc) == 0 { return Err(io::Error::last_os_error()); }
        let hwnd = CreateWindowExW(0, class.as_ptr(), wide(title()).as_ptr(), WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT, CW_USEDEFAULT, 780, 640, null_mut(), null_mut(), hinst, null());
        if hwnd.is_null() { return Err(io::Error::last_os_error()); }
        winrust_common::style::apply_frame(hwnd);
        SetTimer(hwnd, 0x4150, 450, None); // read-only color fallback when elevated
        let waiting = wide(t!("Собираем оценки доступных категорий…", "Estimating readable categories…"));
        let edit = CreateWindowExW(0, wide("EDIT").as_ptr(), waiting.as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_VSCROLL | ES_MULTILINE as u32 | ES_READONLY as u32 | ES_AUTOVSCROLL as u32,
            0, 0, 0, 0, hwnd, 1 as _, hinst, null());
        if edit.is_null() {
            let error = io::Error::last_os_error();
            DestroyWindow(hwnd);
            return Err(error);
        }
        SendMessageW(edit, WM_SETFONT, GetStockObject(DEFAULT_GUI_FONT) as usize, 1);
        let mut r = RECT::default();
        GetClientRect(hwnd, &mut r);
        MoveWindow(edit, 0, 0, r.right, r.bottom, 1);
        ShowWindow(hwnd, SW_SHOW);
        SetFocus(edit);
        // The window appears immediately, even when antivirus or slow storage delays file metadata.
        const REPORT_TIMER: usize = 1;
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new().name("storage-preview".into()).spawn(move || { let _ = tx.send(collect_report(drive)); })?;
        if SetTimer(hwnd, REPORT_TIMER, 120, None) == 0 { return Err(io::Error::last_os_error()); }
        let mut msg = MSG::default();
        loop {
            match GetMessageW(&mut msg, null_mut(), 0, 0) {
                0 => return Ok(()),
                -1 => return Err(io::Error::last_os_error()),
                _ if msg.hwnd == hwnd && msg.message == WM_TIMER && msg.wParam == REPORT_TIMER => {
                    let text = match rx.try_recv() {
                        Ok(text) => text,
                        Err(std::sync::mpsc::TryRecvError::Empty) => continue,
                        Err(std::sync::mpsc::TryRecvError::Disconnected) =>
                            t!("Не удалось собрать отчёт анализа диска.", "The disk analysis report could not be collected.").into(),
                    };
                    KillTimer(hwnd, REPORT_TIMER);
                    if SetWindowTextW(edit, wide(&text).as_ptr()) == 0 { return Err(io::Error::last_os_error()); }
                }
                _ => { TranslateMessage(&msg); DispatchMessageW(&msg); }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_report_keeps_real_amounts_and_preserves_errors() {
        let text = report('D', Ok((3072, 1024)), Ok(vec![Estimate { label: "fixture cache".into(), note: "fixture note", bytes: 1024 }]));
        assert!(text.contains(&human(2048)) && text.contains(&human(1024)));
        assert!(text.contains("fixture cache") && text.contains("fixture note") && text.contains("node_modules"));
        let failed = report('C', Err("capacity error".into()), Err("scan error".into()));
        assert!(failed.contains("capacity error") && failed.contains("scan error"));
        assert!(!failed.contains("fixture cache"));
    }
}
