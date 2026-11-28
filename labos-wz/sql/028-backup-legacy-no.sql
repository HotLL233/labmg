-- Preserve a historical 002 request's NULL number during a validated restore; ordinary writes still allocate and cannot renumber.
BEGIN;
CREATE OR REPLACE FUNCTION lab_assign_number() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
 IF TG_OP='UPDATE' THEN
   IF (to_jsonb(NEW)->>TG_ARGV[1]) IS DISTINCT FROM (to_jsonb(OLD)->>TG_ARGV[1]) THEN RAISE EXCEPTION '已生成编号不可重编' USING ERRCODE='23514'; END IF;
 ELSIF TG_TABLE_NAME='lab_request' AND TG_ARGV[1]='no' AND (to_jsonb(NEW)->>'no') IS NULL AND current_setting('labos.restore_legacy_null_no',true)='on' THEN RETURN NEW;
 ELSIF TG_ARGV[1]='no' THEN NEW.no:=lab_reserve_number(TG_ARGV[0],NEW.no);
 ELSE NEW.code:=lab_reserve_number(TG_ARGV[0],NEW.code); END IF;
 RETURN NEW;
END $$;
COMMIT;
