BEGIN;

ALTER TABLE sys_role ADD COLUMN wz_permission_version integer NOT NULL DEFAULT 1;

-- The old navigation row already exists on fresh and standard 0.1.2 installations.
-- Recreate it only if missing; preserve local labels, sort order and visibility.
INSERT INTO lab_ui_nav SELECT * FROM lab_ui_nav_defaults WHERE key='assets'
ON CONFLICT (key) DO NOTHING;

-- Restore the lab director's read/write duties from the platform defaults.
INSERT INTO sys_role_menu(role_id,menu_id)
SELECT r.role_id,m.menu_id FROM sys_role r CROSS JOIN sys_menu m
WHERE r.role_key='LAB_MANAGER' AND r.status='0' AND r.del_flag='0' AND m.status='0'
  AND m.perms IN ('records:read','records:write','records:assets:read','records:assets:write')
ON CONFLICT DO NOTHING;

CREATE TABLE lab_asset_stage_event (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    record_id bigint NOT NULL REFERENCES lab_record(id) ON DELETE CASCADE,
    stage text NOT NULL,
    note text NOT NULL,
    actor_id bigint REFERENCES sys_user(user_id),
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX lab_asset_stage_record_idx ON lab_asset_stage_event(record_id,id);

INSERT INTO lab_asset_stage_event(record_id,stage,note,created_at)
SELECT id,coalesce(nullif(section,''),'filing'),coalesce(data::json->>'event_note',''),updated_at
FROM lab_record WHERE module='assets';

COMMIT;
