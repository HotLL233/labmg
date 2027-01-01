BEGIN;

CREATE EXTENSION IF NOT EXISTS pg_trgm;

-- 1. Trigger bottleneck: fix lab_barcode_unit_guard full table scan on every unit insert
CREATE UNIQUE INDEX IF NOT EXISTS idx_lab_material_barcode_lower_code
    ON lab_material_barcode (lower(code));

-- 2. Company purchase catalog (14k-200k rows): default sort + category
-- (Search queries are served from in-memory PurchaseCatalogIndex; omit unused GIN trigram index to avoid import write amplification.)
CREATE INDEX IF NOT EXISTS idx_lab_purchase_catalog_sort
    ON lab_purchase_catalog (purchasable DESC, code);
CREATE INDEX IF NOT EXISTS idx_lab_purchase_catalog_cat_code
    ON lab_purchase_catalog (category_code);
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'labos_app') THEN
        EXECUTE 'GRANT TRUNCATE ON lab_purchase_catalog TO labos_app';
    END IF;
END $$;

-- 3. Material catalog & dicts: case-insensitive match + filters + trigram search
CREATE INDEX IF NOT EXISTS idx_lab_material_lower_spec_key
    ON lab_material (lower(btrim(name)), lower(btrim(specification)), lower(btrim(unit)), tracking_mode);
CREATE INDEX IF NOT EXISTS idx_lab_material_lower_identity
    ON lab_material (lower(name), lower(specification), lower(unit));
CREATE INDEX IF NOT EXISTS idx_lab_material_active_cat_track
    ON lab_material (active, category_id, tracking_mode, id DESC);
CREATE INDEX IF NOT EXISTS idx_lab_material_supplier_ref
    ON lab_material (supplier_id) WHERE supplier_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_lab_material_search_trgm
    ON lab_material USING gin (
        lower(code || ' ' || name || ' ' || specification || ' ' || COALESCE(cas_number, '')) gin_trgm_ops
    );
CREATE INDEX IF NOT EXISTS idx_lab_material_category_lower_name
    ON lab_material_category (lower(name));
CREATE INDEX IF NOT EXISTS idx_lab_material_region_lower_name
    ON lab_material_region (lower(name));
CREATE INDEX IF NOT EXISTS idx_lab_material_family_name_trgm
    ON lab_material_family USING gin (lower(name) gin_trgm_ops);

-- 4. Stock, units, movements, adjustments
CREATE INDEX IF NOT EXISTS idx_lab_stock_pos_material
    ON lab_stock (material_id, id) INCLUDE (qty_m, amount_cents) WHERE qty_m > 0;
CREATE INDEX IF NOT EXISTS idx_lab_stock_pos_expiry
    ON lab_stock (expiry_date ASC NULLS LAST, id DESC) WHERE qty_m > 0;
CREATE INDEX IF NOT EXISTS idx_lab_stock_warehouse_id
    ON lab_stock (warehouse, id DESC);
CREATE INDEX IF NOT EXISTS idx_lab_stock_storage_place
    ON lab_stock (storage_place_id) WHERE storage_place_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_lab_stock_text_trgm
    ON lab_stock USING gin (lower(COALESCE(batch, '') || ' ' || COALESCE(location, '') || ' ' || COALESCE(manufacturer, '')) gin_trgm_ops);

CREATE INDEX IF NOT EXISTS idx_lab_stock_unit_stock_state
    ON lab_stock_unit (stock_id, state, id);
CREATE INDEX IF NOT EXISTS idx_lab_stock_unit_src_mv
    ON lab_stock_unit (source_movement_id) WHERE source_movement_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_lab_stock_unit_exit_mv
    ON lab_stock_unit (exit_movement_id) WHERE exit_movement_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_lab_stock_unit_code_trgm
    ON lab_stock_unit USING gin (lower(code) gin_trgm_ops);

CREATE INDEX IF NOT EXISTS idx_lab_movement_source_prefix
    ON lab_movement ((split_part(source, ':', 1)), id DESC);
CREATE INDEX IF NOT EXISTS idx_lab_movement_created_id
    ON lab_movement (created_at DESC, id DESC);
CREATE INDEX IF NOT EXISTS idx_lab_movement_loc_hist
    ON lab_movement (stock_id, id DESC)
    WHERE location_snapshot IS NOT NULL AND location_snapshot <> '';
CREATE INDEX IF NOT EXISTS idx_lab_movement_use_outbound
    ON lab_movement_use (outbound_id);
CREATE INDEX IF NOT EXISTS idx_lab_stock_adjustment_stock_id
    ON lab_stock_adjustment (stock_id, id DESC);

-- 5. Requests, arrivals, receipts, issues, borrow incidents, openings, prices
CREATE INDEX IF NOT EXISTS idx_lab_request_status_id
    ON lab_request (status, id DESC);
CREATE INDEX IF NOT EXISTS idx_lab_request_created_id
    ON lab_request (created_at DESC, id DESC);
CREATE INDEX IF NOT EXISTS idx_lab_request_scope_status_id
    ON lab_request (scope, status, id DESC);
CREATE INDEX IF NOT EXISTS idx_lab_request_collab_open
    ON lab_request (id DESC) WHERE collaborative_open = true;
CREATE INDEX IF NOT EXISTS idx_lab_request_search_trgm
    ON lab_request USING gin (lower(COALESCE(no, '') || ' ' || COALESCE(title, '') || ' ' || COALESCE(purpose, '')) gin_trgm_ops);

-- Note: lab_request_line(material_id) is already indexed by lab_request_material (sql/014)
CREATE INDEX IF NOT EXISTS idx_lab_request_line_open
    ON lab_request_line (request_id) WHERE qty_m > received_m + closed_m;
CREATE INDEX IF NOT EXISTS idx_lab_request_line_cat_reg
    ON lab_request_line (category_id, region_id);

CREATE INDEX IF NOT EXISTS idx_lab_arrival_request_id
    ON lab_arrival (request_id, id DESC);
CREATE INDEX IF NOT EXISTS idx_lab_arrival_status_id
    ON lab_arrival (status, id DESC);

CREATE INDEX IF NOT EXISTS idx_lab_receipt_stock_id
    ON lab_receipt (stock_id, id DESC);
CREATE INDEX IF NOT EXISTS idx_lab_receipt_line_id_desc
    ON lab_receipt (line_id, id DESC);
CREATE INDEX IF NOT EXISTS idx_lab_receipt_acceptance_id
    ON lab_receipt (id DESC) WHERE type = 'acceptance';
CREATE INDEX IF NOT EXISTS idx_lab_receipt_acceptance_stock
    ON lab_receipt (stock_id, id DESC) WHERE type = 'acceptance';

CREATE INDEX IF NOT EXISTS idx_lab_issue_batch_no
    ON lab_issue (batch_no) WHERE batch_no <> '';
CREATE INDEX IF NOT EXISTS idx_lab_issue_status_id
    ON lab_issue (status, id DESC);
CREATE INDEX IF NOT EXISTS idx_lab_issue_creator_status_id
    ON lab_issue (created_by, status, id DESC);
CREATE INDEX IF NOT EXISTS idx_lab_issue_stock_id_desc
    ON lab_issue (stock_id, id DESC);
CREATE INDEX IF NOT EXISTS idx_lab_issue_created_id
    ON lab_issue (created_at DESC, id DESC);
CREATE INDEX IF NOT EXISTS idx_lab_issue_issued_id
    ON lab_issue (id) WHERE status = 'issued';
CREATE INDEX IF NOT EXISTS idx_lab_issue_purpose_trgm
    ON lab_issue USING gin (lower(purpose) gin_trgm_ops);

CREATE INDEX IF NOT EXISTS idx_lab_borrow_event_report_id
    ON lab_borrow_event (report_id) WHERE report_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_lab_borrow_event_incident
    ON lab_borrow_event (kind, id DESC) WHERE kind IN ('damage', 'loss');
CREATE INDEX IF NOT EXISTS idx_lab_borrow_tracking_stock
    ON lab_borrow_tracking (stock_id);
CREATE INDEX IF NOT EXISTS idx_lab_guest_borrow_stock
    ON lab_guest_borrow (stock_id);
CREATE INDEX IF NOT EXISTS idx_lab_guest_borrow_unit
    ON lab_guest_borrow (unit_id) WHERE unit_id IS NOT NULL;

CREATE INDEX IF NOT EXISTS idx_lab_opening_status_id
    ON lab_opening (status, id DESC);
CREATE INDEX IF NOT EXISTS idx_lab_opening_item_region
    ON lab_opening_item (region_id) WHERE region_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_lab_receipt_price_state_recent
    ON lab_receipt_price (state, updated_at DESC, receipt_id DESC);
CREATE INDEX IF NOT EXISTS idx_lab_receipt_price_recent
    ON lab_receipt_price (updated_at DESC, receipt_id DESC);
CREATE INDEX IF NOT EXISTS idx_lab_cost_repricing_stock
    ON lab_cost_repricing (stock_id);
CREATE INDEX IF NOT EXISTS idx_lab_material_watch_action_defer
    ON lab_material_watch_action (id DESC) WHERE action = 'defer';

-- 6. Assets, service history, audit, attachments, notifications, platform RBAC
CREATE INDEX IF NOT EXISTS idx_lab_record_module_recent
    ON lab_record (module, updated_at DESC, id DESC) WHERE deleted_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_lab_record_asset_maint
    ON lab_record (next_maintenance_on ASC, id ASC)
    WHERE deleted_at IS NULL AND module = 'assets' AND next_maintenance_on IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_lab_record_labflow_code
    ON lab_record (labflow_instrument_code)
    WHERE deleted_at IS NULL AND labflow_instrument_code IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_lab_record_search_trgm
    ON lab_record USING gin (
        lower(COALESCE(title, '') || ' ' || COALESCE(code, '') || ' ' || COALESCE(category, '') || ' ' || COALESCE(owner, '') || ' ' || COALESCE(status, '')) gin_trgm_ops
    ) WHERE deleted_at IS NULL;

CREATE INDEX IF NOT EXISTS idx_lab_asset_service_repair
    ON lab_asset_service_event (asset_id) INCLUDE (repair_cost_cents)
    WHERE kind = 'repair' AND ended_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_lab_asset_service_kind_timeline
    ON lab_asset_service_event (asset_id, kind, occurred_on DESC, id DESC);

CREATE INDEX IF NOT EXISTS idx_lab_audit_event_entity_id_recent
    ON lab_audit_event (entity, entity_id, created_at DESC, id DESC);
CREATE INDEX IF NOT EXISTS idx_lab_material_attachment_active
    ON lab_material_attachment (id DESC) WHERE active = true;

CREATE INDEX IF NOT EXISTS idx_notification_events_claim
    ON notification_events (next_attempt_at, id) WHERE status IN ('pending', 'retry');
CREATE INDEX IF NOT EXISTS idx_notification_events_stale
    ON notification_events (processing_started_at) WHERE status = 'processing';
CREATE INDEX IF NOT EXISTS idx_notification_events_status_id
    ON notification_events (status, id DESC);
CREATE INDEX IF NOT EXISTS idx_in_app_notifications_user_read_id
    ON in_app_notifications (user_id, is_read ASC, id DESC);
CREATE INDEX IF NOT EXISTS idx_in_app_notifications_unread
    ON in_app_notifications (user_id, id DESC) WHERE is_read = false;
CREATE INDEX IF NOT EXISTS idx_in_app_notifications_text_trgm
    ON in_app_notifications USING gin (lower(title || ' ' || body) gin_trgm_ops);
CREATE INDEX IF NOT EXISTS idx_notification_deliveries_channel
    ON notification_deliveries (channel_id);
CREATE INDEX IF NOT EXISTS idx_notification_retry_audit_event
    ON notification_retry_audit (event_id, id DESC);

CREATE INDEX IF NOT EXISTS idx_sys_user_lower_name_active
    ON sys_user (lower(user_name)) WHERE del_flag = '0';
CREATE INDEX IF NOT EXISTS idx_sys_config_key
    ON sys_config (config_key);
CREATE INDEX IF NOT EXISTS idx_sys_role_key_active
    ON sys_role (role_key) WHERE del_flag = '0';
CREATE INDEX IF NOT EXISTS idx_sys_menu_perms_active
    ON sys_menu (perms) WHERE status = '0' AND perms IS NOT NULL AND perms <> '';
CREATE INDEX IF NOT EXISTS idx_sys_user_role_role
    ON sys_user_role (role_id);
CREATE INDEX IF NOT EXISTS idx_sys_role_menu_menu
    ON sys_role_menu (menu_id);

-- 7. Drop 3 duplicate/redundant indexes (reduce write amplification)
DROP INDEX IF EXISTS lab_borrow_event_issue;
DROP INDEX IF EXISTS lab_cost_repricing_receipt;
DROP INDEX IF EXISTS lab_inventory_count_created;

-- 8. Persist size_bytes on attachment tables to avoid TOAST decompression on list endpoints
ALTER TABLE lab_material_attachment ADD COLUMN IF NOT EXISTS size_bytes bigint;
UPDATE lab_material_attachment SET size_bytes = octet_length(content) WHERE size_bytes IS NULL;
ALTER TABLE lab_asset_service_file ADD COLUMN IF NOT EXISTS size_bytes bigint;
UPDATE lab_asset_service_file SET size_bytes = octet_length(content) WHERE size_bytes IS NULL;
ALTER TABLE lab_record_file ADD COLUMN IF NOT EXISTS size_bytes bigint;
UPDATE lab_record_file SET size_bytes = octet_length(content) WHERE size_bytes IS NULL;

-- 9. Shard lab_stock_row() advisory lock by stock location identity (matches sql/022 signature)
CREATE OR REPLACE FUNCTION lab_stock_row(m bigint,r bigint,w text,b text,e date,f text) RETURNS bigint LANGUAGE plpgsql AS $$
DECLARE k bigint; pos lab_stock_location%ROWTYPE; BEGIN
 PERFORM pg_advisory_xact_lock(74207, hashtext(concat_ws(E'\x1f', m::text, COALESCE(r::text, ''), w, b, COALESCE(e::text, ''))));
 INSERT INTO lab_stock_location(material_id,region_id,warehouse,batch,expiry_date) VALUES(m,r,w,b,e) ON CONFLICT DO NOTHING;
 SELECT * INTO STRICT pos FROM lab_stock_location WHERE material_id=m AND region_id IS NOT DISTINCT FROM r AND warehouse=w AND batch=b AND expiry_date IS NOT DISTINCT FROM e FOR UPDATE;
 IF pos.conflicted THEN RAISE EXCEPTION '批次库位存在历史冲突，请先登记位置并核对' USING ERRCODE='23514'; END IF;
 INSERT INTO lab_stock(material_id,region_id,warehouse,batch,expiry_date,manufacturer,location,location_version,storage_place_id)
 VALUES(m,r,w,b,e,f,pos.location,pos.version,pos.place_id) ON CONFLICT DO NOTHING;
 SELECT id INTO STRICT k FROM lab_stock WHERE material_id=m AND region_id IS NOT DISTINCT FROM r AND warehouse=w AND batch=b AND expiry_date IS NOT DISTINCT FROM e AND manufacturer=f FOR UPDATE;
 RETURN k;
END $$;

-- 10. Rewrite lab_material_watch_candidates view to avoid non-sargable concat('receipt:', r.id) join
CREATE OR REPLACE VIEW lab_material_watch_candidates AS
WITH stocks AS (
    SELECT s.id,s.material_id,s.qty_m,s.expiry_date,t.min_stock_m,t.expiry_warning_days,
           coalesce(item.idle_days,category.idle_days,cfg.idle_days) AS idle_days,
           sum(s.qty_m) OVER (PARTITION BY s.material_id) AS total_qty,
           row_number() OVER (PARTITION BY s.material_id ORDER BY (s.qty_m>0) DESC,s.id) AS first_batch
    FROM lab_stock s JOIN lab_material m ON m.id=s.material_id AND m.active
    LEFT JOIN lab_material_threshold t ON t.material_id=m.id
    LEFT JOIN lab_material_watch_rule item ON item.kind='catalog' AND item.target_id=m.id
    LEFT JOIN lab_material_watch_rule category ON category.kind='category' AND category.target_id=m.category_id
    CROSS JOIN lab_material_watch_settings cfg
), unallocated AS (
    SELECT v.id,v.stock_id,st.material_id,st.qty_m AS balance,st.idle_days,
           greatest(v.qty_m-coalesce(usage.used_qty,0),0) AS left_qty,
           CASE WHEN r.id IS NOT NULL THEN r.event_date WHEN oi.id IS NOT NULL THEN op.event_date
                WHEN v.source LIKE 'receipt:%' OR v.source LIKE 'opening:%' THEN NULL
                ELSE (v.created_at AT TIME ZONE 'Asia/Shanghai')::date END AS inbound_on,
           (v.source LIKE 'receipt:%' OR v.source LIKE 'opening:%') AS inbound
    FROM lab_movement v JOIN stocks st ON st.id=v.stock_id AND st.qty_m>0 AND st.idle_days IS NOT NULL
    LEFT JOIN LATERAL (SELECT sum(u.qty_m) AS used_qty FROM lab_movement_use u WHERE u.inbound_id=v.id) usage ON true
    LEFT JOIN lab_receipt r ON v.source ~ '^receipt:[0-9]+$' AND r.id = substring(v.source FROM 9)::bigint
    LEFT JOIN lab_opening_item oi ON oi.movement_id=v.id LEFT JOIN lab_opening op ON op.id=oi.opening_id
    WHERE v.qty_m>0 AND (r.id IS NULL OR NOT EXISTS(SELECT 1 FROM lab_receipt undo WHERE undo.original_id=r.id))
), residuals AS (
    SELECT *, least(left_qty,greatest(balance-coalesce(sum(left_qty) OVER (PARTITION BY stock_id ORDER BY id DESC ROWS BETWEEN UNBOUNDED PRECEDING AND 1 PRECEDING),0),0)) AS remaining
    FROM unallocated
)
SELECT concat('idle-',id) AS warning_key,'idle'::text AS kind,stock_id,material_id,inbound_on,inbound_on+idle_days AS due_on,remaining AS qty_m
FROM residuals WHERE inbound AND remaining>0 AND inbound_on IS NOT NULL
UNION ALL
SELECT concat('unknown-',id),'unknown',stock_id,material_id,NULL,NULL,remaining
FROM residuals WHERE inbound AND remaining>0 AND inbound_on IS NULL
UNION ALL
SELECT concat('unknown-stock-',st.id),'unknown',st.id,st.material_id,NULL,NULL,st.qty_m
FROM stocks st WHERE st.qty_m>0 AND st.idle_days IS NOT NULL AND NOT EXISTS(SELECT 1 FROM lab_movement v WHERE v.stock_id=st.id AND v.qty_m>0)
UNION ALL
SELECT concat('expiry-',id),'expiry',id,material_id,NULL,expiry_date-coalesce(expiry_warning_days,0),qty_m
FROM stocks WHERE qty_m>0 AND expiry_date IS NOT NULL
UNION ALL
SELECT concat('low-',material_id),'low',id,material_id,NULL,NULL,total_qty
FROM stocks WHERE first_batch=1 AND total_qty<min_stock_m;

COMMIT;
