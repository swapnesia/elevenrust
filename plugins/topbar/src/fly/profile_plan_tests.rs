use super::*;

#[test]
fn rejects_non_apps_and_shell_hosts() {
    for invalid in [
        r"Tools\App.exe", r"\\server\apps\App.exe", r"\\?\C:\Apps\App.exe", "C:App.exe",
        r"C:\Apps\launch.cmd", r"C:\Apps\a.exe:stream.exe", r"C:\Apps\script.lnk",
        r"C:\Windows\System32\CMD.EXE", r"C:\Tools\pwsh.exe", r"C:\Tools\Desk\..\tool.exe",
        r#"C:\Apps\a"b.exe"#,
    ] {
        assert!(!candidate(invalid), "{invalid}");
    }
    assert!(candidate(r"C:\Program Files\Image Tool\Image Tool.exe"));
    assert!(candidate(r"D:/Éditeur/Calc.EXE"));
}

#[test]
fn already_running_and_duplicate_targets_do_not_launch() {
    let plan = plan(
        [
            Some(r"C:\Work\already open.exe".into()),
            Some(r"C:\Work\Drawing.exe".into()),
            Some(r"c:\work\DRAWING.exe".into()),
            Some("C:/Work/Drawing.exe".into()),
            Some(r"D:\Work\Drawing.exe".into()),
            None,
        ],
        |path| path.eq_ignore_ascii_case(r"C:\Work\already open.exe"),
    );
    assert_eq!(plan.start, [r"C:\Work\Drawing.exe", r"D:\Work\Drawing.exe"]);
    assert_eq!(plan.running, 1);
    assert_eq!(plan.unsupported, 1);
}
