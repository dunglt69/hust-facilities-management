<#
.SYNOPSIS
    Dot-source this script (`. .\scripts\env.ps1`) to prepend optional OUFM
    toolchain directories to PATH and configure local development database
    environment variables (Windows PowerShell 5.1).

.NOTES
    Optional environment variable overrides:
      OUFM_PG_BIN     - Directory containing PostgreSQL binaries (psql, pg_ctl, initdb)
      OUFM_TOOLS_DIR  - Portable tools root containing pgsql\bin, bin, and/or node
      OUFM_NODE_BIN   - Directory containing Node.js / pnpm binaries
      OUFM_MINGW_BIN  - Directory containing MinGW/GCC toolchain binaries (if using Rust GNU target)
      OUFM_CARGO_BIN  - Directory containing Cargo / rustc binaries
#>
$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path

$candidatePaths = @()
if ($env:OUFM_MINGW_BIN) { $candidatePaths += $env:OUFM_MINGW_BIN }
if ($env:OUFM_CARGO_BIN) { $candidatePaths += $env:OUFM_CARGO_BIN }
if ($env:CARGO_HOME) { $candidatePaths += (Join-Path $env:CARGO_HOME 'bin') }
if ($env:OUFM_PG_BIN) { $candidatePaths += $env:OUFM_PG_BIN }
if ($env:OUFM_NODE_BIN) { $candidatePaths += $env:OUFM_NODE_BIN }

if ($env:OUFM_TOOLS_DIR) {
    $candidatePaths += (Join-Path $env:OUFM_TOOLS_DIR 'pgsql\bin')
    $candidatePaths += (Join-Path $env:OUFM_TOOLS_DIR 'bin')
    $candidatePaths += (Join-Path $env:OUFM_TOOLS_DIR 'node')
}

$localTools = Join-Path $repoRoot '.tools'
$candidatePaths += (Join-Path $localTools 'pgsql\bin')
$candidatePaths += (Join-Path $localTools 'bin')
$candidatePaths += (Join-Path $localTools 'node')

$currentParts = $env:PATH -split ';' | Where-Object { $_ -ne '' }
$toPrepend = @()
foreach ($p in $candidatePaths) {
    if ($p -and (Test-Path $p) -and ($currentParts -notcontains $p) -and ($toPrepend -notcontains $p)) {
        $toPrepend += $p
    }
}
if ($toPrepend.Count -gt 0) {
    $env:PATH = ($toPrepend -join ';') + ';' + $env:PATH
}

if (-not $env:BKSPACE_PG_PORT) { $env:BKSPACE_PG_PORT = '5440' }
if (-not $env:BKSPACE_PG_DB) { $env:BKSPACE_PG_DB = 'bkspace_dev' }
if (-not $env:BKSPACE_PG_APP_ROLE) { $env:BKSPACE_PG_APP_ROLE = 'bkspace_app' }
if (-not $env:BKSPACE_PG_APP_PASSWORD) { $env:BKSPACE_PG_APP_PASSWORD = 'bkspace_local_dev' }
if (-not $env:DATABASE_URL) {
    $env:DATABASE_URL = "postgres://$($env:BKSPACE_PG_APP_ROLE):$($env:BKSPACE_PG_APP_PASSWORD)@127.0.0.1:$($env:BKSPACE_PG_PORT)/$($env:BKSPACE_PG_DB)"
}
if ($env:SSL_CERT_FILE -and (Test-Path $env:SSL_CERT_FILE)) {
    $env:CARGO_HTTP_CAINFO = $env:SSL_CERT_FILE
    $env:CARGO_HTTP_CHECK_REVOKE = 'false'
}
