<#
.SYNOPSIS
    Initialize (if needed) and start the isolated OUFM PostgreSQL 18.7 cluster
    on 127.0.0.1:5440 using an isolated repository data directory (.pgdata).

.NOTES
    PostgreSQL binary discovery order:
      1. $env:OUFM_PG_BIN
      2. $env:OUFM_TOOLS_DIR\pgsql\bin
      3. <repo>\.tools\pgsql\bin
      4. System PATH
#>
[CmdletBinding()]
param(
    [int]$Port = 5440,
    [string]$Database = 'bkspace_dev',
    [string]$AppRole = 'bkspace_app',
    [string]$AdminPassword = $(if ($env:BKSPACE_PG_SUPERUSER_PASSWORD) { $env:BKSPACE_PG_SUPERUSER_PASSWORD } else { 'bkspace_local_admin' }),
    [string]$AppPassword = $(if ($env:BKSPACE_PG_APP_PASSWORD) { $env:BKSPACE_PG_APP_PASSWORD } else { 'bkspace_local_dev' })
)

$ErrorActionPreference = 'Stop'

# 1. Non-administrator guard (PostgreSQL initdb/postgres abort under Administrator)
$principal = New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())
if ($principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    Write-Error 'Refusing to run PostgreSQL as Administrator. Open a standard non-elevated PowerShell session.'
    exit 1
}

$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$pgData   = Join-Path $repoRoot '.pgdata'
$logDir   = Join-Path $repoRoot 'logs'
$pgLog    = Join-Path $logDir 'postgresql.log'

function Resolve-PgBinary {
    param([Parameter(Mandatory = $true)][string]$Name)

    $searchDirs = @()
    if ($env:OUFM_PG_BIN) { $searchDirs += $env:OUFM_PG_BIN }
    if ($env:OUFM_TOOLS_DIR) { $searchDirs += (Join-Path $env:OUFM_TOOLS_DIR 'pgsql\bin') }
    $searchDirs += (Join-Path $repoRoot '.tools\pgsql\bin')

    foreach ($dir in $searchDirs) {
        if (-not $dir) { continue }
        foreach ($candidate in @((Join-Path $dir "$Name.exe"), (Join-Path $dir $Name))) {
            if (Test-Path $candidate) { return $candidate }
        }
    }

    $cmd = Get-Command $Name -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }

    Write-Error "PostgreSQL binary '$Name' not found. Add PostgreSQL 18+ bin directory to PATH, place portable binaries in .tools\pgsql\bin, or set OUFM_PG_BIN / OUFM_TOOLS_DIR."
    exit 1
}

$initdb    = Resolve-PgBinary 'initdb'
$pgCtl     = Resolve-PgBinary 'pg_ctl'
$psql      = Resolve-PgBinary 'psql'
$pgIsReady = Resolve-PgBinary 'pg_isready'

New-Item -ItemType Directory -Force -Path $logDir | Out-Null

# 2. Initialize isolated cluster on first run with UTF8 + --no-locale + scram-sha-256
if (-not (Test-Path (Join-Path $pgData 'PG_VERSION'))) {
    Write-Output "Initializing OUFM PostgreSQL 18.7 cluster at $pgData (UTF8, --no-locale, scram-sha-256)..."
    New-Item -ItemType Directory -Force -Path $pgData | Out-Null
    $pwFile = Join-Path ([IO.Path]::GetTempPath()) ("oufm_pgpw_" + [Guid]::NewGuid().ToString('N') + '.tmp')
    try {
        [IO.File]::WriteAllText($pwFile, $AdminPassword, (New-Object System.Text.UTF8Encoding($false)))
        & $initdb -D $pgData -U postgres --auth=scram-sha-256 --pwfile=$pwFile -E UTF8 --no-locale
        if ($LASTEXITCODE -ne 0) {
            throw "initdb failed with exit code $LASTEXITCODE"
        }
    } finally {
        if (Test-Path $pwFile) { Remove-Item -Force $pwFile -ErrorAction SilentlyContinue }
    }

    $confPath = Join-Path $pgData 'postgresql.conf'
    $overrideBlock = @"

# --- OUFM local isolation overrides ---
listen_addresses = '127.0.0.1'
port = $Port
unix_socket_directories = ''
password_encryption = 'scram-sha-256'
timezone = 'UTC'
log_timezone = 'UTC'
max_connections = 100
"@
    Add-Content -Path $confPath -Value $overrideBlock -Encoding Ascii
}

# 3. Start PostgreSQL if not already running
$statusOut = & $pgCtl -D $pgData status 2>&1
if ($LASTEXITCODE -ne 0) {
    Write-Output "Starting OUFM PostgreSQL 18.7 on 127.0.0.1:$Port ..."
    & $pgCtl -D $pgData -l $pgLog -o "-h 127.0.0.1 -p $Port -c unix_socket_directories=" -w start
    if ($LASTEXITCODE -ne 0) {
        Write-Error "pg_ctl start failed (exit $LASTEXITCODE). Check $pgLog"
        exit $LASTEXITCODE
    }
} else {
    Write-Output "OUFM PostgreSQL cluster at $pgData is already running."
}

# 4. Verify readiness
& $pgIsReady -h 127.0.0.1 -p $Port -U postgres
if ($LASTEXITCODE -ne 0) {
    Write-Error "PostgreSQL failed readiness check on 127.0.0.1:$Port"
    exit $LASTEXITCODE
}

# 5. Idempotently provision non-superuser NOBYPASSRLS app role, dev DB, and extensions
$prevPw = $env:PGPASSWORD
$env:PGPASSWORD = $AdminPassword
try {
    $escapedAppPass = $AppPassword.Replace("'", "''")
    $roleSql = @"
DO `$`$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = '$AppRole') THEN
        CREATE ROLE $AppRole LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS PASSWORD '$escapedAppPass';
    ELSE
        ALTER ROLE $AppRole WITH LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS PASSWORD '$escapedAppPass';
    END IF;
END
`$`$;
"@
    & $psql -h 127.0.0.1 -p $Port -U postgres -d postgres -v ON_ERROR_STOP=1 -c $roleSql | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "Failed provisioning role $AppRole" }

    $dbExists = ((& $psql -h 127.0.0.1 -p $Port -U postgres -d postgres -tAc "SELECT 1 FROM pg_database WHERE datname = '$Database';") | Out-String).Trim()
    if ($dbExists -ne '1') {
        & $psql -h 127.0.0.1 -p $Port -U postgres -d postgres -v ON_ERROR_STOP=1 -c "CREATE DATABASE $Database ENCODING 'UTF8' TEMPLATE template0;" | Out-Null
        if ($LASTEXITCODE -ne 0) { throw "Failed creating database $Database" }
    }

    $extSql = @"
CREATE EXTENSION IF NOT EXISTS btree_gist;
CREATE EXTENSION IF NOT EXISTS pgcrypto;
GRANT CONNECT ON DATABASE $Database TO $AppRole;
GRANT USAGE ON SCHEMA public TO $AppRole;
"@
    & $psql -h 127.0.0.1 -p $Port -U postgres -d $Database -v ON_ERROR_STOP=1 -c $extSql | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "Failed configuring database $Database" }

    $ver = ((& $psql -h 127.0.0.1 -p $Port -U postgres -d $Database -tAc "SELECT version();") | Out-String).Trim()
    Write-Output "OUFM PostgreSQL ready on 127.0.0.1:$Port (db=$Database, app_role=$AppRole NOBYPASSRLS, ext=btree_gist+pgcrypto)"
    Write-Output "Version: $ver"
} finally {
    $env:PGPASSWORD = $prevPw
}
