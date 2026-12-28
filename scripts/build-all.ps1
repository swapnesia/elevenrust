# Full build: every plugin into payload\, then the launcher with all of them embedded (one self-contained exe).
#   powershell -ExecutionPolicy Bypass -File scripts\build-all.ps1
# Close a running plugin-launcher.exe first.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
& "$PSScriptRoot\build-plugins.ps1"
. "$PSScriptRoot\release-artifacts.ps1"
$launcher = (Get-ReleaseBinaries $root @('-p', 'plugin-launcher'))['plugin-launcher.exe']
if (!$launcher) { throw 'No launcher release artifact' }
Write-Host "done: $launcher"
