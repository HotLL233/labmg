-- Request-review metadata. Replay: add only missing nullable metadata; existing drafts remain editable and inventory is untouched.
BEGIN;
ALTER TABLE lab_request ADD COLUMN IF NOT EXISTS review_requested_by bigint REFERENCES sys_user(user_id),
 ADD COLUMN IF NOT EXISTS review_requested_at timestamptz,
 ADD COLUMN IF NOT EXISTS review_returned_by bigint REFERENCES sys_user(user_id),
 ADD COLUMN IF NOT EXISTS review_returned_at timestamptz,
 ADD COLUMN IF NOT EXISTS review_return_reason text NOT NULL DEFAULT '';
DO $$ BEGIN
 IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='lab_request'::regclass AND conname='lab_request_review_pair_check') THEN
   ALTER TABLE lab_request ADD CONSTRAINT lab_request_review_pair_check CHECK ((review_requested_by IS NULL) = (review_requested_at IS NULL));
 END IF;
 IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='lab_request'::regclass AND conname='lab_request_return_pair_check') THEN
   ALTER TABLE lab_request ADD CONSTRAINT lab_request_return_pair_check CHECK ((review_returned_by IS NULL) = (review_returned_at IS NULL));
 END IF;
 IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='lab_request'::regclass AND conname='lab_request_review_draft_check') THEN
   ALTER TABLE lab_request ADD CONSTRAINT lab_request_review_draft_check CHECK (status='draft' OR review_requested_at IS NULL);
 END IF;
 IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='lab_request'::regclass AND conname='lab_request_review_owner_check') THEN
   ALTER TABLE lab_request ADD CONSTRAINT lab_request_review_owner_check CHECK (review_requested_by IS NULL OR review_requested_by=created_by);
 END IF;
 IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='lab_request'::regclass AND conname='lab_request_review_exclusive_check') THEN
   ALTER TABLE lab_request ADD CONSTRAINT lab_request_review_exclusive_check CHECK (review_requested_at IS NULL OR review_returned_at IS NULL);
 END IF;
 IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='lab_request'::regclass AND conname='lab_request_review_return_reason_check') THEN
   ALTER TABLE lab_request ADD CONSTRAINT lab_request_review_return_reason_check CHECK ((review_returned_at IS NULL AND review_return_reason='') OR (review_returned_at IS NOT NULL AND length(btrim(review_return_reason))>0));
 END IF;
END $$;
CREATE INDEX IF NOT EXISTS lab_request_waiting_review ON lab_request(id) WHERE status='draft' AND review_requested_at IS NOT NULL;
COMMIT;
