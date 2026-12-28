$ErrorActionPreference = 'Stop'
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    cargo build --locked --release
    if ($LASTEXITCODE -ne 0) {throw 'Rust build failed'}
    & .\target\release\unrender.exe doctor
    if ($LASTEXITCODE -ne 0) {throw 'Diagnostics failed'}
} finally {Pop-Location}
