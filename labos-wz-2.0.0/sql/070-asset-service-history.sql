BEGIN;

CREATE TABLE lab_asset_service_event (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    asset_id bigint NOT NULL REFERENCES lab_record(id) ON DELETE RESTRICT,
    kind text NOT NULL CHECK (kind IN ('calibration','maintenance')),
    occurred_on date NOT NULL,
    organization text NOT NULL,
    outcome text NOT NULL,
    reference_no text NOT NULL DEFAULT '',
    next_due_on date CHECK (next_due_on >= occurred_on),
    fault text NOT NULL DEFAULT '',
    work_done text NOT NULL DEFAULT '',
    note text NOT NULL DEFAULT '',
    is_current boolean NOT NULL DEFAULT false CHECK (NOT is_current OR kind='calibration'),
    created_by bigint NOT NULL REFERENCES sys_user(user_id),
    created_at timestamptz NOT NULL DEFAULT now(),
    ended_by bigint REFERENCES sys_user(user_id),
    ended_at timestamptz,
    end_reason text,
    replaces_id bigint UNIQUE,
    UNIQUE (asset_id,kind,id),
    FOREIGN KEY (asset_id,kind,replaces_id) REFERENCES lab_asset_service_event(asset_id,kind,id),
    CHECK ((kind='calibration' AND btrim(organization)<>'' AND outcome IN ('pass','fail','pending') AND fault='' AND work_done='')
        OR (kind='maintenance' AND btrim(fault)<>'' AND btrim(work_done)<>'' AND outcome IN ('repaired','unrepaired','recheck') AND next_due_on IS NULL)),
    CHECK ((ended_at IS NULL AND ended_by IS NULL AND end_reason IS NULL)
        OR (ended_at IS NOT NULL AND ended_by IS NOT NULL AND end_reason IS NOT NULL AND btrim(end_reason)<>'')),
    CHECK (replaces_id < id)
);
CREATE UNIQUE INDEX lab_asset_current_calibration ON lab_asset_service_event(asset_id) WHERE is_current;
CREATE INDEX lab_asset_service_timeline ON lab_asset_service_event(asset_id,occurred_on DESC,id DESC);

CREATE TABLE lab_asset_service_file (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    event_id bigint NOT NULL REFERENCES lab_asset_service_event(id) ON DELETE RESTRICT,
    original_name text NOT NULL,
    mime_type text NOT NULL CHECK (mime_type IN ('application/pdf','image/jpeg','image/png')),
    content bytea NOT NULL CHECK (octet_length(content) BETWEEN 1 AND 5242880),
    created_by bigint NOT NULL REFERENCES sys_user(user_id),
    created_at timestamptz NOT NULL DEFAULT now(),
    replaces_id bigint UNIQUE,
    UNIQUE (event_id,id),
    FOREIGN KEY (event_id,replaces_id) REFERENCES lab_asset_service_file(event_id,id),
    CHECK (replaces_id < id)
);

COMMIT;
