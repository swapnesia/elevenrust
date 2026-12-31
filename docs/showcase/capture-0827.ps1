# Only for the ephemeral GitHub-hosted Windows runner. No shell or installer.
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') { throw 'Hosted runner only' }
$dir = Join-Path $env:RUNNER_TEMP 'ER-Gallery'
$dest = Join-Path $env:GITHUB_WORKSPACE 'captures'
$fixture = Join-Path $dir 'Studio'
New-Item -ItemType Directory -Path $dir,$dest,$fixture | Out-Null
$release = Join-Path $dir 'package.bin'
Invoke-WebRequest -Uri 'https://github.com/swapnesia/elevenrust/releases/download/v0.8.27/ElevenRust.exe' -OutFile $release
if ((Get-FileHash $release).Hash -ne 'bcb191f2d8f612698921f828698e13f756edff7bccc84894d6be6c554dd4868e') { throw 'Unrecognized release' }
$bytes = [IO.File]::ReadAllBytes($release)
$size = [BitConverter]::ToInt32($bytes, $bytes.Length - 20)
$index = [Text.Encoding]::ASCII.GetString($bytes, $bytes.Length - 20 - $size, $size)
foreach ($row in $index.Split([char]10)) {
    $name,$offset,$count,$hash = $row.Split([char]9)
    if ($name -notin @('rust-settings.exe','rust-explorer.exe','photoview.exe','wintools.exe')) { continue }
    $output = Join-Path $dir $name
    $stream = [IO.File]::Create($output)
    try { $stream.Write($bytes,[int]$offset,[int]$count) } finally { $stream.Dispose() }
    if ((Get-FileHash $output).Hash -ne $hash) { throw 'Component mismatch' }
}
$wall = Join-Path $env:GITHUB_WORKSPACE 'assets\elevenrust-wallpapers'
$names = @('Silk Current','Paper Magnolia','Pearl Chamber','Portico','Stillwater','Kingfisher')
for ($n=0;$n -lt 6;$n++) {
    Copy-Item (Join-Path $wall ('{0:00}.jpg' -f ($n+1))) (Join-Path $fixture ($names[$n] + '.jpg'))
}
$note = Join-Path $fixture 'Field notes.txt'
@'
STUDIO   /   Winter light

01   Silk Current      Midnight blue
02   Paper Magnolia    Rose
03   Pearl Chamber     Sea glass
04   Portico           Violet
05   Stillwater        Dusk
06   Kingfisher        Glacier

Prints: 3840 x 2160
'@ | Set-Content -Encoding utf8 $note
Add-Type -AssemblyName System.Drawing
Add-Type 'using System; using System.Runtime.InteropServices; public static class CaptureER {
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L,T,R,B; }
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h,out RECT r);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h,IntPtr dc,uint flags);
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h,IntPtr after,int x,int y,int w,int height,uint flags);
}'
[void][CaptureER]::SetProcessDPIAware()
function Capture([string]$app,[string]$label,[string[]]$arguments,[int]$width,[int]$height) {
    $opt=@{FilePath=(Join-Path $dir $app);WorkingDirectory=$dir;PassThru=$true}
    if ($arguments.Count) { $opt.ArgumentList=$arguments }
    $proc=Start-Process @opt
    try {
        for ($j=0; $j -lt 80 -and ($proc.MainWindowHandle -eq [IntPtr]::Zero); $j++) {
            Start-Sleep -Milliseconds 100
            $proc.Refresh()
            if ($proc.HasExited) { throw "Window not available for $label" }
        }
        $hw=$proc.MainWindowHandle
        if ($hw -eq [IntPtr]::Zero) { throw "No visible window: $label" }
        Start-Sleep -Milliseconds 300
        $proc.Refresh()
        $hw=$proc.MainWindowHandle
        Write-Host "$label handle $hw"
        [void][CaptureER]::SetWindowPos($hw,[IntPtr]::Zero,18,18,$width,$height,0x14)
        Start-Sleep -Milliseconds 1500
        $r=New-Object CaptureER+RECT
        if (![CaptureER]::GetWindowRect($hw,[ref]$r)) { throw "No dimensions for $label" }
        $bitmap=[Drawing.Bitmap]::new(($r.R-$r.L),($r.B-$r.T),[Drawing.Imaging.PixelFormat]::Format24bppRgb)
        $g=[Drawing.Graphics]::FromImage($bitmap)
        try {
            $dc=$g.GetHdc()
            try { if (![CaptureER]::PrintWindow($hw,$dc,2)) { throw 'PrintWindow failed' } }
            finally { $g.ReleaseHdc($dc) }
            Write-Host "$label $($bitmap.Width) by $($bitmap.Height)"
            $bitmap.Save((Join-Path $dest "$label.png"),[Drawing.Imaging.ImageFormat]::Png)
        } finally { $g.Dispose(); $bitmap.Dispose() }
    } finally { if (!$proc.HasExited) { Stop-Process -Id $proc.Id } }
}
$env:ProgramData = Join-Path $dir 'Public'
New-Item -ItemType Directory -Path "$env:ProgramData\WinRust"|Out-Null
'en'|Set-Content "$env:ProgramData\WinRust\lang.txt" -Encoding ascii
foreach($mode in @('dark','light')){
    $env:APPDATA = Join-Path $dir "$mode\Roaming"
    $env:LOCALAPPDATA = Join-Path $dir "$mode\Local"
    New-Item -ItemType Directory -Path "$env:LOCALAPPDATA\WinRust","$env:APPDATA\WinRust" -Force|Out-Null
    @("mode=$mode","accent=#2681FF")|Set-Content "$env:LOCALAPPDATA\WinRust\appearance.txt" -Encoding ascii
    try {Capture 'rust-settings.exe' "$mode-settings" @() 986 690} catch {Write-Warning $_}
    try {Capture 'rust-explorer.exe' "$mode-files" @('--new-window',$fixture) 1100 696} catch {Write-Warning $_}
    try {Capture 'wintools.exe' "$mode-calc" @('calc') 500 640} catch {Write-Warning $_}
    try {Capture 'wintools.exe' "$mode-notes" @('notepad',('"'+$note+'"')) 662 520} catch {Write-Warning $_}
    $pic=if($mode -eq 'dark'){'Silk Current.jpg'}else{'Kingfisher.jpg'}
    try {Capture 'photoview.exe' "$mode-photo" @(('"'+(Join-Path $fixture $pic)+'"')) 1060 680} catch {Write-Warning $_}
}
