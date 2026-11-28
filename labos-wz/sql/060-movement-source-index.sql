-- Speed safe matching of receipt and reversal movements by their immutable sources.
BEGIN;
CREATE INDEX IF NOT EXISTS lab_movement_stock_source_id ON lab_movement(stock_id,source,id);
COMMIT;
