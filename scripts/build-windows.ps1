$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$python = Join-Path $root '.venv/Scripts/python.exe'
if (-not (Test-Path -LiteralPath $python)) { $python = 'python' }
& $python (Join-Path $PSScriptRoot 'build-dist.py')
if ($LASTEXITCODE -ne 0) { throw "Unrender package build failed ($LASTEXITCODE)" }
