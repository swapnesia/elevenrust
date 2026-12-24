# Run with powershell -ExecutionPolicy Bypass -File scripts\test-desktop-services.ps1
# Compile the actual setup branch and legacy restore functions against in-memory
# registry and service operations. No installer, payload, UAC or Windows APIs.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$source = (Get-Content "$root\src\install\explorer.rs" -Encoding UTF8 -Raw).Replace("`r`n", "`n")
function Get-RustSection([string]$Start, [string]$End) {
    $from = $source.IndexOf($Start, [StringComparison]::Ordinal)
    if ($from -lt 0) { throw "Missing section start $Start" }
    $to = $source.IndexOf($End, $from, [StringComparison]::Ordinal)
    if ($to -lt 0) { throw "Missing section end $End" }
    $source.Substring($from, $to - $from)
}

$test = @"
#![allow(dead_code)]
#[path="../src/install/explorer/dword_snapshot.rs"] mod dword_snapshot;
#[path="../src/install/explorer/service_state.rs"] mod service_state;
$(Get-RustSection 'use dword_snapshot' 'use service_control')
$(Get-RustSection 'use service_state' 'pub(crate) fn rx_dir')
$(Get-RustSection 'pub(crate) const RX_STATE' 'const AUTO_RESTART_SHELL')
$(Get-RustSection 'const RX_SVCS' 'fn trim_subkey')

macro_rules! tf { (`$ru:literal, `$(`$rest:tt)*) => { format!(`$ru) }; }
thread_local! {
    static DB: std::cell::RefCell<std::collections::HashMap<(String, String), u32>> = Default::default();
}
fn trim_read((key, name): Dword) -> Result<Option<u32>, String> {
    let value = DB.with(|db| db.borrow().get(&(key.into(), name.into())).copied());
    Ok(value.or_else(|| (key != RX_STATE).then_some(2)))
}
fn trim_write((key, name): Dword, value: u32) -> Result<(), String> {
    DB.with(|db| db.borrow_mut().insert((key.into(), name.into()), value));
    Ok(())
}
fn remove_dword(key: Dword) -> Result<(), String> {
    assert_eq!(key, RX_SETUP_PENDING);
    assert_eq!(DB.with(|db| db.borrow_mut().remove(&(key.0.into(), key.1.into()))), Some(1));
    Ok(())
}
fn svc_key(name: &str) -> String { name.into() }
fn change_start(name: &str, mode: u32) -> Result<(), String> { trim_write((name, "Start"), mode) }
fn ensure_state(name: &str, state: ServiceState) -> Result<(), String> { trim_write((name, "State"), state as u32) }
fn is_stopped(name: &str) -> Result<bool, String> { Ok(trim_read((name, "State"))? == Some(1)) }

$(Get-RustSection 'fn saved_service_state' 'mod folder_backup')

#[test]
fn clean_setup() -> Result<(), String> {
    let first_setup = true;
    trim_write(RX_SETUP_PENDING, 1)?;
    $(Get-RustSection "if first_setup {`n" '// the bar')
    assert!(DB.with(|db| db.borrow().is_empty()), "unexpected registry or service changes");
    Ok(())
}

#[test]
fn missing_snapshots_leave_services_untouched() -> Result<(), String> {
    restore_service_trim()?;
    assert!(DB.with(|db| db.borrow().is_empty()));
    Ok(())
}

#[test]
fn restores_only_legacy_snapshots() -> Result<(), String> {
    trim_write((RX_STATE, "DoSvc"), 3)?;
    trim_write((RX_STATE, "InventorySvc"), 3)?;
    trim_write((RX_STATE, "InventorySvcState"), 4)?;
    trim_write((RX_STATE, "SvcHostSplitThresholdInKB"), 0x380000)?;
    restore_service_trim()?;
    assert_eq!(trim_read(("DoSvc", "Start"))?, Some(3));
    assert_eq!(trim_read(("InventorySvc", "Start"))?, Some(3));
    assert_eq!(trim_read(("InventorySvc", "State"))?, Some(4));
    assert_eq!(trim_read((SPLIT_KEY, SPLIT_VALUE))?, Some(0x380000));
    assert_eq!(DB.with(|db| db.borrow().len()), 8);
    Ok(())
}
"@
New-Item -ItemType Directory -Force -Path "$root\target" | Out-Null
$file = "$root\target\desktop_services_$PID"
try {
    Set-Content -LiteralPath "$file.rs" -Value $test -Encoding UTF8
    rustc --edition 2024 --test "$file.rs" -o "$file.exe"
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    & "$file.exe"
    exit $LASTEXITCODE
} finally {
    Remove-Item -LiteralPath "$file.rs","$file.exe","$file.pdb" -ErrorAction SilentlyContinue
}
