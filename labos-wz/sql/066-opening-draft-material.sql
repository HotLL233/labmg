BEGIN;
ALTER TABLE lab_opening_item
  ALTER COLUMN catalog_id DROP NOT NULL,
  ALTER COLUMN region_id DROP NOT NULL,
  ADD COLUMN draft_name varchar(200) NOT NULL DEFAULT '',
  ADD COLUMN draft_spec varchar(200) NOT NULL DEFAULT '',
  ADD COLUMN draft_unit varchar(20) NOT NULL DEFAULT '',
  ADD COLUMN draft_tracking varchar(8) NOT NULL DEFAULT '' CHECK (draft_tracking IN ('','quantity','unit')),
  ADD COLUMN draft_region varchar(80) NOT NULL DEFAULT '',
  ADD CONSTRAINT lab_opening_item_material_identity CHECK (
    (catalog_id IS NULL AND movement_id IS NULL AND btrim(draft_name) <> '' AND btrim(draft_unit) <> '') OR
    (catalog_id IS NOT NULL AND draft_name = '' AND draft_spec = '' AND draft_unit = '' AND draft_tracking = '')
  ),
  ADD CONSTRAINT lab_opening_item_region_identity CHECK (
    (region_id IS NULL AND movement_id IS NULL AND btrim(draft_region) <> '') OR
    (region_id IS NOT NULL AND draft_region = '')
  );
CREATE INDEX lab_opening_item_catalog_ref ON lab_opening_item(catalog_id) WHERE catalog_id IS NOT NULL;
COMMIT;
