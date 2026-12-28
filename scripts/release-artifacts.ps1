# Use Cargo's actual outputs, including non-default target directories and target triples.
function Get-ReleaseBinaries([string]$Directory, [string[]]$CargoArgs) {
    Push-Location -LiteralPath $Directory
    try {
        $artifacts = @{}
        $messages = cargo build --locked --release --message-format=json-render-diagnostics @CargoArgs
        if ($LASTEXITCODE) { throw "cargo build failed in $Directory" }
        foreach ($line in $messages) {
            $m = $line | ConvertFrom-Json
            if ($m.reason -eq 'compiler-artifact' -and $m.target.kind -contains 'bin' -and $m.executable) {
                $artifacts[[IO.Path]::GetFileName($m.executable)] = $m.executable
            }
        }
        return $artifacts
    } finally { Pop-Location }
}
