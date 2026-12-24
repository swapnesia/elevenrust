# The Windows COM handler reads only .lnk fixtures in a new temporary directory.
$ErrorActionPreference = 'Stop'
$dir = Join-Path ([IO.Path]::GetTempPath()) ('elevenrust-links-' + [guid]::NewGuid().ToString('N'))
[void][IO.Directory]::CreateDirectory($dir)
$handler = Join-Path $PSScriptRoot '..\src\install\wintools-link.ps1'
$sh = New-Object -ComObject WScript.Shell
$exe = Join-Path $dir 'rust-settings.exe'
$old = Join-Path $dir 'WinRust Settings.lnk'
$new = Join-Path $dir 'ElevenRust Settings.lnk'
$alt = Join-Path $dir 'WinRust Localized.lnk'
function Fixture($path, $target, $arg) {
    $l = $sh.CreateShortcut($path); $l.TargetPath = $target; $l.Arguments = $arg
    $l.Description = 'custom pin metadata'; $l.Save()
}
function Sync([bool]$remove) { & $handler $exe '' 0 $new @($new) $remove @($old, $alt) }
function Must($cond, $reason) { if (!$cond) {throw $reason} }
try {
    Fixture $old $exe ''
    $hash = (Get-FileHash -LiteralPath $old).Hash
    Sync $false
    Must ((Test-Path -LiteralPath $new) -and !(Test-Path -LiteralPath $old)) 'Upgrade must move the exact Settings shortcut'
    Must ((Get-FileHash -LiteralPath $new).Hash -eq $hash) 'Upgrade lost custom link metadata'
    Fixture $old $exe ''
    Fixture $alt $exe '--other'
    Sync $false
    Must (!(Test-Path -LiteralPath $old) -and (Test-Path -LiteralPath $alt)) 'Duplicate cleanup must check arguments'
    Sync $true
    Must (!(Test-Path -LiteralPath $new) -and (Test-Path -LiteralPath $alt)) 'Uninstall removed a third party link'
    Fixture $old $exe ''
    Fixture $new (Join-Path $dir 'other.exe') ''
    $conflict = $false
    try { Sync $false } catch { $conflict = $true }
    Must ($conflict -and (Test-Path -LiteralPath $old)) 'Name conflict must preserve prior working shortcut'
    Sync $true
    Must ((Test-Path -LiteralPath $new) -and (Test-Path -LiteralPath $alt) -and !(Test-Path -LiteralPath $old)) 'Uninstall must verify legacy and current shortcuts'
    'Settings shortcut migration, collisions, idempotence and uninstall: passed'
} finally {
    foreach ($file in @($old,$new,$alt)) { [IO.File]::Delete($file) }
    [IO.Directory]::Delete($dir)
}
