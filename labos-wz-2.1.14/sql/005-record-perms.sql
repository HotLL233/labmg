-- Idempotency: serialize catalog seeding; reuse existing keys and parents; do not assign permissions to any role.
-- T03: 21 record-module and 121 partition action keys + three record API gates; the pre-existing materials:read is not duplicated.
BEGIN;
LOCK TABLE sys_menu IN SHARE ROW EXCLUSIVE MODE;
DO $$
DECLARE root_id bigint; group_id bigint; m record; s text; a text; perm text;
BEGIN
 SELECT menu_id INTO root_id FROM sys_menu WHERE parent_id=0 AND menu_type='M' AND path='lab-record-access';
 IF root_id IS NULL THEN
   INSERT INTO sys_menu(menu_name,parent_id,path,menu_type,visible,status,create_by,create_time) VALUES('实验室记录授权',0,'lab-record-access','M','1','0','admin',now()) RETURNING menu_id INTO root_id;
 END IF;
 FOREACH a IN ARRAY ARRAY['read','write','delete'] LOOP
   perm:='records:'||a;
   INSERT INTO sys_menu(menu_name,parent_id,path,menu_type,visible,status,perms,create_by,create_time) SELECT '记录接口 '||a,root_id,'','F','1','0',perm,'admin',now() WHERE NOT EXISTS(SELECT 1 FROM sys_menu WHERE perms=perm);
 END LOOP;
 FOR m IN SELECT * FROM (VALUES
   ('archives','资料档案',ARRAY['detection_records','sample_registration','method','quality','project','equipment','personnel']),
   ('templates','电子模板',ARRAY['equipment_use','sample_receipt','reagent_inout','calibration','maintenance']),
   ('finance','收支管理',ARRAY['income','expense','budget']),
   ('assets','设备管理',ARRAY['purchase','acceptance','filing','calibration','active','check','maintenance','abnormal','retired']),
   ('materials','历史物资',ARRAY['reagent','consumable','standard','inbound','outbound','inventory','supplier']),
   ('quality','体系文件',ARRAY['manual','procedure','instruction','form','standard']),
   ('people','人员管理',ARRAY['profile','training','authorization','certificate','evaluation']),
   ('contracts','委托单位与合同',ARRAY['client','contract','project','settlement'])
 ) AS modules(k,n,sections) LOOP
   SELECT menu_id INTO group_id FROM sys_menu WHERE parent_id=root_id AND path=m.k AND menu_type='M';
   IF group_id IS NULL THEN INSERT INTO sys_menu(menu_name,parent_id,path,menu_type,visible,status,create_by,create_time) VALUES(m.n,root_id,m.k,'M','1','0','admin',now()) RETURNING menu_id INTO group_id;END IF;
   FOREACH a IN ARRAY ARRAY['read','write','delete'] LOOP
     IF m.k='materials' AND a<>'read' THEN CONTINUE;END IF;
     IF m.k<>'materials' THEN
       perm:='records:'||m.k||':'||a;
       INSERT INTO sys_menu(menu_name,parent_id,path,menu_type,visible,status,perms,create_by,create_time) SELECT m.n||' '||a,group_id,'','F','1','0',perm,'admin',now() WHERE NOT EXISTS(SELECT 1 FROM sys_menu WHERE perms=perm);
     END IF;
     FOREACH s IN ARRAY m.sections LOOP
       perm:='records:'||m.k||':'||s||':'||a;
       INSERT INTO sys_menu(menu_name,parent_id,path,menu_type,visible,status,perms,create_by,create_time) SELECT s||' '||a,group_id,'','F','1','0',perm,'admin',now() WHERE NOT EXISTS(SELECT 1 FROM sys_menu WHERE perms=perm);
     END LOOP;
   END LOOP;
 END LOOP;
END $$;
COMMIT;
