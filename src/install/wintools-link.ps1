param($Exe, $Tool, $Icon, $Preferred, [string[]]$Names, [bool]$Remove, [string[]]$LegacyNames = @())
$ErrorActionPreference = 'Stop'
$sh = New-Object -ComObject WScript.Shell
function Owns-Link($path) {
    if (!(Test-Path -LiteralPath $path -PathType Leaf)) { return $false }
    if ((Get-Item -LiteralPath $path -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) { return $false }
    # Some system code pages cannot represent localized names; inspect a copy.
    $probe = Join-Path ([IO.Path]::GetDirectoryName($path)) ([guid]::NewGuid().ToString('N') + '.lnk')
    [IO.File]::Copy($path, $probe)
    try {
        $link = $sh.CreateShortcut($probe)
        return ($link.TargetPath -eq $Exe -and [string]$link.Arguments -ceq [string]$Tool)
    } finally { [IO.File]::Delete($probe) }
}
$current = @($Names | Select-Object -Unique | Where-Object { Owns-Link $_ })
$old = @($LegacyNames | Select-Object -Unique | Where-Object { Owns-Link $_ })
if ($Remove) {
    foreach ($path in $current + $old) { [IO.File]::Delete($path) }
    return
}
if (!$current.Count) {
    if ($old.Count) {
        # Keeps custom icon/metadata. Move fails on name collision without touching either file.
        [IO.File]::Move($old[0], $Preferred)
    } else {
        $tmp = Join-Path ([IO.Path]::GetDirectoryName($Preferred)) ([guid]::NewGuid().ToString() + '.lnk')
        try {
            $link = $sh.CreateShortcut($tmp)
            $link.TargetPath = $Exe
            $link.Arguments = $Tool
            $link.IconLocation = "$Exe,$Icon"
            $link.Save()
            [IO.File]::Move($tmp, $Preferred)
        } finally { [IO.File]::Delete($tmp) }
    }
}
# Keep a current localized link/pin on a language switch. Only drop stale exact-owned aliases.
foreach ($path in $old) { if (Owns-Link $path) { [IO.File]::Delete($path) } }
