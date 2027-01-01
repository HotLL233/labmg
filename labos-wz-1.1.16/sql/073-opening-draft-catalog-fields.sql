BEGIN;
ALTER TABLE lab_opening_item
  DROP CONSTRAINT lab_opening_item_material_identity,
  ADD COLUMN draft_category varchar(80) NOT NULL DEFAULT '',
  ADD COLUMN draft_cas_number varchar(12) NOT NULL DEFAULT '',
  ADD COLUMN draft_purity varchar(100) NOT NULL DEFAULT '',
  ADD COLUMN draft_storage_conditions varchar(300) NOT NULL DEFAULT '',
  ADD COLUMN draft_sds_url varchar(1000) NOT NULL DEFAULT '',
  ADD COLUMN draft_catalog_remark varchar(1000) NOT NULL DEFAULT '',
  ADD CONSTRAINT lab_opening_item_material_identity CHECK (
    (catalog_id IS NULL AND movement_id IS NULL AND btrim(draft_name) <> '' AND btrim(draft_unit) <> '') OR
    (catalog_id IS NOT NULL AND draft_name = '' AND draft_spec = '' AND draft_unit = '' AND draft_tracking = ''
      AND draft_category = '' AND draft_cas_number = '' AND draft_purity = ''
      AND draft_storage_conditions = '' AND draft_sds_url = '' AND draft_catalog_remark = '')
  );
COMMIT;
