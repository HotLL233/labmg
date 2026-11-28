#!/bin/sh
# Run from the extracted LabOS project directory. Never overwrite a deployment's secrets.
set -eu
umask 077
new_secret() {
    value=$(od -An -v -tx1 -N "$1" /dev/urandom | tr -d '[:space:]')
    [ "${#value}" -eq "$((2 * $1))" ] || return 1
    printf '%s' "$value"
}
owner=$(new_secret 24)
db=$(new_secret 24)
redis=$(new_secret 24)
admin=$(new_secret 18)
token=$(new_secret 48)
(
    set -C
    cat > .env <<EOF
LABOS_DB_NAME=labos_wz
LABOS_DB_USER=labos_app
LABOS_POSTGRES_PASSWORD=$owner
LABOS_DB_PASSWORD=$db
LABOS_REDIS_PASSWORD=$redis
LABOS_ADMIN_PASSWORD=$admin
LABOS_TOKEN_SECRET=$token
LABOS_HTTP_PORT=8188
LABOS_BIND_ADDRESS=127.0.0.1
LABOS_PUBLIC_BASE_URL=
EOF
) || { echo '.env exists or cannot be created; no existing file was overwritten.' >&2; exit 1; }
printf '%s
' 'Created .env. Account: admin. Read LABOS_ADMIN_PASSWORD locally; do not share .env.'
