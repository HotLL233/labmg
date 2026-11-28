-- T16. Additive and replayable. No historical receipt or ledger entry is replaced.
BEGIN;
ALTER TABLE lab_request_line ADD COLUMN IF NOT EXISTS closed_m bigint NOT NULL DEFAULT 0 CHECK(closed_m>=0 AND closed_m+received_m<=qty_m);
ALTER TABLE lab_stock_unit ADD COLUMN IF NOT EXISTS state text NOT NULL DEFAULT 'in_stock' CHECK(state IN ('in_stock','issued','reversed')),
 ADD COLUMN IF NOT EXISTS exit_movement_id bigint REFERENCES lab_movement(id);
ALTER TABLE lab_receipt DROP CONSTRAINT IF EXISTS lab_receipt_amount_check;
DO $$ BEGIN IF NOT EXISTS(SELECT FROM pg_constraint WHERE conrelid='lab_receipt'::regclass AND conname='lab_event_quantities') THEN
 ALTER TABLE lab_receipt ADD CONSTRAINT lab_event_quantities CHECK (
 (type='acceptance' AND qty_m>0 AND amount_cents>=0 AND stock_id IS NOT NULL) OR
 (type='rejection' AND rejected_m>0 AND qty_m=0 AND amount_cents=0) OR (type='close' AND closed_m>0 AND qty_m=0 AND amount_cents=0) OR
 (type IN ('reversal','withdrawal') AND qty_m<0 AND amount_cents<=0 AND original_id IS NOT NULL)); END IF; END $$;
CREATE TABLE IF NOT EXISTS lab_movement_use(inbound_id bigint NOT NULL REFERENCES lab_movement(id),outbound_id bigint NOT NULL REFERENCES lab_movement(id),qty_m bigint NOT NULL CHECK(qty_m>0),PRIMARY KEY(inbound_id,outbound_id));
LOCK TABLE sys_menu IN SHARE ROW EXCLUSIVE MODE;
INSERT INTO sys_menu(menu_name,parent_id,order_num,path,menu_type,visible,status,perms,create_by,create_time)
 SELECT n,3000,25,'','F','0','0',p,'admin',now() FROM (VALUES('差缺结案','materials:receipt:close'),('整笔冲正','materials:receipt:reverse')) k(n,p) WHERE NOT EXISTS(SELECT FROM sys_menu WHERE perms=p);
COMMIT;
