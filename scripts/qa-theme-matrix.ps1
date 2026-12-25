# Real component painters into memory DCs: never start the installer, shell, or an application window.
param([Parameter(Mandatory)][string]$OutputDir, [string]$SettingsTest, [string]$TopbarTest)
$ErrorActionPreference = 'Stop'
if (Test-Path -LiteralPath $OutputDir) { throw 'Use a new empty output-directory name, not an existing folder.' }
$out = [IO.Directory]::CreateDirectory($OutputDir).FullName
$root = (Resolve-Path "$PSScriptRoot\..").Path
if (!$SettingsTest -or !$TopbarTest) {
    Push-Location $root
    try {
        $built = cargo test --offline --locked --no-run --message-format=json -p rust-settings -p topbar --bin rust-settings --bin topbar
        if ($LASTEXITCODE) {throw "Could not build test binaries ($LASTEXITCODE)"}
        foreach($s in $built) {
            $m = $s | ConvertFrom-Json
            if ($m.reason -ne 'compiler-artifact' -or !$m.profile.test -or !$m.executable) {continue}
            if ($m.target.name -eq 'topbar') {$TopbarTest=$m.executable}
            if ($m.target.name -eq 'rust-settings') {$SettingsTest=$m.executable}
        }
    } finally { Pop-Location }
}
if (!$SettingsTest -or !$TopbarTest) {throw 'Missing native test binary'}
Add-Type -AssemblyName System.Drawing
$names = @('ProgramData','APPDATA','LOCALAPPDATA','WINRUST_STYLE','ELEVENRUST_THEME_QA')
$old = @{}; foreach($n in $names){$old[$n]=[Environment]::GetEnvironmentVariable($n,'Process')}
try {
    Remove-Item Env:WINRUST_STYLE -ErrorAction SilentlyContinue
    foreach ($mode in 'light','dark') {
        foreach ($color in '0078D4','000000','FFFFFF','FFF400','6730E5','07867A') {
            $case = [IO.Directory]::CreateDirectory("$out\$mode-$color").FullName
            $env:ELEVENRUST_THEME_QA = $case
            foreach ($n in 'ProgramData','APPDATA','LOCALAPPDATA') {
                $data = [IO.Directory]::CreateDirectory("$case\$n\WinRust")
                [Environment]::SetEnvironmentVariable($n,$data.Parent.FullName,'Process')
            }
            [IO.File]::WriteAllText("$case\fixture-marker",'ElevenRust native theme proof')
            [IO.File]::WriteAllText("$env:LOCALAPPDATA\WinRust\appearance.txt","mode=$mode`naccent=#$color`n")
            foreach($spec in @(@($SettingsTest,'applied_settings_painter_matrix'),@($TopbarTest,'applied_start_painter_matrix'))) {
                $stdout="$case\$($spec[1]).txt"; $stderr="$case\$($spec[1])-stderr.txt"
                $proc=Start-Process -FilePath $spec[0] -ArgumentList @($spec[1],'--ignored','--test-threads=1') -WindowStyle Hidden -PassThru -Wait -RedirectStandardOutput $stdout -RedirectStandardError $stderr
                $report=[IO.File]::ReadAllText($stdout)
                if ($proc.ExitCode -ne 0 -or $report -notmatch '1 passed') {throw "Failed $mode $color $($spec[1]): $report $([IO.File]::ReadAllText($stderr))"}
            }
            foreach ($bmp in Get-ChildItem -LiteralPath $case -Filter '*.bmp' -File) {
                $dest = [IO.Path]::ChangeExtension($bmp.FullName,'.png')
                $img = [Drawing.Image]::FromFile($bmp.FullName)
                try {$img.Save($dest,[Drawing.Imaging.ImageFormat]::Png)} finally {$img.Dispose()}
                if (!(Test-Path -LiteralPath $dest)) {throw 'PNG unavailable'}
                # This exact single BMP was generated under our fresh case directory.
                [IO.File]::Delete($bmp.FullName)
            }
            Write-Output "$mode #$color : native Settings and Start passed"
        }
    }
} finally {foreach($n in $names){if($null -eq $old[$n]){Remove-Item "Env:$n" -ErrorAction SilentlyContinue}else{[Environment]::SetEnvironmentVariable($n,$old[$n],'Process')}}}
