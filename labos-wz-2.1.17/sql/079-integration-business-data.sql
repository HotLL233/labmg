BEGIN;
ALTER TABLE lab_material_integration ADD COLUMN business_data boolean NOT NULL DEFAULT false;
COMMIT;
