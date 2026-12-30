$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try {
    cargo test
    if ($LASTEXITCODE -ne 0) { throw "Tests failed" }
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw "Build failed" }
    $exe = Join-Path $PSScriptRoot 'target/release/mochy-native-setup-preview.exe'
    if (!(Test-Path -LiteralPath $exe)) { throw "Windows executable missing" }
    Get-FileHash -LiteralPath $exe -Algorithm SHA256
} finally { Pop-Location }
