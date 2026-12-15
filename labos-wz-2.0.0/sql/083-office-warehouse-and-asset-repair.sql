BEGIN;

ALTER TABLE lab_record ADD COLUMN IF NOT EXISTS maintenance_cycle_days integer;
ALTER TABLE lab_record ADD COLUMN IF NOT EXISTS maintenance_warn_days integer NOT NULL DEFAULT 15;
ALTER TABLE lab_record ADD COLUMN IF NOT EXISTS last_maintenance_on date;
ALTER TABLE lab_record ADD COLUMN IF NOT EXISTS next_maintenance_on date;
ALTER TABLE lab_record ADD COLUMN IF NOT EXISTS labflow_instrument_code varchar(64);

ALTER TABLE lab_asset_service_event DROP CONSTRAINT IF EXISTS lab_asset_service_event_kind_check;
ALTER TABLE lab_asset_service_event ADD CONSTRAINT lab_asset_service_event_kind_check
    CHECK (kind IN ('calibration', 'maintenance', 'repair'));
ALTER TABLE lab_asset_service_event DROP CONSTRAINT IF EXISTS lab_asset_service_event_check2;
ALTER TABLE lab_asset_service_event ADD CONSTRAINT lab_asset_service_event_check2
    CHECK (
        (kind = 'calibration' AND btrim(organization) <> '' AND outcome IN ('pass', 'fail', 'pending') AND fault = '' AND work_done = '')
        OR (kind = 'maintenance' AND btrim(work_done) <> '' AND outcome IN ('repaired', 'unrepaired', 'recheck'))
        OR (kind = 'repair' AND btrim(fault) <> '' AND btrim(work_done) <> '' AND outcome IN ('repaired', 'unrepaired', 'recheck'))
    );
ALTER TABLE lab_asset_service_event ADD COLUMN IF NOT EXISTS repair_cost_cents bigint;

COMMIT;
