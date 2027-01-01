BEGIN;

ALTER TABLE lab_material DROP CONSTRAINT IF EXISTS lab_material_material_type_check;
ALTER TABLE lab_material ADD CONSTRAINT lab_material_material_type_check
    CHECK (material_type IN ('试剂', '耗材', '标准品', '办公用品', '办公'));

COMMIT;
