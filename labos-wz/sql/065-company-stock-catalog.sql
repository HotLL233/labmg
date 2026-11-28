BEGIN;
ALTER TABLE lab_material ALTER COLUMN name TYPE varchar(200);
CREATE TABLE lab_purchase_catalog (
 code varchar(64) PRIMARY KEY,
 name varchar(200) NOT NULL,
 specification varchar(200) NOT NULL,
 unit varchar(30) NOT NULL,
 category_code varchar(64) NOT NULL,
 category_name varchar(200) NOT NULL,
 purchasable boolean NOT NULL
);
CREATE OR REPLACE VIEW lab_request_paper_line AS
 SELECT l.id,l.request_id AS "requestId",l.material_id AS "catalogId",l.snapshot->>'code' AS code,l.snapshot->>'name' AS name,
 coalesce(l.snapshot->>'spec',l.snapshot->>'specification','') AS spec,l.snapshot->>'unit' AS unit,
 l.category_id AS "categoryId",c.name AS "categoryName",l.region_id AS "regionId",g.name AS "regionName",l.warehouse,
 l.qty_m AS "qtyM",l.purpose,l.manufacturer,coalesce(l.snapshot->>'trackingMode','quantity') AS "trackingMode",
 coalesce(l.author_id,r.created_by) AS "authorId",u.nick_name AS "authorName",l.snapshot->>'purchaseCode' AS "purchaseCode"
 FROM lab_request_line l JOIN lab_request r ON r.id=l.request_id JOIN sys_user u ON u.user_id=coalesce(l.author_id,r.created_by)
 LEFT JOIN lab_material_category c ON c.id=l.category_id LEFT JOIN lab_material_region g ON g.id=l.region_id;
COMMIT;
