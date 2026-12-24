# Publishes a manually tested ElevenRust package as a VM Preview, never as Latest.
# The release directory must already contain signed, public artifacts only.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Tag,
    [Parameter(Mandatory)][string]$Commit,
    [Parameter(Mandatory)][string]$ReleaseDir,
    [Parameter(Mandatory)][string]$Signer,
    [Parameter(Mandatory)][string]$Notes,
    [switch]$Publish
)
$ErrorActionPreference = 'Stop'
if ($Tag -notmatch '^v(0|[1-9][0-9]{0,8})\.(0|[1-9][0-9]{0,8})\.(0|[1-9][0-9]{0,8})$') { throw 'Expected a canonical numeric preview tag: vMAJOR.MINOR.PATCH.' }
if ($Commit -notmatch '^[a-f0-9]{40}$') { throw 'Expected a full approved source commit.' }
if (!$Publish) { throw 'Pass -Publish to explicitly publish a public prerelease.' }

$owner = 'swapnesia'
$repo = "$owner/elevenrust"
$base = "repos/$repo"
$checkout = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$dir = (Resolve-Path -LiteralPath $ReleaseDir).Path
$signerPath = (Resolve-Path -LiteralPath $Signer).Path
$key = [IO.File]::ReadAllText((Join-Path $checkout 'elevenrust-update-key.pub')).Trim()
if ($key -notmatch '^[a-fA-F0-9]{64}$') { throw 'ElevenRust public signing key is not pinned.' }
$noteText = [IO.File]::ReadAllText((Resolve-Path -LiteralPath $Notes).Path)
if ([string]::IsNullOrWhiteSpace($noteText)) { throw 'Release notes must state preview limits.' }
if ((git -C $checkout rev-parse HEAD) -ne $Commit -or (git -C $checkout status --porcelain)) {
    throw 'The signing checkout is not the clean approved source commit.'
}
$verify = Join-Path $checkout 'scripts\sign-elevenrust-release.ps1'
& $verify -Mode Verify -Signer $signerPath -Tag $Tag -ReleaseDir $dir -ExpectedPublicKey $key
if ($LASTEXITCODE) { throw 'Release signature verification failed.' }

$files = @('ElevenRust.exe','manifest.txt','manifest.sig')
$exe = Get-Item -LiteralPath (Join-Path $dir 'ElevenRust.exe')
if ($exe.VersionInfo.ProductVersion -ne $Tag.Substring(1)) { throw 'Installer ProductVersion does not match the tag.' }
$expected = @{}
foreach ($name in $files) {
    $item = Get-Item -LiteralPath (Join-Path $dir $name)
    $expected[$name] = @{ Size = $item.Length; Hash = (Get-FileHash -LiteralPath $item.FullName -Algorithm SHA256).Hash.ToLowerInvariant() }
}
function Api([string]$Endpoint) {
    $value = gh api --hostname github.com $Endpoint
    if ($LASTEXITCODE) { throw "GitHub read failed: $Endpoint" }
    $value | ConvertFrom-Json
}

if ((Api 'user').login -ne $owner) { throw 'GitHub CLI is not authenticated as the repository owner.' }
if ((Api "$base/commits/$Commit").sha -ne $Commit) { throw 'Build commit is not available on GitHub.' }
# Existing tags override target_commitish at GitHub publish time. Reject drift before upload.
$existingTag = gh api --hostname github.com "$base/git/ref/tags/$Tag" 2>&1
if ($LASTEXITCODE -eq 0) {
    if ((Api "$base/commits/$Tag").sha -ne $Commit) { throw 'Release tag already points at a different commit.' }
} elseif (($existingTag | Out-String) -notmatch 'HTTP 404') {
    throw 'Could not verify whether the release tag already exists.'
}
$current = @(Api "$base/releases?per_page=50") | Where-Object tag_name -eq $Tag
if (@($current).Count -gt 1) { throw 'Ambiguous release tag.' }
if (!$current) {
    $raw = gh api --hostname github.com --method POST "$base/releases" -f tag_name=$Tag -f target_commitish=$Commit -f name="ElevenRust $Tag (VM Preview)" -F draft=true -F prerelease=true -f make_latest=false
    if ($LASTEXITCODE) { throw 'Unable to create release draft.' }
    $current = $raw | ConvertFrom-Json
}
$rid = [long]$current.id
if (!$current.draft -or !$current.prerelease -or $current.target_commitish -ne $Commit) { throw 'Refusing to reuse a published or unrelated release.' }
foreach ($asset in @($current.assets)) {
    if ($asset.name -cnotin $files -or $asset.digest -ne ('sha256:' + $expected[$asset.name].Hash) -or $asset.size -ne $expected[$asset.name].Size -or $asset.state -ne 'uploaded') {
        throw 'Draft has unexpected or different assets. Inspect it before continuing; nothing is overwritten.'
    }
}
foreach ($name in $files) {
    if ($name -cnotin $current.assets.name) {
        gh release upload $Tag (Join-Path $dir $name) --repo ("github.com/" + $repo)
        if ($LASTEXITCODE) { throw 'Release upload failed; draft was not published.' }
    }
}
$current = Api "$base/releases/$rid"
if (@($current.assets).Count -ne $files.Count) { throw 'Unexpected asset count in draft.' }
$tmp = Join-Path ([IO.Path]::GetTempPath()) ('elevenrust-publish-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $tmp | Out-Null
try {
    foreach ($asset in $current.assets) {
        if ($asset.name -cnotin $files -or $asset.state -ne 'uploaded' -or $asset.digest -ne ('sha256:' + $expected[$asset.name].Hash) -or $asset.size -ne $expected[$asset.name].Size) { throw 'GitHub draft verification failed.' }
        $copy = Join-Path $tmp $asset.name
        gh release download $Tag --repo ("github.com/" + $repo) --pattern $asset.name --output $copy
        if ($LASTEXITCODE -or (Get-FileHash -LiteralPath $copy -Algorithm SHA256).Hash.ToLowerInvariant() -ne $expected[$asset.name].Hash) { throw 'Independent download did not verify.' }
    }
    & $verify -Mode Verify -Signer $signerPath -Tag $Tag -ReleaseDir $tmp -ExpectedPublicKey $key
    if ($LASTEXITCODE) { throw 'Published payload candidate did not pass independent signature verification.' }
    $json = Join-Path $tmp 'release.json'
    [IO.File]::WriteAllText($json,(@{ body=$noteText; draft=$false; prerelease=$true; make_latest='false' } | ConvertTo-Json -Compress))
    gh api --hostname github.com --method PATCH "$base/releases/$rid" --input $json --jq .html_url
    if ($LASTEXITCODE) { throw 'Unable to publish verified prerelease.' }
    $published = Api "$base/releases/$rid"
    if ($published.draft -or !$published.prerelease -or (Api "$base/commits/$Tag").sha -ne $Commit) { throw 'Unexpected public release metadata; inspect GitHub.' }
} finally {
    foreach ($name in ($files + 'release.json')) {
        $path = Join-Path $tmp $name
        if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path }
    }
    Remove-Item -LiteralPath $tmp
}
