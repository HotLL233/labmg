BEGIN;
-- Historical returns have no reliable provenance: keep their previously recorded amount fixed.
ALTER TABLE lab_stock_adjustment ADD COLUMN return_cost_mode text NOT NULL DEFAULT 'fixed'
 CHECK(return_cost_mode IN ('fixed','proportional') AND (return_cost_mode='fixed' OR kind='return'));
COMMIT;
