BEGIN;
DO $$
BEGIN
  IF NOT EXISTS (
    SELECT 1 FROM pg_attribute
    WHERE attrelid = 'lab_material_category'::regclass AND attname = 'ledger_type' AND NOT attisdropped
  ) THEN
    ALTER TABLE lab_material_category
      ADD COLUMN ledger_type varchar(32) NOT NULL DEFAULT 'reagent_consumable'
      CHECK (ledger_type IN ('reagent_consumable', 'office'));
    UPDATE lab_material_category
    SET ledger_type = 'office'
    WHERE name ~ '办公|劳保';
  END IF;
END $$;
COMMIT;
