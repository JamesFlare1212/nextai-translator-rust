param([Parameter(Mandatory)][string]$Version, [Parameter(Mandatory)][string]$Directory)
$ErrorActionPreference = 'Stop'
$assets = foreach ($kind in 'setup', 'portable') {
    $file = Get-Item -LiteralPath (Join-Path $Directory "nextai-translator-$Version-windows-x64-$kind.exe")
    if ($file.Length -le 0 -or $file.Length -gt 256MB) { throw "Invalid release asset size: $($file.Name)" }
    $hash = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    @{ name = $file.Name; size = $file.Length; digest = "sha256:$hash" }
}
@{ tag_name = "v$Version"; draft = $false; prerelease = $false; assets = $assets } |
    ConvertTo-Json -Depth 3 | Set-Content -LiteralPath (Join-Path $Directory 'latest.json') -Encoding utf8NoBOM
