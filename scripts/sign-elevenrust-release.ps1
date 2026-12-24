# Local Windows publisher helper. The trusted signer is built from this checkout using:
# cargo build --locked --release -p winrust-sign
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet('Init','PublicKey','Sign','Verify')][string]$Mode,
    [Parameter(Mandatory)][string]$Signer,
    [string]$KeyDirectory = (Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'ElevenRust\Publisher'),
    [string]$Tag, [string]$ReleaseDir, [string]$ExpectedPublicKey
)
$ErrorActionPreference='Stop'
Set-StrictMode -Version Latest
if ($env:OS -ne 'Windows_NT') { throw 'The publisher requires Windows.' }
$exe=(Get-Item -LiteralPath $Signer -ErrorAction Stop).FullName
if (![IO.File]::Exists($exe)) { throw 'Signer executable not found.' }

function Write-NewFile([string]$Path,[byte[]]$Data) {
    $file=[IO.File]::Open($Path,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None)
    try { $file.Write($Data,0,$Data.Length); $file.Flush($true) } finally { $file.Dispose() }
}
function Assert-Vault([string]$Path) {
    if (![IO.Path]::IsPathRooted($Path)) { throw 'Use an absolute, private local vault path.' }
    $pathInfo=[IO.DirectoryInfo]::new([IO.Path]::GetFullPath($Path))
    $localRoots=@([Environment]::GetFolderPath('LocalApplicationData'),[IO.Path]::GetTempPath()) |
        ForEach-Object { ([IO.Path]::GetFullPath($_)).TrimEnd('\') }
    # Never store even a DPAPI blob in a worktree or release folder. Nondefault vaults
    # are allowed only in this account's local application data / temp (fixtures).
    if ($pathInfo.FullName.StartsWith('\\') -or !($localRoots | Where-Object {
        $pathInfo.FullName.StartsWith(($_ + '\'),[StringComparison]::OrdinalIgnoreCase)
    })) { throw 'Vault must be below local application data (or a disposable test temp directory).' }
    for($d=$pathInfo; $null -ne $d; $d=$d.Parent){
        if (($d.Exists -and ($d.Attributes -band [IO.FileAttributes]::ReparsePoint)) -or (Test-Path -LiteralPath (Join-Path $d.FullName '.git'))) {
            throw 'Refusing a reparse point or Git worktree as a publisher vault.'
        }
        if ($localRoots -contains $d.FullName.TrimEnd('\')) { break }
    }
}
function Invoke-PrivatePipe([byte[]]$Seed,[string]$Command,[byte[]]$Manifest) {
    if ($Seed.Length -ne 32) { throw 'Invalid protected publisher key.' }
    if ($Command -cnotin 'release-public','release-sign') { throw 'Invalid signer operation.' }
    $psi=[Diagnostics.ProcessStartInfo]::new()
    $psi.FileName=$exe; $psi.Arguments=$Command; $psi.UseShellExecute=$false
    $psi.RedirectStandardInput=$true; $psi.RedirectStandardOutput=$true; $psi.CreateNoWindow=$true
    $proc=[Diagnostics.Process]::new(); $proc.StartInfo=$psi
    try {
        [void]$proc.Start()
        $pipe=$proc.StandardInput.BaseStream
        try {
            $pipe.Write($Seed,0,$Seed.Length)
            if ($null -ne $Manifest) { $pipe.Write($Manifest,0,$Manifest.Length) }
            $pipe.Flush()
        } finally { $pipe.Dispose() }
        $result=$proc.StandardOutput.ReadToEnd().TrimEnd([char[]]"`r`n")
        $proc.WaitForExit()
        $pattern=if ($Command -ceq 'release-public') {'\A[0-9a-f]{64}\z'} else {'\A[0-9a-f]{128}\z'}
        if ($proc.ExitCode -ne 0 -or $result -cnotmatch $pattern) { throw 'Publisher signer failed.' }
        $result
    } finally { $proc.Dispose() }
}
function Verify-Pair([string]$ManifestPath,[string]$SigPath,[string]$ManifestText) {
    $mf=Get-Item -LiteralPath $ManifestPath; $sf=Get-Item -LiteralPath $SigPath
    if (($mf.Attributes -band [IO.FileAttributes]::ReparsePoint) -or ($sf.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
        $mf.Length -gt 256 -or $sf.Length -gt 130) { throw 'Invalid manifest or signature file.' }
    # Compare the exact bytes, including the LF and absence of BOM. The hash below
    # has been computed from the actual executable in this same release folder.
    $expected=[Convert]::ToBase64String([Text.Encoding]::ASCII.GetBytes($ManifestText))
    if ([Convert]::ToBase64String([IO.File]::ReadAllBytes($ManifestPath)) -cne $expected) {
        throw 'Manifest does not match the release tag, asset name and actual asset bytes.'
    }
    & $exe release-verify $ExpectedPublicKey $ManifestPath $SigPath
    if ($LASTEXITCODE -ne 0) { throw 'Invalid manifest signature for the pinned key.' }
}

$assetGuard=$null
try {
if ($Mode -in 'Sign','Verify') {
    if ($ExpectedPublicKey -cnotmatch '\A[0-9a-f]{64}\z') { throw 'Supply the independently pinned 64-lowercase-hex public key.' }
    if ($Tag -cnotmatch '\Av(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\z' -or $Tag.Length -gt 63) { throw 'Expected a canonical vX.Y.Z tag.' }
    if (!$ReleaseDir) { throw 'Supply the directory containing ElevenRust.exe.' }
    $dir=(Get-Item -LiteralPath $ReleaseDir).FullName
    $asset=Get-Item -LiteralPath (Join-Path $dir 'ElevenRust.exe')
    if (!$asset.PSIsContainer -and ($asset.Name -ceq 'ElevenRust.exe') -and !($asset.Attributes -band [IO.FileAttributes]::ReparsePoint) -and $asset.Length -gt 0) {
        # Keep the asset read-locked until the hash/sign/verify operation completes.
        $assetGuard=[IO.File]::Open($asset.FullName,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::Read)
        $sha=[Security.Cryptography.SHA256]::Create()
        try { $digest=[BitConverter]::ToString($sha.ComputeHash($assetGuard)).Replace('-','').ToLowerInvariant() } finally { $sha.Dispose() }
    } else { throw 'Expected a nonempty regular file named ElevenRust.exe.' }
    $manifest="winrust-manifest 1`nversion $Tag`n$digest ElevenRust.exe`n"
    $mPath=Join-Path $dir 'manifest.txt'; $sPath=Join-Path $dir 'manifest.sig'
    if ($Mode -eq 'Verify') { Verify-Pair $mPath $sPath $manifest; return }
    if ([IO.File]::Exists($mPath) -or [IO.File]::Exists($sPath)) { throw 'Refusing to overwrite existing signed release files. Stage a fresh release directory.' }
}
Assert-Vault $KeyDirectory
$vault=[IO.Path]::GetFullPath($KeyDirectory)
$blobPath=Join-Path $vault 'publisher-key.dpapi'
if ($Mode -eq 'Sign' -and (($dir.TrimEnd('\')+'\').StartsWith(($vault.TrimEnd('\')+'\'),[StringComparison]::OrdinalIgnoreCase) -or
    ($vault.TrimEnd('\')+'\').StartsWith(($dir.TrimEnd('\')+'\'),[StringComparison]::OrdinalIgnoreCase))) { throw 'Publisher vault and release folder must be separate.' }
if ((Test-Path -LiteralPath $blobPath) -and ((Get-Item -LiteralPath $blobPath -Force).Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'Refusing a linked key file.' }
if (!('System.Security.Cryptography.ProtectedData' -as [type])) { Add-Type -AssemblyName System.Security }
$scope=[Security.Cryptography.DataProtectionScope]::CurrentUser
[byte[]]$seed=$null
try {
    if ($Mode -eq 'Init') {
        if (Test-Path -LiteralPath $blobPath) { throw 'Publisher key already exists. It cannot be reinitialized.' }
        $seed=[byte[]]::new(32)
        $rng=[Security.Cryptography.RandomNumberGenerator]::Create()
        try { $rng.GetBytes($seed) } finally { $rng.Dispose() }
        $public=Invoke-PrivatePipe $seed 'release-public' $null
        $protected=[Security.Cryptography.ProtectedData]::Protect($seed,$null,$scope)
        [void][IO.Directory]::CreateDirectory($vault); Assert-Vault $vault
        Write-NewFile $blobPath $protected
        $public
        return
    }
    $keyFile=Get-Item -LiteralPath $blobPath
    if ($keyFile.Length -gt 8192) { throw 'Invalid protected publisher key.' }
    $seed=[Security.Cryptography.ProtectedData]::Unprotect([IO.File]::ReadAllBytes($blobPath),$null,$scope)
    $public=Invoke-PrivatePipe $seed 'release-public' $null
    if ($Mode -eq 'PublicKey') { $public; return }
    if ($public -cne $ExpectedPublicKey) { throw 'This publisher key does not match the installed launcher trust root.' }
    $bytes=[Text.Encoding]::ASCII.GetBytes($manifest)
    $sig=Invoke-PrivatePipe $seed 'release-sign' $bytes
    Write-NewFile $mPath $bytes
    Write-NewFile $sPath ([Text.Encoding]::ASCII.GetBytes("$sig`n"))
    Verify-Pair $mPath $sPath $manifest
} finally {
    if ($null -ne $seed) { [Array]::Clear($seed,0,$seed.Length) }
}
} finally {
    if ($null -ne $assetGuard) { $assetGuard.Dispose() }
}
