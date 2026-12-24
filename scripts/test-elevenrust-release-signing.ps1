[CmdletBinding()]
param([Parameter(Mandatory)][string]$Signer)
$ErrorActionPreference = 'Stop'
$root = Join-Path ([IO.Path]::GetTempPath()) ("ElevenRust-publisher-fixture-" + [guid]::NewGuid().ToString('N'))
$keyDir = Join-Path $root 'vault'
$release = Join-Path $root 'preview'
$pack = Join-Path $PSScriptRoot 'sign-elevenrust-release.ps1'
[void][IO.Directory]::CreateDirectory($release)
[IO.File]::WriteAllText((Join-Path $release 'ElevenRust.exe'), 'fixture, never execute')
function Must-Fail([scriptblock]$Action) {
    $rejected = $false
    try { & $Action | Out-Null } catch { $rejected = $true }
    if (!$rejected) { throw 'Expected rejection, but the operation succeeded' }
}
try {
    $base = @{Signer = $Signer; KeyDirectory = $keyDir}
    $pub = & $pack -Mode Init @base
    if ("$pub" -cnotmatch '\A[0-9a-f]{64}\z') { throw 'No public key returned' }
    Must-Fail { & $pack -Mode Init @base }
    if ((& $pack -Mode PublicKey @base) -cne $pub) { throw 'Public key changed' }
    $build = @{Signer=$Signer; KeyDirectory=$keyDir; ReleaseDir=$release; ExpectedPublicKey=$pub; Tag='v0.8.10'}
    $wrong = $build.Clone(); $wrong.ExpectedPublicKey = '0' * 64
    Must-Fail { & $pack -Mode Sign @wrong }
    foreach ($tag in 'v0.8.10-preview.1','v00.8.10','0.8.10','v1.2') {
        $bad=$build.Clone(); $bad.Tag=$tag; Must-Fail { & $pack -Mode Sign @bad }
    }
    & $pack -Mode Sign @build
    Must-Fail { & $pack -Mode Sign @build }
    $noVault=$build.Clone(); $noVault.KeyDirectory=Join-Path $root 'does-not-exist'
    & $pack -Mode Verify @noVault
    $otherTag=$noVault.Clone(); $otherTag.Tag='v0.8.11'; Must-Fail { & $pack -Mode Verify @otherTag }
    Must-Fail { & $pack -Mode Verify @wrong }
    $sigPath=Join-Path $release 'manifest.sig'; $sig=[IO.File]::ReadAllBytes($sigPath)
    [IO.File]::WriteAllText($sigPath, ('f'*128)); Must-Fail { & $pack -Mode Verify @noVault }
    [IO.File]::WriteAllBytes($sigPath,$sig)
    [IO.File]::AppendAllText((Join-Path $release 'ElevenRust.exe'),'changed')
    Must-Fail { & $pack -Mode Verify @noVault }
    Write-Output 'All publisher fixture checks passed (disposable DPAPI key).'
} finally {
    # Only files created inside this invocation's new, random fixture directory.
    foreach ($f in 'preview\ElevenRust.exe','preview\manifest.txt','preview\manifest.sig','vault\publisher-key.dpapi') {
        $p=Join-Path $root $f; if ([IO.File]::Exists($p)) { [IO.File]::Delete($p) }
    }
    foreach ($d in $release,$keyDir,$root) { if ([IO.Directory]::Exists($d)) { [IO.Directory]::Delete($d) } }
}