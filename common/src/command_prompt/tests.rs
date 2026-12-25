use super::*;

#[test]
fn only_bare_interactive_cmd_uses_the_desktop_prompt() {
    assert!(interactive_alias("CmD", "", false));
    for (name, args, admin) in [("cmd", "/c echo 1", false), ("cmd", "/k", false), ("cmd", "", true), (r"C:\Windows\System32\cmd.exe", "", false), ("cmd.exe", "", false), ("cmd.bat", "", false)] {
        assert!(!interactive_alias(name, args, admin));
    }
}

#[test]
fn working_directory_is_not_shell_input() {
    let cwd = Path::new(r"C:\Путь\An & dir %PATH% ! ; (a)");
    let app = system_cmd().unwrap();
    assert!(app.is_absolute());
    assert!(!supports_terminal(&app));
    assert_eq!(app.file_name().unwrap(), "cmd.exe");
    let command = session_command(&app, Some(cwd));
    assert_eq!(command.get_current_dir(), Some(cwd));
    assert_eq!(command.get_program(), app.as_os_str());
    assert_eq!(command.get_args().collect::<Vec<_>>(), ["/d", "/k", "title ElevenRust Terminal"]);
}

#[test]
fn tab_accent_uses_rgb_instead_of_windows_bgr() {
    assert_eq!(ansi_accent(0x56_34_12), "\x1b[38;2;18;52;86m");
}
#[test]
fn real_cmd_keeps_state_and_returns_its_own_exit_status() {
    use std::{io::Write, os::windows::process::CommandExt};
    use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
    let dir = std::env::temp_dir().join(format!("elevenrust-cmd-{} & %UNKNOWN_ER% !", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    struct Cleanup(PathBuf);
    impl Drop for Cleanup { fn drop(&mut self) { let _ = std::fs::remove_dir(&self.0); } }
    let _cleanup = Cleanup(dir.clone());
    let mut child = session_command(&system_cmd().unwrap(), Some(&dir))
        .creation_flags(CREATE_NO_WINDOW).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap()
        .write_all(b"@echo off\r\nset ER_CHECK=works\r\necho session-%ER_CHECK%\r\ncd\r\nexit 37\r\n").unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(37));
    let out = String::from_utf8_lossy(&output.stdout);
    assert!(out.lines().any(|l| l.trim()=="session-works"), "{out}");
    assert!(out.lines().any(|l| l.trim_end().ends_with(&*dir.file_name().unwrap().to_string_lossy())), "{out}");
}
