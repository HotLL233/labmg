-- Idempotent: IF NOT EXISTS, insert missing seeds/history only; recreate functions/triggers without resetting counters or changing old codes. 005 is reserved for T27.
BEGIN;
CREATE TABLE IF NOT EXISTS lab_number_rule (
 kind varchar(16) PRIMARY KEY, label varchar(32) NOT NULL, template varchar(100) NOT NULL,
 padding integer NOT NULL CHECK(padding BETWEEN 1 AND 12), last_seq bigint NOT NULL DEFAULT 0,
 version integer NOT NULL DEFAULT 1, updated_by bigint REFERENCES sys_user(user_id), updated_at timestamptz, reason text
);
INSERT INTO lab_number_rule(kind,label,template,padding) VALUES
 ('catalog','物资编码','MAT-{YYYY}{MM}{DD}-{SEQ}',6),('request','申报单号','WZ-{YYYY}{MM}{DD}-{SEQ}',6),
 ('opening','期初单号','QC-{YYYY}{MM}{DD}-{SEQ}',6),('supplement','补录单号','BL-{YYYY}{MM}{DD}-{SEQ}',6),('unit','单件编号','LAB-{YYYY}{MM}{DD}-{SEQ}',6)
ON CONFLICT(kind) DO NOTHING;
CREATE TABLE IF NOT EXISTS lab_number_allocation (
 namespace varchar(16) NOT NULL,kind varchar(16) NOT NULL REFERENCES lab_number_rule(kind),seq bigint,
 code varchar(120) NOT NULL,created_at timestamptz NOT NULL DEFAULT now(), UNIQUE(kind,seq)
);
CREATE UNIQUE INDEX IF NOT EXISTS lab_number_code ON lab_number_allocation(namespace,lower(code));
DO $$ BEGIN
 IF NOT EXISTS(SELECT 1 FROM pg_constraint WHERE conrelid='lab_material'::regclass AND conname='lab_material_code_format_v2') THEN
   ALTER TABLE lab_material DROP CONSTRAINT lab_material_code_check;
   ALTER TABLE lab_material ALTER COLUMN code TYPE varchar(64);
   ALTER TABLE lab_material ADD CONSTRAINT lab_material_code_format_v2 CHECK (code ~ '^[A-Za-z0-9][A-Za-z0-9._/-]{0,63}$' OR code ~ '^[A-Z0-9_-]{1,40}$');
 END IF;
END $$;
ALTER TABLE lab_request ADD COLUMN IF NOT EXISTS no varchar(64);
CREATE UNIQUE INDEX IF NOT EXISTS lab_request_number ON lab_request(lower(no));
INSERT INTO lab_number_allocation(namespace,kind,code) SELECT 'catalog','catalog',code FROM lab_material ON CONFLICT DO NOTHING;
INSERT INTO lab_number_allocation(namespace,kind,code) SELECT 'unit','unit',code FROM lab_stock_unit ON CONFLICT DO NOTHING;
INSERT INTO lab_number_allocation(namespace,kind,code) SELECT 'request','request',no FROM lab_request WHERE no IS NOT NULL ON CONFLICT DO NOTHING;

CREATE OR REPLACE FUNCTION lab_reserve_number(k text, supplied text DEFAULT NULL) RETURNS text LANGUAGE plpgsql AS $$
DECLARE r lab_number_rule%ROWTYPE; ns text; v text; n bigint; utc timestamptz:=CURRENT_TIMESTAMP; d date;
BEGIN
 ns:=CASE WHEN k='supplement' THEN 'opening' ELSE k END;
 PERFORM pg_advisory_xact_lock(74209,hashtext(ns));
 SELECT * INTO STRICT r FROM lab_number_rule WHERE kind=k FOR UPDATE;
 IF supplied IS NOT NULL THEN
   INSERT INTO lab_number_allocation(namespace,kind,code) VALUES(ns,k,supplied); RETURN supplied;
 END IF;
 d:=(utc AT TIME ZONE 'UTC')::date; n:=r.last_seq;
 LOOP
   n:=n+1; IF n>=9007199254740991 THEN RAISE EXCEPTION '编号流水超限' USING ERRCODE='22003'; END IF;
   v:=replace(replace(replace(replace(r.template,'{YYYY}',to_char(d,'YYYY')),'{MM}',to_char(d,'MM')),'{DD}',to_char(d,'DD')),'{SEQ}',lpad(n::text,greatest(length(n::text),r.padding),'0'));
   IF length(v)>(CASE WHEN k='unit' THEN 120 ELSE 64 END) OR v !~ '^[A-Za-z0-9._/-]+$' THEN RAISE EXCEPTION '编号模板输出无效' USING ERRCODE='22023'; END IF;
   EXIT WHEN NOT EXISTS(SELECT 1 FROM lab_number_allocation WHERE namespace=ns AND lower(code)=lower(v));
 END LOOP;
 INSERT INTO lab_number_allocation(namespace,kind,seq,code) VALUES(ns,k,n,v);
 UPDATE lab_number_rule SET last_seq=n WHERE kind=k;
 RETURN v;
END $$;
CREATE OR REPLACE FUNCTION lab_assign_number() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
 IF TG_OP='UPDATE' THEN
   IF (to_jsonb(NEW)->>TG_ARGV[1]) IS DISTINCT FROM (to_jsonb(OLD)->>TG_ARGV[1]) THEN
     RAISE EXCEPTION '已生成编号不可重编' USING ERRCODE='23514';
   END IF;
 ELSIF TG_ARGV[1]='no' THEN NEW.no:=lab_reserve_number(TG_ARGV[0],NEW.no);
 ELSE NEW.code:=lab_reserve_number(TG_ARGV[0],NEW.code); END IF;
 RETURN NEW;
END $$;
CREATE OR REPLACE TRIGGER lab_catalog_number BEFORE INSERT OR UPDATE OF code ON lab_material FOR EACH ROW EXECUTE FUNCTION lab_assign_number('catalog','code');
CREATE OR REPLACE TRIGGER lab_request_number BEFORE INSERT OR UPDATE OF no ON lab_request FOR EACH ROW EXECUTE FUNCTION lab_assign_number('request','no');
CREATE OR REPLACE TRIGGER lab_unit_number BEFORE INSERT OR UPDATE OF code ON lab_stock_unit FOR EACH ROW EXECUTE FUNCTION lab_assign_number('unit','code');
COMMIT;
