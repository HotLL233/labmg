-- T19: replay-safe read-path indexes; no rows or balances are modified.
BEGIN;
CREATE INDEX IF NOT EXISTS lab_stock_catalog_region ON lab_stock(material_id,region_id,warehouse,id);
CREATE INDEX IF NOT EXISTS lab_stock_region_warehouse ON lab_stock(region_id,warehouse,id);
COMMIT;
