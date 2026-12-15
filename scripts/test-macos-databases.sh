#!/bin/bash
set -euo pipefail

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
fixtures="$root/db-test"
project=veqsql-mac-smoke
export VEQSQL_SMOKE_FIXTURE="$fixtures"

if [[ ! -f "$fixtures/sqlite/veqsql-test.sqlite" ]]; then
    printf '%s\n' 'Database fixtures are missing. Run this script from the extracted Mac test kit.' >&2
    exit 1
fi

check_db() {
    VEQSQL_SMOKE_ENGINE="$1" cargo test --manifest-path "$root/Cargo.toml" --locked \
        -p safesql-core --features mysql,postgres,mssql --test desktop_db_smoke \
        -- --ignored --nocapture
}

failed=0
if ! check_db sqlite; then
    failed=1
fi

if [[ "${VEQSQL_SQLITE_ONLY:-0}" != 1 ]]; then
    export PATH="$HOME/.docker/bin:$HOME/Applications/Docker.app/Contents/Resources/bin:/Applications/Docker.app/Contents/Resources/bin:$PATH"
    if command -v docker >/dev/null && ! docker info >/dev/null 2>&1; then
        if open -a Docker >/dev/null 2>&1; then
            printf '%s\n' 'Waiting for Docker Desktop to start...'
            for ((attempt=0; attempt<30; attempt++)); do
                if docker info >/dev/null 2>&1; then break; fi
                sleep 2
            done
        fi
    fi

    if ! command -v docker >/dev/null || ! docker info >/dev/null 2>&1 || ! docker compose version >/dev/null 2>&1; then
        printf '%s\n' 'NOT RUN: PostgreSQL, MySQL, MariaDB. Docker Desktop and Docker Compose must be ready.' >&2
        failed=1
    else
        credential_file="$fixtures/.env"
        if [[ ! -f "$credential_file" ]]; then
            (umask 077; set -o noclobber; password="$(openssl rand -hex 16)"; printf 'VEQSQL_TEST_PASSWORD=%s\n' "$password" > "$credential_file")
        fi
        IFS= read -r entry < "$credential_file"
        if [[ ! "$entry" =~ ^VEQSQL_TEST_PASSWORD=[[:xdigit:]]{32}$ ]]; then
            printf 'Invalid test credential file: %s\n' "$credential_file" >&2
            exit 1
        fi
        export VEQSQL_TEST_PASSWORD="${entry#*=}"

        if docker compose --project-name "$project" --file "$fixtures/compose.yaml" up -d; then
            for engine in postgres mysql mariadb; do
                if ! check_db "$engine"; then failed=1; fi
            done
            printf '\nTest servers are available on 127.0.0.1 (postgres 15432, mysql 13306, mariadb 13307).\n'
            printf 'Database: veqsql_test   User: veqsql   Password file: %s\n' "$credential_file"
            printf 'Stop: docker compose --project-name %s --file %q stop\n' "$project" "$fixtures/compose.yaml"
        else
            printf '%s\n' 'FAILED to start the PostgreSQL, MySQL and MariaDB test servers.' >&2
            failed=1
        fi
    fi

    if [[ -n "${VEQSQL_SQLSERVER_HOST:-}" ]]; then
        if [[ -z "${VEQSQL_SQLSERVER_USER:-}" || -z "${VEQSQL_SQLSERVER_PASSWORD:-}" ]]; then
            printf '%s\n' 'Set VEQSQL_SQLSERVER_USER and VEQSQL_SQLSERVER_PASSWORD to test SQL Server.' >&2
            failed=1
        elif ! check_db sqlserver; then
            failed=1
        fi
    else
        printf '%s\n' 'NOT RUN: SQL Server. Set VEQSQL_SQLSERVER_HOST for a reachable test server.'
    fi
fi

exit "$failed"
