BEGIN;
-- Migration 052 used an unnamed table check because the expression also references kind.
ALTER TABLE lab_stock_adjustment DROP CONSTRAINT lab_stock_adjustment_check2;
ALTER TABLE lab_stock_adjustment ADD CONSTRAINT lab_stock_adjustment_return_cost_mode_check
 CHECK (return_cost_mode IN ('fixed','proportional','cumulative') AND (return_cost_mode='fixed' OR kind='return'));
COMMIT;
