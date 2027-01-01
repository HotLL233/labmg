BEGIN;
-- The stock summary counts only dispatched loans; pending applications never change inventory.
CREATE INDEX lab_issue_stock_issued ON lab_issue(stock_id,id) WHERE status='issued';
COMMIT;
