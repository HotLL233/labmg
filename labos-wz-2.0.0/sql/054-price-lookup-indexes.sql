BEGIN;
-- Pending-state and cost correction lookups occur per physical stock identity.
CREATE INDEX lab_receipt_price_stock_state ON lab_receipt_price(stock_id,state);
CREATE INDEX lab_cost_correction_stock ON lab_cost_correction(stock_id);
COMMIT;
