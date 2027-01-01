-- Replay: lock menu catalog and insert only the missing export permission; no existing role is granted access.
BEGIN;
LOCK TABLE sys_menu IN SHARE ROW EXCLUSIVE MODE;
INSERT INTO sys_menu(menu_name,parent_id,order_num,path,menu_type,visible,status,perms,create_by,create_time)
SELECT '物资专用导出',3000,17,'','F','0','0','materials:export','admin',CURRENT_TIMESTAMP
WHERE NOT EXISTS(SELECT 1 FROM sys_menu WHERE perms='materials:export');
COMMIT;
