#!/bin/sh
set -eu
export PGCLIENTENCODING=UTF8
sql_dir=${1:-/opt/labos/sql}
for file in "$sql_dir"/[0-9][0-9][0-9]-*.sql; do
  version=${file##*/}
  case "$version" in 00?-*|01?-*|02?-*|03?-*|04?-*|05?-*|06[0-5]-*) continue ;; esac
  hash=$(sha256sum "$file" | cut -d ' ' -f 1)
  echo "Checking LabOS migration $version"
  {
    cat <<'SQL'
BEGIN;
SELECT pg_advisory_xact_lock(74207,67);
CREATE TABLE IF NOT EXISTS labos_schema_migrations(
  version text PRIMARY KEY, sha256 text NOT NULL, applied_at timestamptz NOT NULL DEFAULT CURRENT_TIMESTAMP
);
REVOKE ALL ON labos_schema_migrations FROM PUBLIC, :"app_user";
SELECT EXISTS(SELECT 1 FROM labos_schema_migrations WHERE version=:'version') AS applied,
       EXISTS(SELECT 1 FROM labos_schema_migrations WHERE version=:'version' AND lower(sha256)<>:'hash') AS changed,
       (:'version'='066-opening-draft-material.sql' AND to_regclass('lab_opening_item_catalog_ref') IS NOT NULL) AS preexisting
\gset
\if :changed
DO $$ BEGIN RAISE EXCEPTION '已执行的数据库脚本被修改'; END $$;
\endif
\if :applied
\else
  \if :preexisting
  \else
SQL
    sed -e '/^[[:space:]]*BEGIN;[[:space:]]*$/d' -e '/^[[:space:]]*COMMIT;[[:space:]]*$/d' "$file"
    cat <<'SQL'
  \endif
  INSERT INTO labos_schema_migrations(version,sha256) VALUES(:'version',:'hash');
\endif
COMMIT;
SQL
  } | psql -w -X -q -v ON_ERROR_STOP=1 -v version="$version" -v hash="$hash" -v app_user="${LABOS_DB_USER:?}"
done
