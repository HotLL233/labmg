-- Supports exact unit provenance lookups when reconstructing historical loan baselines.
BEGIN;
CREATE INDEX lab_stock_unit_event_movement_state ON lab_stock_unit_event(movement_id,state,unit_id);
COMMIT;
