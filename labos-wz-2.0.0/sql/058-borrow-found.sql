-- Audited recovery of previously lost or written-off items; original events remain immutable.
BEGIN;
ALTER TABLE lab_borrow_event DROP CONSTRAINT lab_borrow_event_kind_check;
ALTER TABLE lab_borrow_event ADD CONSTRAINT lab_borrow_event_kind_check CHECK(kind IN ('return','damage','loss','repair','writeoff','found'));
ALTER TABLE lab_borrow_event DROP CONSTRAINT lab_borrow_event_check;
ALTER TABLE lab_borrow_event ADD CONSTRAINT lab_borrow_event_check CHECK(
 (kind='return' AND report_id IS NULL AND adjustment_id IS NOT NULL) OR
 (kind IN ('damage','loss') AND report_id IS NULL AND adjustment_id IS NULL AND length(btrim(reason))>0) OR
 (kind IN ('repair','found') AND report_id IS NOT NULL AND adjustment_id IS NOT NULL AND length(btrim(reason))>0) OR
 (kind='writeoff' AND report_id IS NOT NULL AND adjustment_id IS NULL AND length(btrim(reason))>0)
);
COMMIT;
