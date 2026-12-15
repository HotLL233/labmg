-- T36: account and post identities are locked for the duration of material restore mappings.
BEGIN;
CREATE OR REPLACE FUNCTION lab_lock_material_restore() RETURNS void LANGUAGE plpgsql SECURITY INVOKER AS $$
BEGIN
 LOCK TABLE sys_user,sys_post,lab_material_category,lab_material_region,lab_material_supplier,lab_storage_place,lab_storage_environment,
  lab_material,lab_material_threshold,lab_number_rule,lab_request,lab_request_line,lab_request_revision,lab_stock_location,lab_stock,
  lab_arrival,lab_receipt,lab_movement,lab_issue,lab_issue_item,lab_movement_use,lab_stock_adjustment,lab_stock_location_event,
  lab_stock_unit,lab_stock_unit_event,lab_opening,lab_opening_item,lab_opening_import,lab_arrival_document,lab_material_attachment,
  lab_material_barcode,lab_idempotency,lab_number_allocation,lab_opening_state IN SHARE ROW EXCLUSIVE MODE;
END $$;
COMMIT;
