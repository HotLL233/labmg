ALTER TABLE lab_issue
    ADD COLUMN IF NOT EXISTS batch_no TEXT NOT NULL DEFAULT '';

ALTER TABLE lab_material_opening_log
    ADD COLUMN IF NOT EXISTS remaining_note TEXT NOT NULL DEFAULT '';
