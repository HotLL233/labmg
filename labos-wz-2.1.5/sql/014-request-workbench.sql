-- T12. Replay: convert the old exact numerics once (rename marks the conversion),
-- append only missing revision-1 snapshots, never reallocate an existing number.
BEGIN;
DO $$ BEGIN
 IF NOT EXISTS (SELECT 1 FROM pg_attribute WHERE attrelid='lab_request_line'::regclass AND attname='qty_m' AND NOT attisdropped) THEN
   ALTER TABLE lab_request_line RENAME quantity TO qty_m;
   ALTER TABLE lab_request_line RENAME received TO received_m;
   ALTER TABLE lab_request_line ALTER qty_m TYPE bigint USING (qty_m*1000)::bigint, ALTER received_m TYPE bigint USING (received_m*1000)::bigint,
     ALTER material_id DROP NOT NULL, DROP CONSTRAINT lab_request_line_request_id_material_id_key;
   ALTER TABLE lab_request ALTER title TYPE varchar(200), ALTER purpose TYPE varchar(5000), DROP CONSTRAINT lab_request_status_check, DROP CONSTRAINT lab_request_revision_check,
     ADD CHECK (status IN ('draft','submitted','partial','completed','cancelled')),
     ADD CHECK ((status='draft' AND revision=0) OR (status<>'draft' AND revision>=1));
 END IF;
END $$;
ALTER TABLE lab_request ADD COLUMN IF NOT EXISTS submitted_by bigint REFERENCES sys_user(user_id), ADD COLUMN IF NOT EXISTS submitted_at timestamptz;
ALTER TABLE lab_request_line ADD COLUMN IF NOT EXISTS version integer NOT NULL DEFAULT 1, ADD COLUMN IF NOT EXISTS author_id bigint REFERENCES sys_user(user_id),
 ADD COLUMN IF NOT EXISTS category_id bigint REFERENCES lab_material_category(id), ADD COLUMN IF NOT EXISTS region_id bigint REFERENCES lab_material_region(id),
 ADD COLUMN IF NOT EXISTS warehouse varchar(60) NOT NULL DEFAULT '', ADD COLUMN IF NOT EXISTS manufacturer varchar(300) NOT NULL DEFAULT '', ADD COLUMN IF NOT EXISTS purpose varchar(1000) NOT NULL DEFAULT '';
CREATE INDEX IF NOT EXISTS lab_request_items ON lab_request_line(request_id,id);
CREATE INDEX IF NOT EXISTS lab_request_material ON lab_request_line(material_id);
CREATE TABLE IF NOT EXISTS lab_request_revision (
 request_id bigint NOT NULL REFERENCES lab_request(id), revision integer NOT NULL CHECK(revision>0), snapshot text NOT NULL,
 reason text NOT NULL, actor_id bigint NOT NULL REFERENCES sys_user(user_id), created_at timestamptz NOT NULL DEFAULT now(), PRIMARY KEY(request_id,revision)
);
CREATE OR REPLACE FUNCTION lab_fixed_revision() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
 RAISE EXCEPTION '固定申报修订不可覆盖或删除' USING ERRCODE='23514'; END $$;
CREATE OR REPLACE TRIGGER lab_fixed_revision BEFORE UPDATE OR DELETE OR TRUNCATE ON lab_request_revision FOR EACH STATEMENT EXECUTE FUNCTION lab_fixed_revision();
CREATE OR REPLACE VIEW lab_request_paper_line AS
 SELECT l.id,l.request_id AS "requestId",l.material_id AS "catalogId",l.snapshot->>'code' AS code,l.snapshot->>'name' AS name,
 coalesce(l.snapshot->>'spec',l.snapshot->>'specification','') AS spec,l.snapshot->>'unit' AS unit,
 l.category_id AS "categoryId",c.name AS "categoryName",l.region_id AS "regionId",g.name AS "regionName",l.warehouse,
 l.qty_m AS "qtyM",l.purpose,l.manufacturer,coalesce(l.snapshot->>'trackingMode','quantity') AS "trackingMode",
 coalesce(l.author_id,r.created_by) AS "authorId",u.nick_name AS "authorName"
 FROM lab_request_line l JOIN lab_request r ON r.id=l.request_id JOIN sys_user u ON u.user_id=coalesce(l.author_id,r.created_by)
 LEFT JOIN lab_material_category c ON c.id=l.category_id LEFT JOIN lab_material_region g ON g.id=l.region_id;
CREATE OR REPLACE FUNCTION lab_request_paper(k bigint) RETURNS jsonb LANGUAGE sql STABLE AS $$
 SELECT jsonb_build_object('id',r.id,'no',r.no,'title',r.title,'description',r.purpose,'status','submitted','createdBy',r.created_by,
 'creatorName',u.nick_name,'createdAt',r.created_at,'submittedBy',coalesce(r.submitted_by,r.created_by),'submittedAt',coalesce(r.submitted_at,r.created_at),
 'revision',r.revision,'itemCount',count(l.id),'items',coalesce(jsonb_agg(to_jsonb(l) ORDER BY l.id) FILTER (WHERE l.id IS NOT NULL),'[]'::jsonb))
 FROM lab_request r JOIN sys_user u ON u.user_id=r.created_by LEFT JOIN lab_request_paper_line l ON l."requestId"=r.id WHERE r.id=k GROUP BY r.id,u.nick_name;
$$;
-- The old endpoint submitted directly. Use the actual stored line identity, not today's catalog.
INSERT INTO lab_request_revision(request_id,revision,snapshot,reason,actor_id,created_at)
 SELECT r.id,1,lab_request_paper(r.id)::text,'初次提交',r.created_by,r.created_at FROM lab_request r WHERE r.revision=1 AND NOT EXISTS (SELECT 1 FROM lab_request_revision h WHERE h.request_id=r.id);
LOCK TABLE sys_menu IN SHARE ROW EXCLUSIVE MODE;
INSERT INTO sys_menu(menu_name,parent_id,order_num,path,menu_type,visible,status,perms,create_by,create_time)
 SELECT '申报复核提交',3000,21,'','F','0','0','materials:request:submit','admin',now() WHERE NOT EXISTS (SELECT 1 FROM sys_menu WHERE perms='materials:request:submit');
COMMIT;
