BEGIN;
-- Repricing is dormant in the preceding version. Never guess an event boundary for nonempty data.
DO $$ BEGIN
 IF EXISTS(SELECT 1 FROM lab_cost_repricing) THEN
  RAISE EXCEPTION '补价事件缺少流水边界，请核对后升级' USING ERRCODE='55000';
 END IF;
END $$;
ALTER TABLE lab_cost_repricing ADD COLUMN through_movement_id bigint NOT NULL;
ALTER TABLE lab_cost_repricing ADD CONSTRAINT lab_cost_repricing_through_stock_fk
 FOREIGN KEY(through_movement_id,stock_id) REFERENCES lab_movement(id,stock_id);
COMMIT;
