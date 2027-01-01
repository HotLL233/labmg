BEGIN;

CREATE TABLE IF NOT EXISTS lab_sso_config (
    id smallint PRIMARY KEY DEFAULT 1 CHECK (id = 1),
    enabled boolean NOT NULL DEFAULT false,
    labflow_base_url text NOT NULL DEFAULT 'http://127.0.0.1:8000',
    sso_secret text NOT NULL DEFAULT '',
    updated_by varchar(64) NOT NULL DEFAULT '',
    updated_at timestamptz NOT NULL DEFAULT now()
);

COMMIT;
