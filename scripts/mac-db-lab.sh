#!/usr/bin/env bash
# Isolated local DBs only. Never targets a supplied production hostname.
set -euo pipefail
engine="${1:-}"
case "$engine" in postgres|mysql|mariadb|oracle) ;; *) echo 'DB種別は postgres/mysql/mariadb/oracle を指定してください。' >&2; exit 1;; esac
work="${VEQSQL_MAC_WORK_DIR:-$HOME/Documents/Codex/2026-11-27/ko/work/veqsql-mac}"
mkdir -p "$work/db-lab/lima" "$work/db-lab/tools"
work="$(cd "$work" && pwd -P)"
short="/private/tmp/veqsql-lima-$(id -u)"
if [[ -e "$short" || -L "$short" ]]; then
  [[ -L "$short" && "$(readlink "$short")" == "$work/db-lab/lima" ]] || { echo "別の仮想環境が使用中です: $short" >&2; exit 1; }
else ln -s "$work/db-lab/lima" "$short"; fi
export LIMA_HOME="$short" PATH="$work/db-lab/tools/bin:$PATH"
if ! command -v limactl >/dev/null; then
  [[ "$(uname -m)" == arm64 ]] || { echo 'Lima の自動準備は Apple Silicon のみです。' >&2; exit 1; }
  archive="$work/db-lab/lima-2.3.0-Darwin-arm64.tar.gz"
  if [[ ! -f "$archive" ]]; then curl -fL --retry 2 -o "$archive" https://github.com/lima-vm/lima/releases/download/v2.3.0/lima-2.3.0-Darwin-arm64.tar.gz; fi
  printf '%s  %s\n' b7af444bd8f91d3c307477e562f2cf3bd7595d62b9429185e4fa841563578cfc "$archive" | shasum -a 256 -c
  tar -xzf "$archive" -C "$work/db-lab/tools"
fi
if ! limactl shell lab true >/dev/null 2>&1; then
  if [[ -f "$LIMA_HOME/lab/lima.yaml" ]]; then limactl start --yes lab
  else limactl start --name lab --vm-type=vz --cpus=2 --memory=4 --disk=20 --mount-none --yes template:default; fi
fi
passfile="$work/db-lab/password"
if [[ ! -f "$passfile" ]]; then (umask 077; set -o noclobber; openssl rand -hex 24 > "$passfile"); fi
password="$(cat "$passfile")"
[[ "$password" =~ ^[0-9a-f]{48}$ ]] || { echo '専用試験パスワードの形式が不正です。' >&2; exit 1; }
name="veqsql-lab-$engine"
case "$engine" in postgres) port=15432; image=docker.io/library/postgres:16-alpine;; mysql) port=13306; image=docker.io/library/mysql:8.4;; mariadb) port=13307; image=docker.io/library/mariadb:11.4;; oracle) port=15471; image=docker.io/gvenzl/oracle-free:23.26.4-slim-arm64;; esac
if limactl shell lab nerdctl inspect "$name" >/dev/null 2>&1; then
  label="$(limactl shell lab nerdctl inspect --format '{{index .Config.Labels "io.veqsql.isolated"}}' "$name")"
  [[ "$label" == true ]] || { echo "同名の別コンテナがあるため停止しました: $name" >&2; exit 1; }
  limactl shell lab nerdctl start "$name" >/dev/null
else
  if nc -z -w 1 127.0.0.1 "$port" 2>/dev/null; then echo "ポート $port は別の処理が使用中です。" >&2; exit 1; fi
  limactl shell lab nerdctl pull --quiet "$image"
  case "$engine" in
    postgres) limactl shell lab nerdctl run -d --name "$name" --label io.veqsql.isolated=true -e POSTGRES_DB=veqsql_lab -e POSTGRES_USER=veqsql_lab -e POSTGRES_PASSWORD="$password" -p 127.0.0.1:15432:5432 "$image" >/dev/null;;
    mysql) limactl shell lab nerdctl run -d --name "$name" --label io.veqsql.isolated=true -e MYSQL_DATABASE=veqsql_lab -e MYSQL_USER=veqsql_lab -e MYSQL_PASSWORD="$password" -e MYSQL_ROOT_PASSWORD="$password" -p 127.0.0.1:13306:3306 "$image" >/dev/null;;
    mariadb) limactl shell lab nerdctl run -d --name "$name" --label io.veqsql.isolated=true -e MARIADB_DATABASE=veqsql_lab -e MARIADB_USER=veqsql_lab -e MARIADB_PASSWORD="$password" -e MARIADB_ROOT_PASSWORD="$password" -p 127.0.0.1:13307:3306 "$image" >/dev/null;;
    oracle) limactl shell lab nerdctl run -d --name "$name" --label io.veqsql.isolated=true -e ORACLE_PASSWORD="$password" -e APP_USER=VEQSQL_DIRECT_TEST -e APP_USER_PASSWORD="$password" -p 127.0.0.1:15471:1521 "$image" >/dev/null;;
  esac
fi
ready=0
for ((i=0;i<180;i++)); do
 case "$engine" in
   postgres) limactl shell lab nerdctl exec "$name" pg_isready -q -U veqsql_lab -d veqsql_lab >/dev/null 2>&1 && ready=1;;
   mysql) limactl shell lab nerdctl exec -e MYSQL_PWD="$password" "$name" mysql -h 127.0.0.1 -u veqsql_lab -D veqsql_lab -e 'SELECT 1' >/dev/null 2>&1 && ready=1;;
   mariadb) limactl shell lab nerdctl exec -e MYSQL_PWD="$password" "$name" mariadb -h 127.0.0.1 -u veqsql_lab -D veqsql_lab -e 'SELECT 1' >/dev/null 2>&1 && ready=1;;
   oracle) limactl shell lab nerdctl logs "$name" 2>&1 | grep -q 'DATABASE IS READY TO USE!' && ready=1;;
 esac
 [[ "$ready" == 1 ]] && break
 sleep 5
done
[[ "$ready" == 1 ]] || { echo "$engine の起動待ちがタイムアウトしました。" >&2; exit 1; }
if [[ "$engine" == oracle ]]; then
  # Dedicated container/schema only. Reset test rows so repeat runs are isolated.
  limactl shell lab nerdctl exec -i -e VEQSQL_TEST_PASS="$password" "$name" sh -c 'sqlplus -s "VEQSQL_DIRECT_TEST/$VEQSQL_TEST_PASS@//127.0.0.1:1521/FREEPDB1"' <<'SQL'
WHENEVER SQLERROR EXIT SQL.SQLCODE
BEGIN EXECUTE IMMEDIATE 'DROP TABLE direct_rows PURGE'; EXCEPTION WHEN OTHERS THEN IF SQLCODE != -942 THEN RAISE; END IF; END;
/
CREATE TABLE direct_rows (id NUMBER(10) PRIMARY KEY, label NVARCHAR2(100), amount NUMBER(38,4), stamp TIMESTAMP(6));
INSERT INTO direct_rows(id,label,amount,stamp) VALUES (1, UNISTR('\6771\4eac\90fd'), 12345678901234567890.1234, TIMESTAMP '2026-11-22 12:34:56.123456');
COMMIT;
EXIT;
SQL
fi
printf '専用 %s の準備完了（127.0.0.1:%s）\n' "$engine" "$port"
