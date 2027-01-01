-- T23: preserve source and exit transitions for existing units; new transitions are appended, never renumbered.
BEGIN;
INSERT INTO lab_stock_unit_event(unit_id,movement_id,state)
 SELECT id,source_movement_id,'in_stock' FROM lab_stock_unit WHERE source_movement_id IS NOT NULL ON CONFLICT DO NOTHING;
INSERT INTO lab_stock_unit_event(unit_id,movement_id,state)
 SELECT id,exit_movement_id,state FROM lab_stock_unit WHERE exit_movement_id IS NOT NULL ON CONFLICT DO NOTHING;
CREATE OR REPLACE FUNCTION lab_track_unit() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
 IF TG_OP='INSERT' AND NEW.source_movement_id IS NOT NULL THEN
   INSERT INTO lab_stock_unit_event(unit_id,movement_id,state) VALUES(NEW.id,NEW.source_movement_id,'in_stock') ON CONFLICT DO NOTHING;
 ELSIF TG_OP='UPDATE' AND NEW.state IS DISTINCT FROM OLD.state AND NEW.exit_movement_id IS NOT NULL THEN
   INSERT INTO lab_stock_unit_event(unit_id,movement_id,state) VALUES(NEW.id,NEW.exit_movement_id,NEW.state) ON CONFLICT DO NOTHING;
 END IF;
 RETURN NEW;
END $$;
CREATE OR REPLACE TRIGGER lab_track_unit AFTER INSERT OR UPDATE OF state,exit_movement_id ON lab_stock_unit FOR EACH ROW EXECUTE FUNCTION lab_track_unit();
COMMIT;
