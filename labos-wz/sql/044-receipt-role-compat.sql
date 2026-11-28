BEGIN;
-- 兼容旧库中角色代码大小写不同的物资管理员；不改动其他角色和已有授权。
INSERT INTO sys_role_menu(role_id,menu_id)
 SELECT r.role_id,m.menu_id FROM sys_role r JOIN sys_menu m ON m.perms IN ('materials:read','materials:receive','materials:receipt:review','materials:receipt:reject') AND m.status='0'
 WHERE lower(r.role_key)='material' AND r.del_flag='0' AND NOT EXISTS (SELECT 1 FROM sys_role_menu rm WHERE rm.role_id=r.role_id AND rm.menu_id=m.menu_id);
COMMIT;
