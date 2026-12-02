<#
.SYNOPSIS
    Cleanly stop the isolated OUFM PostgreSQL 18.7 cluster (.pgdata).
#>
[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'

$principal = New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())
if ($principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    Write-Error 'Refusing to manage project-local PostgreSQL as Administrator. Open a standard user shell.'
    exit 1
}

$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$pgData   = Join-Path $repoRoot '.pgdata'

function Resolve-PgCtl {
    $searchDirs = @()
    if ($env:OUFM_PG_BIN) { $searchDirs += $env:OUFM_PG_BIN }
    if ($env:OUFM_TOOLS_DIR) { $searchDirs += (Join-Path $env:OUFM_TOOLS_DIR 'pgsql\bin') }
    $searchDirs += (Join-Path $repoRoot '.tools\pgsql\bin')

    foreach ($dir in $searchDirs) {
        if (-not $dir) { continue }
        foreach ($candidate in @((Join-Path $dir 'pg_ctl.exe'), (Join-Path $dir 'pg_ctl'))) {
            if (Test-Path $candidate) { return $candidate }
        }
    }

    $cmd = Get-Command pg_ctl -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }

    Write-Error "PostgreSQL binary 'pg_ctl' not found. Add PostgreSQL 18+ bin directory to PATH, place portable binaries in .tools\pgsql\bin, or set OUFM_PG_BIN / OUFM_TOOLS_DIR."
    exit 1
}

$pgCtl = Resolve-PgCtl

if (-not (Test-Path (Join-Path $pgData 'postmaster.pid'))) {
    Write-Output "OUFM PostgreSQL cluster at $pgData is not running."
    exit 0
}

& $pgCtl -D $pgData status *> $null
if ($LASTEXITCODE -ne 0) {
    Write-Output "OUFM PostgreSQL cluster at $pgData is already stopped."
    exit 0
}

Write-Output "Stopping OUFM PostgreSQL cluster at $pgData (-m fast)..."
& $pgCtl -D $pgData -m fast -w stop
if ($LASTEXITCODE -ne 0) {
    Write-Error "pg_ctl stop failed with exit code $LASTEXITCODE"
    exit $LASTEXITCODE
}
Write-Output 'OUFM PostgreSQL stopped cleanly.'
