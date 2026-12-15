-- Preserve historic request IDs for existing QR/hash links without copying old inventory into live stock.
BEGIN;
CREATE OR REPLACE FUNCTION lab_reserve_archived_request_ids() RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public AS $$
DECLARE seq regclass; highest bigint; last_value bigint; called boolean;
BEGIN
 seq:=pg_get_serial_sequence('public.lab_request','id')::regclass;
 SELECT coalesce(max((r->>'id')::bigint),0) INTO highest FROM public.lab_legacy_material_archive a
 CROSS JOIN LATERAL jsonb_array_elements(a.payload::jsonb #> '{data,material_requests}') AS r;
 IF highest>=9007199254740991 THEN RAISE EXCEPTION '旧申报编号超出可安全分配范围' USING ERRCODE='22003'; END IF;
 EXECUTE format('SELECT last_value,is_called FROM %s',seq) INTO last_value,called;
 IF highest>0 AND (highest>last_value OR (highest=last_value AND NOT called)) THEN PERFORM setval(seq,highest,true); END IF;
END $$;
COMMIT;
