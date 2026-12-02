<#
.SYNOPSIS
    Starts the isolated OUFM PostgreSQL 18.7 cluster (:5440) and launches bkspace-server (:8080).
#>
$ErrorActionPreference = 'Stop'
$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
Set-Location $repoRoot

. (Join-Path $PSScriptRoot 'env.ps1')
& (Join-Path $PSScriptRoot 'db-start.ps1')
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

if (-not $env:BIND_ADDR) { $env:BIND_ADDR = '127.0.0.1:8080' }
if (-not $env:BKSPACE_WEB_DIST) { $env:BKSPACE_WEB_DIST = Join-Path $repoRoot 'web\dist' }
if (-not $env:BKSPACE_DATA_DIR) { $env:BKSPACE_DATA_DIR = Join-Path $repoRoot 'data' }

$binRelease = Join-Path $repoRoot 'target\release\bkspace-server.exe'
if (Test-Path $binRelease) {
    & $binRelease
} else {
    $cargoCmd = Get-Command cargo -ErrorAction SilentlyContinue
    if (-not $cargoCmd) {
        Write-Error "Neither target\release\bkspace-server.exe nor 'cargo' was found on PATH. Install Rust/Cargo on PATH or set OUFM_CARGO_BIN."
        exit 1
    }
    & $cargoCmd.Source run --release --bin bkspace-server
}
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
