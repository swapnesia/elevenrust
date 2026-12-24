//! Scheduled tasks through the Task Scheduler COM API (ITaskService): no hidden PowerShell or schtasks.exe children,
//! which antivirus heuristics read as malware persistence (#519, #546, #603).
use std::path::Path;
use windows::Win32::Foundation::{VARIANT_FALSE, VARIANT_TRUE};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::System::TaskScheduler::{ITaskFolder, ITaskService, TASK_CREATE_OR_UPDATE, TASK_LOGON_INTERACTIVE_TOKEN, TASK_LOGON_SERVICE_ACCOUNT, TaskScheduler};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::System::TaskScheduler::{IExecAction, ILogonTrigger, IRegisteredTask, TASK_ACTION_EXEC, TASK_ACTION_TYPE, TASK_LOGON_TYPE, TASK_RUNLEVEL_HIGHEST, TASK_RUNLEVEL_LUA, TASK_RUNLEVEL_TYPE, TASK_TRIGGER_LOGON, TASK_TRIGGER_TYPE2};
use windows::core::{BSTR, HRESULT, Interface};

/// When a task starts.
#[derive(Clone, Copy, PartialEq)]
pub enum When {
    /// At the user's sign-in.
    Logon,
    /// Only when something runs it (rtaskmgr re-launching itself elevated): parallel instances allowed.
    OnDemand,
    /// 5 minutes after boot and daily around noon, only with a network (the SYSTEM auto-updater).
    BootAndDaily,
}

/// Who it runs as: a user's SID with their interactive token, or None for SYSTEM.
pub struct Task<'a> {
    pub name: &'a str,
    pub exe: &'a Path,
    pub args: &'a str,
    pub user: Option<&'a str>,
    pub highest: bool,
    pub when: When,
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

impl Task<'_> {
    /// The task definition. Normal priority (4): the default 7 gives every child Low I/O priority (#486).
    pub fn xml(&self) -> String {
        let user = self.user.map(esc);
        let triggers = match (self.when, &user) {
            (When::Logon, Some(u)) => format!("<LogonTrigger><UserId>{u}</UserId></LogonTrigger>"),
            (When::Logon, None) => "<LogonTrigger/>".into(),
            (When::OnDemand, _) => String::new(),
            (When::BootAndDaily, _) => "<BootTrigger><Delay>PT5M</Delay></BootTrigger><CalendarTrigger><StartBoundary>2000-01-01T12:00:00</StartBoundary><RandomDelay>PT4H</RandomDelay><ScheduleByDay><DaysInterval>1</DaysInterval></ScheduleByDay></CalendarTrigger>".into(),
        };
        let principal = match &user {
            Some(u) => format!("<UserId>{u}</UserId><LogonType>InteractiveToken</LogonType>"),
            // no LogonType: the XML schema has no ServiceAccount value, Task Scheduler rejects it (0x80041318)
            None => "<UserId>S-1-5-18</UserId>".into(),
        };
        let level = if self.highest { "HighestAvailable" } else { "LeastPrivilege" };
        let (instances, limit, extra) = match self.when {
            When::OnDemand => ("Parallel", "PT0S", ""),
            When::Logon => ("IgnoreNew", "PT0S", ""),
            When::BootAndDaily => ("IgnoreNew", "PT30M", "<StartWhenAvailable>true</StartWhenAvailable><RunOnlyIfNetworkAvailable>true</RunOnlyIfNetworkAvailable>"),
        };
        let args = if self.args.is_empty() { String::new() } else { format!("<Arguments>{}</Arguments>", esc(self.args)) };
        format!(
            r#"<?xml version="1.0" encoding="UTF-16"?><Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task"><Triggers>{triggers}</Triggers><Principals><Principal id="Author">{principal}<RunLevel>{level}</RunLevel></Principal></Principals><Settings><MultipleInstancesPolicy>{instances}</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><ExecutionTimeLimit>{limit}</ExecutionTimeLimit><Priority>4</Priority>{extra}</Settings><Actions Context="Author"><Exec><Command>{}</Command>{args}</Exec></Actions></Task>"#,
            esc(&self.exe.to_string_lossy())
        )
    }

    /// Creates or replaces the task in the root folder.
    pub fn register(&self) -> Result<(), String> {
        let logon = if self.user.is_some() { TASK_LOGON_INTERACTIVE_TOKEN } else { TASK_LOGON_SERVICE_ACCOUNT };
        let v = VARIANT::default();
        unsafe { root()?.RegisterTask(&BSTR::from(self.name), &BSTR::from(self.xml()), TASK_CREATE_OR_UPDATE.0, &v, &v, logon, &v) }
            .map(|_| ())
            .map_err(|e| format!("task {}: {e}", self.name))
    }
}

fn root() -> Result<ITaskFolder, String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED); // already initialized on this thread (either model) is fine
        let s: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER).map_err(|e| e.to_string())?;
        let v = VARIANT::default();
        s.Connect(&v, &v, &v, &v).map_err(|e| e.to_string())?;
        s.GetFolder(&BSTR::from("\\")).map_err(|e| e.to_string())
    }
}

/// Starts a registered task now.
pub fn run(name: &str) -> Result<(), String> {
    unsafe { root()?.GetTask(&BSTR::from(name)).and_then(|t| t.Run(&VARIANT::default())) }.map(|_| ()).map_err(|e| format!("task {name}: {e}"))
}

/// Removes a task; a missing one is not an error worth reporting (callers ignore the result).
pub fn delete(name: &str) -> Result<(), String> {
    unsafe { root()?.DeleteTask(&BSTR::from(name), 0) }.map_err(|e| format!("task {name}: {e}"))
}

/// Inspect the known root task names without deleting anything or claiming ownership.
pub fn desktop_task_present(name: &str) -> Result<bool, String> {
    if !desktop_task_name(name) {
        return Err(format!("task {name}: unknown ElevenRust desktop task name"));
    }
    let folder = root().map_err(|e| format!("task {name}: {e}"))?;
    match unsafe { folder.GetTask(&BSTR::from(name)) } {
        Ok(_) => Ok(true),
        Err(e) if task_missing(e.code()) => Ok(false),
        Err(e) => Err(format!("task {name}: could not read task: {e}")),
    }
}

fn desktop_task_name(name: &str) -> bool {
    matches!(name, "topbar" | "reshell" | "rs-overlay")
}

fn task_missing(error: HRESULT) -> bool {
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND};
    error == HRESULT::from_win32(ERROR_FILE_NOT_FOUND.0) || error == HRESULT::from_win32(ERROR_PATH_NOT_FOUND.0)
}

fn desktop_target(expected: &Task<'_>, principal: &str, trigger_user: &str, path: &str, args: &str, resolve_sid: impl Fn(&str) -> Option<String>) -> bool {
    expected.user.is_some_and(|sid| {
        let owner_matches = |user: &str| !user.is_empty() && !user.contains('\0')
            && (user.eq_ignore_ascii_case(sid) || resolve_sid(user).as_deref() == Some(sid));
        owner_matches(principal) && owner_matches(trigger_user)
    }) && path.eq_ignore_ascii_case(&expected.exe.to_string_lossy()) && args == expected.args
}

fn matches_desktop_logon(task: &IRegisteredTask, expected: &Task<'_>, resolve_sid: impl Fn(&str) -> Option<String>) -> windows::core::Result<bool> {
    let (mut principal_id, mut trigger_id, mut path, mut args) = (BSTR::new(), BSTR::new(), BSTR::new(), BSTR::new());
    unsafe {
        let def = task.Definition()?;
        let principal = def.Principal()?;
        let mut logon = TASK_LOGON_TYPE::default();
        let mut level = TASK_RUNLEVEL_TYPE::default();
        principal.LogonType(&mut logon)?;
        principal.RunLevel(&mut level)?;
        if logon != TASK_LOGON_INTERACTIVE_TOKEN || level != if expected.highest { TASK_RUNLEVEL_HIGHEST } else { TASK_RUNLEVEL_LUA } {
            return Ok(false);
        }
        principal.UserId(&mut principal_id)?;
        let (triggers, actions) = (def.Triggers()?, def.Actions()?);
        let (mut ntriggers, mut nactions) = (0, 0);
        triggers.Count(&mut ntriggers)?;
        actions.Count(&mut nactions)?;
        if ntriggers != 1 || nactions != 1 {
            return Ok(false);
        }
        let (trigger, action) = (triggers.get_Item(1)?, actions.get_Item(1)?);
        let mut trigger_type = TASK_TRIGGER_TYPE2::default();
        let mut action_type = TASK_ACTION_TYPE::default();
        trigger.Type(&mut trigger_type)?;
        action.Type(&mut action_type)?;
        if trigger_type != TASK_TRIGGER_LOGON || action_type != TASK_ACTION_EXEC {
            return Ok(false);
        }
        trigger.cast::<ILogonTrigger>()?.UserId(&mut trigger_id)?;
        let action = action.cast::<IExecAction>()?;
        action.Path(&mut path)?;
        action.Arguments(&mut args)?;
    }
    Ok(desktop_target(expected, &principal_id.to_string(), &trigger_id.to_string(), &path.to_string(), &args.to_string(), resolve_sid))
}

/// The named root task must still match the desktop task installed for this user. Verify that it is gone afterward.
pub fn delete_desktop_logon(expected: &Task<'_>, resolve_sid: impl Fn(&str) -> Option<String>) -> Result<(), String> {
    let name = expected.name;
    if expected.when != When::Logon || expected.user.is_none() || !desktop_task_name(name) || !expected.exe.is_absolute() {
        return Err(format!("task {name}: not an ElevenRust desktop logon task"));
    }
    let folder = root().map_err(|e| format!("task {name}: {e}"))?;
    let path = BSTR::from(name);
    let task = match unsafe { folder.GetTask(&path) } {
        Ok(task) => task,
        Err(e) if task_missing(e.code()) => return Ok(()),
        Err(e) => return Err(format!("task {name}: could not read task: {e}")),
    };
    if !matches_desktop_logon(&task, expected, resolve_sid).map_err(|e| format!("task {name}: could not check definition: {e}"))? {
        return Err(format!("task {name}: owner or definition differs from ElevenRust; left untouched"));
    }
    if let Err(e) = unsafe { folder.DeleteTask(&path, 0) } {
        if !task_missing(e.code()) {
            return Err(format!("task {name}: could not remove task: {e}"));
        }
    }
    match unsafe { folder.GetTask(&path) } {
        Err(e) if task_missing(e.code()) => Ok(()),
        Err(e) => Err(format!("task {name}: could not verify removal: {e}")),
        Ok(_) => Err(format!("task {name}: still exists after removal")),
    }
}

/// Enables or disables a task without changing its definition.
pub fn set_enabled(name: &str, on: bool) -> Result<(), String> {
    unsafe { root()?.GetTask(&BSTR::from(name)).and_then(|t| t.SetEnabled(if on { VARIANT_TRUE } else { VARIANT_FALSE })) }.map_err(|e| format!("task {name}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xml_escapes_and_picks_the_settings() {
        let t = Task { name: "x", exe: Path::new(r"C:\A & B\x.exe"), args: "--overlay", user: Some("S-1-5-21-1"), highest: false, when: When::Logon };
        let x = t.xml();
        assert!(x.contains(r"<Command>C:\A &amp; B\x.exe</Command><Arguments>--overlay</Arguments>"));
        assert!(x.contains("<LogonTrigger><UserId>S-1-5-21-1</UserId></LogonTrigger>"));
        assert!(x.contains("<LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel>"));
        assert!(x.contains("<Priority>4</Priority>"));
        let u = Task { name: "u", exe: Path::new(r"C:\u.exe"), args: "", user: None, highest: true, when: When::BootAndDaily }.xml();
        assert!(u.contains("<UserId>S-1-5-18</UserId><RunLevel>HighestAvailable</RunLevel>"));
        assert!(u.contains("<RunOnlyIfNetworkAvailable>true</RunOnlyIfNetworkAvailable>") && !u.contains("<Arguments>"));
        let d = Task { name: "d", exe: Path::new(r"C:\d.exe"), args: "", user: Some("S-1-5-21-1"), highest: true, when: When::OnDemand }.xml();
        assert!(d.contains("<Triggers></Triggers>") && d.contains("<MultipleInstancesPolicy>Parallel</MultipleInstancesPolicy>"));
    }

    #[test]
    fn desktop_task_must_match_both_users_and_exact_action() {
        let sid = "S-1-5-21-1";
        let expected = Task { name: "rs-overlay", exe: Path::new(r"C:\Program Files\RustExplorer\rs-shell.exe"),
            args: "--overlay", user: Some(sid), highest: false, when: When::Logon };
        let path = r"c:\program files\rustexplorer\rs-shell.exe";
        let resolve_sid = |s: &str| (s == r"Domain\User").then(|| sid.to_owned());
        assert!(desktop_target(&expected, sid, r"Domain\User", path, "--overlay", resolve_sid));
        assert!(!desktop_target(&expected, "S-1-5-18", sid, path, "--overlay", resolve_sid));
        assert!(!desktop_target(&expected, sid, "", path, "--overlay", resolve_sid));
        assert!(!desktop_target(&expected, sid, sid, path, "--overlay --extra", resolve_sid));
        assert!(!desktop_target(&expected, sid, sid, r"C:\Temp\rs-shell.exe", "--overlay", resolve_sid));
    }

    #[test]
    fn missing_task_does_not_include_denied_or_scheduler_failure() {
        assert!(task_missing(HRESULT::from_win32(2)));
        assert!(task_missing(HRESULT::from_win32(3)));
        assert!(!task_missing(HRESULT::from_win32(5)));
        assert!(!task_missing(HRESULT::from_win32(1722)));
    }
}
