BEGIN;
ALTER TABLE lab_guest_borrow ALTER COLUMN expected_return_date DROP NOT NULL;
COMMIT;
