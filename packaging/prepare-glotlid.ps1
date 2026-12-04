$ErrorActionPreference = 'Stop'
$revision = 'e9592e0a9bc3b6f2a946de94faaa188d1dd6f522'
$path = Join-Path $PSScriptRoot '../assets/model_v4.ftz'
$hash = (Get-Content (Join-Path $PSScriptRoot '../assets/glotlid-v4.sha256') -Raw).Trim()
if ((Test-Path -LiteralPath $path) -and (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash -eq $hash) { return }
$tmp = "$path.$([guid]::NewGuid()).tmp"
try {
    Invoke-WebRequest -UseBasicParsing -Uri "https://huggingface.co/cis-lmu/glotlid/resolve/$revision/model_v4.ftz" -OutFile $tmp
    if ((Get-FileHash -LiteralPath $tmp -Algorithm SHA256).Hash -ne $hash) { throw 'GlotLID v4 checksum mismatch' }
    Move-Item -Force -LiteralPath $tmp -Destination $path
} finally {
    if (Test-Path -LiteralPath $tmp) { Remove-Item -LiteralPath $tmp -Force }
}
