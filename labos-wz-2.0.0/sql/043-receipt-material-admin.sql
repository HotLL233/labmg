BEGIN;
ALTER TABLE lab_arrival ALTER COLUMN operator_post DROP NOT NULL, ALTER COLUMN recipient_post DROP NOT NULL;
-- 物资管理员直接办理和复核到货；不改变其他角色的既有权限。
INSERT INTO sys_role_menu(role_id,menu_id)
 SELECT r.role_id,m.menu_id FROM sys_role r JOIN sys_menu m ON m.perms IN ('materials:receive','materials:receipt:review','materials:receipt:reject') AND m.status='0'
 WHERE r.role_key='MATERIAL' AND r.del_flag='0' AND NOT EXISTS (SELECT 1 FROM sys_role_menu rm WHERE rm.role_id=r.role_id AND rm.menu_id=m.menu_id);
COMMIT;
