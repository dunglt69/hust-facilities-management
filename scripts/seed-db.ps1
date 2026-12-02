<#
.SYNOPSIS
    Idempotently seeds OUFM PostgreSQL 18.7 (:5440) from data/hust_seed.json
    using the Rust bkspace-server CLI (Argon2id synthetic users + AES-256-GCM lab PINs + 14,106 TKB rows).
#>
$ErrorActionPreference = 'Stop'
$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
Set-Location $repoRoot

. (Join-Path $PSScriptRoot 'env.ps1')

$binRelease = Join-Path $repoRoot 'target\release\bkspace-server.exe'
$binDebug   = Join-Path $repoRoot 'target\debug\bkspace-server.exe'
$seedJson   = Join-Path $repoRoot 'data\hust_seed.json'

if (-not (Test-Path $seedJson)) {
    throw "Seed JSON not found at $seedJson"
}

if (Test-Path $binRelease) {
    & $binRelease --seed $seedJson
} elseif (Test-Path $binDebug) {
    & $binDebug --seed $seedJson
} else {
    $cargoCmd = Get-Command cargo -ErrorAction SilentlyContinue
    if (-not $cargoCmd) {
        Write-Error "Neither a built bkspace-server binary nor 'cargo' was found on PATH. Install Rust/Cargo on PATH or set OUFM_CARGO_BIN."
        exit 1
    }
    & $cargoCmd.Source run --release --bin bkspace-server -- --seed $seedJson
}
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
