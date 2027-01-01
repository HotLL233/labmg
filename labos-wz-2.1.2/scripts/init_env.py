"""Generate development/deployment secrets once; never overwrite an existing .env."""
from pathlib import Path
import secrets
root = Path(__file__).resolve().parents[1]
path = root / '.env'
if path.exists():
    raise SystemExit('.env already exists; not overwritten')
values = {
    'LABOS_DB_NAME': 'labos_wz', 'LABOS_DB_USER': 'labos_app',
    'LABOS_DB_PASSWORD': secrets.token_urlsafe(24),
    'LABOS_POSTGRES_PASSWORD': secrets.token_urlsafe(24),
    'LABOS_REDIS_PASSWORD': secrets.token_urlsafe(24),
    'LABOS_ADMIN_PASSWORD': secrets.token_urlsafe(18),
    'LABOS_TOKEN_SECRET': secrets.token_urlsafe(48),
    'LABOS_HTTP_PORT': '8188',
}
# Exclusive creation prevents accidental overwrite even when two setup commands race.
with path.open('x', encoding='utf-8', newline='\n') as env:
    env.write(''.join(f'{key}={value}\n' for key, value in values.items()))
path.chmod(0o600)
print('Created labos-wz/.env. Initial account: admin. Read LABOS_ADMIN_PASSWORD locally; do not commit this file.')
