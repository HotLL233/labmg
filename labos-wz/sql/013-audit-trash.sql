-- Idempotent: add missing action definitions/indexes only; never grant a role or modify existing audit records.
BEGIN;
LOCK TABLE sys_menu IN SHARE ROW EXCLUSIVE MODE;
INSERT INTO sys_menu(menu_name,parent_id,path,menu_type,visible,status,perms,create_by,create_time)
 SELECT k.label,m.menu_id,'','F','1','0',k.perm,'admin',now()
 FROM sys_menu m CROSS JOIN (VALUES ('审计日志查看','audit:read'),('审计日志清理','audit:delete'),('已加载数据导出','export:read'),
   ('回收站查看','trash:read'),('回收站还原','trash:write'),('回收站彻底删除','trash:delete')) AS k(label,perm)
 WHERE m.parent_id=0 AND m.path='lab-admin-access' AND NOT EXISTS (SELECT 1 FROM sys_menu s WHERE s.perms=k.perm);
CREATE INDEX IF NOT EXISTS lab_event_recent ON lab_audit_event(created_at DESC,id DESC);
CREATE INDEX IF NOT EXISTS lab_event_entity_recent ON lab_audit_event(entity,created_at DESC,id DESC);
COMMIT;
