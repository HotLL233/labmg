BEGIN;

ALTER TABLE sys_role ADD COLUMN wz_inventory_scope jsonb;

INSERT INTO sys_role(role_name,role_key,role_sort,data_scope,menu_check_strictly,dept_check_strictly,status,del_flag,create_by,create_time,wz_inventory_scope)
VALUES ('库存只读','INVENTORY_VIEWER',5,'5',true,true,'0','0','labos-wz',now(),'{"mode":"none","regionIds":[],"warehouses":[]}');

INSERT INTO sys_menu(menu_name,parent_id,order_num,path,menu_type,visible,status,perms,create_by,create_time)
VALUES ('库存只读查询',0,0,'#','F','1','0','materials:stock:view','labos-wz',now());

INSERT INTO sys_role_menu(role_id,menu_id)
SELECT r.role_id,m.menu_id FROM sys_role r CROSS JOIN sys_menu m
WHERE r.role_key='INVENTORY_VIEWER' AND m.perms='materials:stock:view';

COMMIT;
