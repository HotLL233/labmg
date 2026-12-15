-- Replay: replace the same trigger/function, reconcile only actual duplicates, create the unique index if missing.
BEGIN;
CREATE OR REPLACE FUNCTION lab_quality_demote(payload text) RETURNS text LANGUAGE SQL IMMUTABLE STRICT AS $$
 SELECT '{'||string_agg(to_json(k)::text||':'||CASE WHEN k='is_current' THEN '"否"' ELSE v::text END,',' ORDER BY ord)||'}'
 FROM json_each(payload::json) WITH ORDINALITY AS fields(k,v,ord)
$$;
LOCK TABLE lab_record IN SHARE ROW EXCLUSIVE MODE;
WITH old AS (SELECT id,row_number() OVER(PARTITION BY title,section ORDER BY updated_at DESC,id DESC) AS rn FROM lab_record
 WHERE module='quality' AND deleted_at IS NULL AND data::json->>'is_current'='是')
UPDATE lab_record r SET data=lab_quality_demote(r.data),version=r.version+1,updated_at=now() FROM old WHERE old.id=r.id AND old.rn>1;
CREATE UNIQUE INDEX IF NOT EXISTS lab_quality_single_current ON lab_record(title,section)
 WHERE module='quality' AND deleted_at IS NULL AND data::json->>'is_current'='是';
CREATE OR REPLACE FUNCTION lab_quality_current() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
 IF NEW.module='quality' AND NEW.deleted_at IS NULL AND NEW.data::json->>'is_current'='是' THEN
   PERFORM pg_advisory_xact_lock(74228,1);
   UPDATE lab_record SET data=lab_quality_demote(data),version=version+1,updated_at=now()
   WHERE module='quality' AND deleted_at IS NULL AND id<>NEW.id AND title=NEW.title AND section=NEW.section AND data::json->>'is_current'='是';
 END IF;
 RETURN NEW;
END $$;
CREATE OR REPLACE TRIGGER lab_quality_current BEFORE INSERT OR UPDATE OF title,section,data,deleted_at ON lab_record FOR EACH ROW EXECUTE FUNCTION lab_quality_current();
COMMIT;
