-- Explicit, audited fixed-return corrections; dormant until complete replay support is enabled.
BEGIN;
CREATE UNIQUE INDEX lab_stock_adjustment_id_stock_movement ON lab_stock_adjustment(id,stock_id,movement_id);
CREATE TABLE lab_cost_return_override (
 repricing_id bigint NOT NULL,
 stock_id bigint NOT NULL,
 adjustment_id bigint NOT NULL,
 movement_id bigint NOT NULL,
 previous_cents bigint NOT NULL CHECK(previous_cents BETWEEN 0 AND 9007199254740991),
 corrected_cents bigint NOT NULL CHECK(corrected_cents BETWEEN 0 AND 9007199254740991),
 PRIMARY KEY(repricing_id,adjustment_id),
 FOREIGN KEY(repricing_id,stock_id) REFERENCES lab_cost_repricing(id,stock_id),
 FOREIGN KEY(adjustment_id,stock_id,movement_id) REFERENCES lab_stock_adjustment(id,stock_id,movement_id),
 CHECK(previous_cents<>corrected_cents)
);
CREATE INDEX lab_cost_return_override_stock ON lab_cost_return_override(stock_id,repricing_id);
CREATE OR REPLACE FUNCTION lab_lock_material_restore() RETURNS void LANGUAGE plpgsql SECURITY INVOKER AS $$
BEGIN
 LOCK TABLE sys_user,sys_post,sys_dept,lab_material_category,lab_material_region,lab_material_supplier,lab_storage_place,lab_storage_environment,
  lab_material,lab_material_family,lab_material_family_member,lab_material_threshold,lab_number_rule,lab_request,lab_request_line,lab_request_revision,lab_stock_location,lab_stock,
  lab_arrival,lab_receipt,lab_receipt_price,lab_cost_repricing,lab_movement,lab_cost_correction,lab_issue,lab_issue_item,lab_movement_use,lab_stock_adjustment,lab_stock_location_event,
  lab_stock_unit,lab_stock_unit_event,lab_opening,lab_opening_item,lab_opening_import,lab_arrival_document,lab_material_attachment,
  lab_material_barcode,lab_idempotency,lab_number_allocation,lab_opening_state,lab_legacy_material_archive,lab_legacy_material_user,
  lab_material_restore_run,lab_material_restore_user,lab_material_snapshot_origin,lab_legacy_request_carry,lab_legacy_issue_carry,lab_guest_borrow,lab_inventory_count,lab_inventory_count_line,lab_borrow_tracking,lab_borrow_event,lab_borrow_event_unit,lab_cost_return_override IN SHARE ROW EXCLUSIVE MODE;
END $$;
COMMIT;
