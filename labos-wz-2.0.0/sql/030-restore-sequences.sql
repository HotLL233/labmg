-- T36: advance only known material sequences and never rewind; invoker cannot name arbitrary objects.
BEGIN;
CREATE OR REPLACE FUNCTION lab_advance_restore_sequence(p_table text) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public AS $$
DECLARE seq regclass; highest bigint; last_value bigint; called boolean;
BEGIN
 IF NOT (p_table=ANY(ARRAY['lab_material_category','lab_material_region','lab_material_supplier','lab_storage_place','lab_storage_environment','lab_material',
 'lab_request','lab_request_line','lab_stock_location','lab_stock','lab_arrival','lab_receipt','lab_movement','lab_issue','lab_issue_item',
 'lab_stock_adjustment','lab_stock_location_event','lab_stock_unit','lab_stock_unit_event','lab_opening','lab_opening_item','lab_arrival_document',
 'lab_material_attachment','lab_material_barcode'])) THEN RAISE EXCEPTION '不允许调整此序列' USING ERRCODE='22023'; END IF;
 seq:=pg_get_serial_sequence(format('public.%I',p_table),'id')::regclass;
 IF seq IS NULL THEN RAISE EXCEPTION '物资序列缺失' USING ERRCODE='22023'; END IF;
 EXECUTE format('SELECT coalesce(max(id),0) FROM public.%I',p_table) INTO highest;
 EXECUTE format('SELECT last_value,is_called FROM %s',seq) INTO last_value,called;
 IF highest>0 AND (highest>last_value OR (highest=last_value AND NOT called)) THEN PERFORM setval(seq,highest,true); END IF;
END $$;
COMMIT;
