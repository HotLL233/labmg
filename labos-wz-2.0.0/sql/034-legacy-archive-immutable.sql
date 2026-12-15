-- T36: imported source history is append-only; restoration inserts archives but never rewrites or deletes them.
BEGIN;
CREATE OR REPLACE FUNCTION lab_legacy_material_immutable() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
 RAISE EXCEPTION '旧物资历史归档不可改写或删除' USING ERRCODE='23514';
END $$;
CREATE OR REPLACE TRIGGER lab_legacy_material_archive_immutable BEFORE UPDATE OR DELETE OR TRUNCATE ON lab_legacy_material_archive FOR EACH STATEMENT EXECUTE FUNCTION lab_legacy_material_immutable();
CREATE OR REPLACE TRIGGER lab_legacy_material_user_immutable BEFORE UPDATE OR DELETE OR TRUNCATE ON lab_legacy_material_user FOR EACH STATEMENT EXECUTE FUNCTION lab_legacy_material_immutable();
COMMIT;
