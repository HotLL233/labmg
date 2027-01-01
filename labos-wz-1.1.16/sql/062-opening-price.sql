BEGIN;
-- Positive ledger keys retain receipt identity; negative keys identify opening items.
ALTER TABLE lab_opening_item ADD COLUMN amount_pending boolean NOT NULL DEFAULT false,
 ADD CONSTRAINT lab_opening_pending_placeholder CHECK (NOT amount_pending OR (amount_cents=0 AND zero_amount_reason='')),
 ADD UNIQUE (id,movement_id,amount_pending);
ALTER TABLE lab_receipt_price DROP CONSTRAINT lab_receipt_price_receipt_id_stock_id_fkey,
 ADD COLUMN receipt_ref bigint GENERATED ALWAYS AS (CASE WHEN receipt_id>0 THEN receipt_id END) STORED,
 ADD COLUMN opening_ref bigint GENERATED ALWAYS AS (CASE WHEN receipt_id<0 THEN -receipt_id END) STORED,
 ADD COLUMN opening_movement_id bigint,
 ADD COLUMN opening_pending boolean GENERATED ALWAYS AS (CASE WHEN receipt_id<0 THEN true END) STORED,
 ADD CHECK ((receipt_id>0 AND opening_movement_id IS NULL) OR (receipt_id<0 AND opening_movement_id IS NOT NULL)),
 ADD FOREIGN KEY(receipt_ref,stock_id) REFERENCES lab_receipt(id,stock_id),
 ADD FOREIGN KEY(opening_ref,opening_movement_id,opening_pending) REFERENCES lab_opening_item(id,movement_id,amount_pending),
 ADD FOREIGN KEY(opening_movement_id,stock_id) REFERENCES lab_movement(id,stock_id),
 ADD UNIQUE(receipt_id,stock_id);
ALTER TABLE lab_cost_repricing DROP CONSTRAINT lab_cost_repricing_receipt_id_stock_id_fkey,
 ADD FOREIGN KEY(receipt_id,stock_id) REFERENCES lab_receipt_price(receipt_id,stock_id);
COMMIT;
