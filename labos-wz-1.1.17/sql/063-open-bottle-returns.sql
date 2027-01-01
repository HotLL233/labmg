BEGIN;
ALTER TABLE lab_stock_adjustment ADD COLUMN bottle_opened_on date, ADD COLUMN bottle_balance_m bigint,
 ADD COLUMN bottle_exit_movement_id bigint UNIQUE,
 ADD FOREIGN KEY(bottle_exit_movement_id,stock_id) REFERENCES lab_movement(id,stock_id),
 ADD CHECK ((bottle_opened_on IS NULL AND bottle_balance_m IS NULL AND bottle_exit_movement_id IS NULL) OR
 (bottle_opened_on IS NOT NULL AND bottle_balance_m IS NOT NULL AND kind='return' AND direction='increase' AND issue_id IS NOT NULL
 AND qty_m BETWEEN 1 AND 1000 AND ((bottle_balance_m=qty_m AND bottle_exit_movement_id IS NULL) OR (bottle_balance_m=0 AND bottle_exit_movement_id IS NOT NULL))));
CREATE INDEX lab_open_bottle_stock ON lab_stock_adjustment(stock_id,id) WHERE bottle_balance_m>0;
COMMIT;
