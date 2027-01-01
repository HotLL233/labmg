-- Explicit continuation of a pending legacy issue, without importing or posting stock.
BEGIN;
CREATE TABLE IF NOT EXISTS lab_legacy_issue_carry(
 archive_id bigint NOT NULL REFERENCES lab_legacy_material_archive(id),
 source_issue_id bigint NOT NULL CHECK(source_issue_id>0),
 target_issue_id bigint UNIQUE REFERENCES lab_issue(id) ON DELETE SET NULL,
 mapping_sha256 text NOT NULL CHECK(mapping_sha256 ~ '^[a-f0-9]{64}$'),
 created_by bigint NOT NULL REFERENCES sys_user(user_id),
 created_at timestamptz NOT NULL DEFAULT now(),
 PRIMARY KEY(archive_id,source_issue_id)
);
CREATE OR REPLACE FUNCTION lab_lock_material_restore() RETURNS void LANGUAGE plpgsql SECURITY INVOKER AS $$
BEGIN
 LOCK TABLE sys_user,sys_post,lab_material_category,lab_material_region,lab_material_supplier,lab_storage_place,lab_storage_environment,
  lab_material,lab_material_threshold,lab_number_rule,lab_request,lab_request_line,lab_request_revision,lab_stock_location,lab_stock,
  lab_arrival,lab_receipt,lab_movement,lab_issue,lab_issue_item,lab_movement_use,lab_stock_adjustment,lab_stock_location_event,
  lab_stock_unit,lab_stock_unit_event,lab_opening,lab_opening_item,lab_opening_import,lab_arrival_document,lab_material_attachment,
  lab_material_barcode,lab_idempotency,lab_number_allocation,lab_opening_state,lab_legacy_material_archive,lab_legacy_material_user,
  lab_material_restore_run,lab_material_restore_user,lab_material_snapshot_origin,lab_legacy_request_carry,lab_legacy_issue_carry IN SHARE ROW EXCLUSIVE MODE;
END $$;
COMMIT;
