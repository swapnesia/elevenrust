//! The desktop's interactive Command Prompt. Explicit executables and scripts still use native Windows associations.
use std::{
    ffi::OsString,
    fs::{File, OpenOptions},
    io,
    os::windows::{ffi::{OsStrExt, OsStringExt}, io::AsRawHandle},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use windows_sys::Win32::{
    Foundation::HANDLE,
    System::{Com::CoTaskMemFree, Console::*, SystemInformation::GetSystemDirectoryW},
    UI::Shell::{FOLDERID_Profile, FOLDERID_ProgramFiles, SHGetKnownFolderPath},
};

pub fn interactive_alias(program: &str, args: &str, admin: bool) -> bool {
    !admin && args.is_empty() && program.eq_ignore_ascii_case("cmd")
}

fn folder(id: &windows_sys::core::GUID) -> Option<PathBuf> {
    let mut p = std::ptr::null_mut();
    if unsafe { SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut p) } < 0 || p.is_null() {
        return None;
    }
    let path = unsafe {
        let len = (0..).take_while(|i| *p.add(*i) != 0).count();
        PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(p, len)))
    };
    unsafe { CoTaskMemFree(p.cast()) };
    Some(path)
}

/// The optional installed component; never resolve from PATH or the selected folder.
pub fn open_installed(dir: Option<&Path>) -> bool {
    let Some(root) = folder(&FOLDERID_ProgramFiles) else { return false };
    let exe = root.join(r"wintools\wintools.exe");
    if !supports_terminal(&exe) { return false; }
    match dir {
        Some(dir) => dir.is_absolute() && dir.to_str().is_some_and(|s| crate::launch::executable_args(&exe, &["terminal", s])),
        None => crate::launch::executable_args(&exe, &["terminal"]),
    }
}

/// Query the installed PE as resource data. An older Accessories binary has no terminal mode;
/// its mere presence is not a capability signal during a mixed-version update.
fn supports_terminal(exe: &Path) -> bool {
    use windows_sys::Win32::{Foundation::FreeLibrary, System::LibraryLoader::{FindResourceW, LoadLibraryExW, LOAD_LIBRARY_AS_DATAFILE, LOAD_LIBRARY_AS_IMAGE_RESOURCE}};
    let file: Vec<_> = exe.as_os_str().encode_wide().chain([0]).collect();
    unsafe {
        let m = LoadLibraryExW(file.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE);
        if m.is_null() { return false; }
        // Resource 4401 / RT_RCDATA is introduced together with the interactive terminal mode.
        let yes = !FindResourceW(m, 4401usize as *const u16, 10usize as *const u16).is_null();
        FreeLibrary(m);
        yes
    }
}

fn system_cmd() -> io::Result<PathBuf> {
    let mut buf = [0u16; 32768];
    let len = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if len == 0 || len >= buf.len() { return Err(io::Error::last_os_error()); }
    Ok(PathBuf::from(OsString::from_wide(&buf[..len])).join("cmd.exe"))
}

fn session_command(exe: &Path, dir: Option<&Path>) -> Command {
    let mut cmd = Command::new(exe);
    // This is constant: never put a selected directory, localized string or user data in /k.
    cmd.args(["/d", "/k", "title ElevenRust Terminal"]);
    if let Some(d) = dir { cmd.current_dir(d); }
    cmd
}

fn ansi_accent(c: u32) -> String {
    format!("\x1b[38;2;{};{};{}m", c & 255, c >> 8 & 255, c >> 16 & 255)
}

fn write_heading(output: &File) {
    let label = crate::t!("Командная строка", "Command Prompt", ja: "コマンド プロンプト", pt: "Prompt de Comando", zh: "命令提示符", cs: "Příkazový řádek", es: "Símbolo del sistema", de: "Eingabeaufforderung", fr: "Invite de commandes", tr: "Komut İstemi", tw: "命令提示字元", ko: "명령 프롬프트");
    let h = output.as_raw_handle() as HANDLE;
    let mut mode = 0;
    let vt = unsafe { GetConsoleMode(h, &mut mode) != 0 &&
        SetConsoleMode(h, mode | ENABLE_PROCESSED_OUTPUT | ENABLE_VIRTUAL_TERMINAL_PROCESSING) != 0 };
    let heading = if vt {
        format!("\r\n  {}ElevenRust\x1b[0m  /  {label}\r\n\r\n", ansi_accent(crate::style::pal().accent))
    } else { format!("\r\n  ElevenRust  /  {label}\r\n\r\n") };
    let text: Vec<_> = heading.encode_utf16().collect();
    let mut n = 0;
    unsafe {
        WriteConsoleW(h, text.as_ptr(), text.len() as u32, &mut n, std::ptr::null());
        if vt { SetConsoleMode(h, mode); }
    }
}

/// Only call this in the dedicated, short-lived GUI process, never in an existing desktop window.
/// The foreground shell owns its console directly; no line parser, pipes, elevated launch, or polling.
pub fn run(dir: Option<&Path>) -> io::Result<()> {
    if crate::proc::elevated() {
        return Err(io::Error::from(io::ErrorKind::PermissionDenied));
    }
    let home;
    let cwd = match dir {
        Some(d) if d.is_absolute() && d.is_dir() => Some(d),
        Some(_) => return Err(io::Error::from(io::ErrorKind::InvalidInput)),
        None => { home = folder(&FOLDERID_Profile); home.as_deref() }
    };
    let mut shell = session_command(&system_cmd()?, cwd);
    if unsafe { AllocConsole() } == 0 { return Err(io::Error::last_os_error()); }
    let title: Vec<_> = "ElevenRust Terminal\0".encode_utf16().collect();
    unsafe { SetConsoleTitleW(title.as_ptr()); }
    let input = OpenOptions::new().read(true).write(true).open(r"\\.\CONIN$")?;
    let output = OpenOptions::new().read(true).write(true).open(r"\\.\CONOUT$")?;
    write_heading(&output);
    let error = output.try_clone()?;
    shell.stdin(Stdio::from(input)).stdout(Stdio::from(output)).stderr(Stdio::from(error)).spawn()?;
    Ok(())
}

#[cfg(test)]
mod tests;
