-- T17. Register withdrawal independently; replay never assigns/revokes role grants.
BEGIN;
LOCK TABLE sys_menu IN SHARE ROW EXCLUSIVE MODE;
INSERT INTO sys_menu(menu_name,parent_id,order_num,path,menu_type,visible,status,perms,create_by,create_time)
 SELECT '验收撤销',3000,26,'','F','0','0','materials:receipt:withdraw','admin',now() WHERE NOT EXISTS(SELECT FROM sys_menu WHERE perms='materials:receipt:withdraw');
COMMIT;
