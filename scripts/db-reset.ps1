<#
.SYNOPSIS
    Drop and recreate the OUFM PostgreSQL database on 127.0.0.1:5440, then apply
    all SQL migrations under migrations\*.sql in strict lexical order.
#>
[CmdletBinding()]
param(
    [int]$Port = 5440,
    [string]$Database = 'bkspace_dev',
    [string]$AppRole = 'bkspace_app',
    [string]$AdminPassword = $(if ($env:BKSPACE_PG_SUPERUSER_PASSWORD) { $env:BKSPACE_PG_SUPERUSER_PASSWORD } else { 'bkspace_local_admin' }),
    [string]$AppPassword = $(if ($env:BKSPACE_PG_APP_PASSWORD) { $env:BKSPACE_PG_APP_PASSWORD } else { 'bkspace_local_dev' }),
    [switch]$SkipMigrations
)

$ErrorActionPreference = 'Stop'

$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$migDir   = Join-Path $repoRoot 'migrations'

function Resolve-Psql {
    $searchDirs = @()
    if ($env:OUFM_PG_BIN) { $searchDirs += $env:OUFM_PG_BIN }
    if ($env:OUFM_TOOLS_DIR) { $searchDirs += (Join-Path $env:OUFM_TOOLS_DIR 'pgsql\bin') }
    $searchDirs += (Join-Path $repoRoot '.tools\pgsql\bin')

    foreach ($dir in $searchDirs) {
        if (-not $dir) { continue }
        foreach ($candidate in @((Join-Path $dir 'psql.exe'), (Join-Path $dir 'psql'))) {
            if (Test-Path $candidate) { return $candidate }
        }
    }

    $cmd = Get-Command psql -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }

    Write-Error "PostgreSQL binary 'psql' not found. Add PostgreSQL 18+ bin directory to PATH, place portable binaries in .tools\pgsql\bin, or set OUFM_PG_BIN / OUFM_TOOLS_DIR."
    exit 1
}

$psql = Resolve-Psql

# Ensure cluster is running first
& (Join-Path $PSScriptRoot 'db-start.ps1') -Port $Port -Database $Database -AppRole $AppRole -AdminPassword $AdminPassword -AppPassword $AppPassword
if ($LASTEXITCODE -ne 0) {
    throw "db-start.ps1 failed with exit code $LASTEXITCODE"
}

$prevPw = $env:PGPASSWORD
$env:PGPASSWORD = $AdminPassword
try {
    Write-Output "Resetting database '$Database' on 127.0.0.1:$Port ..."
    $dropSql = @"
SELECT pg_terminate_backend(pid)
FROM pg_stat_activity
WHERE datname = '$Database' AND pid <> pg_backend_pid();
"@
    & $psql -h 127.0.0.1 -p $Port -U postgres -d postgres -v ON_ERROR_STOP=1 -c $dropSql | Out-Null
    & $psql -h 127.0.0.1 -p $Port -U postgres -d postgres -v ON_ERROR_STOP=1 -c "DROP DATABASE IF EXISTS $Database;" | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "Failed dropping $Database" }

    & $psql -h 127.0.0.1 -p $Port -U postgres -d postgres -v ON_ERROR_STOP=1 -c "CREATE DATABASE $Database ENCODING 'UTF8' TEMPLATE template0;" | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "Failed creating $Database" }

    & $psql -h 127.0.0.1 -p $Port -U postgres -d $Database -v ON_ERROR_STOP=1 -c "GRANT CONNECT ON DATABASE $Database TO $AppRole; GRANT USAGE ON SCHEMA public TO $AppRole;" | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "Failed granting database access to $AppRole" }

    if (-not $SkipMigrations) {
        $migrations = Get-ChildItem -Path $migDir -Filter '*.sql' | Sort-Object Name
        if ($migrations.Count -eq 0) {
            Write-Warning "No SQL migrations found in $migDir"
        }
        foreach ($m in $migrations) {
            Write-Output "Applying migration: $($m.Name)"
            & $psql -h 127.0.0.1 -p $Port -U postgres -d $Database -v ON_ERROR_STOP=1 -f $m.FullName
            if ($LASTEXITCODE -ne 0) {
                throw "Migration $($m.Name) failed with exit code $LASTEXITCODE"
            }
        }
        Write-Output "Applied $($migrations.Count) migration(s) cleanly to $Database on 127.0.0.1:$Port."
    }
} finally {
    $env:PGPASSWORD = $prevPw
}
