# Builds every plugin and copies the exes listed in payload.txt into payload\. No admin needed.
#   powershell -ExecutionPolicy Bypass -File scripts\build-plugins.ps1
# cargo only rebuilds what changed, so this is also the fast path after editing one plugin.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
. "$PSScriptRoot\release-artifacts.ps1"
$workspace = Get-ReleaseBinaries $root @('--workspace', '--exclude', 'plugin-launcher')
$search = Get-ReleaseBinaries "$root\plugins\rust-search" @() # outside the workspace (needs panic = unwind)
$binaries = $workspace + $search # duplicate filenames across workspaces are ambiguous
New-Item -ItemType Directory -Force "$root\payload" | Out-Null
foreach ($l in Get-Content "$root\payload.txt") {
    if ($l -match '^\s*(#|$)') { continue }
    $name, $src = $l -split '=', 2
    $bin = [IO.Path]::GetFileName($src.Trim())
    if (!$binaries.ContainsKey($bin)) { throw "No release build artifact for $bin" }
    Copy-Item -LiteralPath $binaries[$bin] -Destination (Join-Path "$root\payload" $name.Trim()) -Force
}
Write-Host "payload\ refreshed"
