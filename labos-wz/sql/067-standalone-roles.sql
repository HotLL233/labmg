BEGIN;

CREATE TEMP TABLE wz_role_grant (role_key text, perms text, previous boolean) ON COMMIT DROP;
INSERT INTO wz_role_grant VALUES
 ('LAB_MANAGER','materials:read',true),
 ('LAB_MANAGER','materials:amount:read',true),
 ('LAB_MANAGER','materials:export',true),
 ('LAB_MANAGER','materials:request:submit',true),
 ('LAB_MANAGER','audit:read',true),
 ('LAB_MANAGER','backup:read',true),
 ('LAB_MANAGER','export:read',true),
 ('MATERIAL','materials:read',true),
 ('MATERIAL','materials:apply',true),
 ('MATERIAL','materials:amount:read',true),
 ('MATERIAL','materials:catalog',true),
 ('MATERIAL','materials:categories:write',true),
 ('MATERIAL','materials:regions:write',true),
 ('MATERIAL','materials:stock:location',true),
 ('MATERIAL','materials:stock:adjust',true),
 ('MATERIAL','materials:stock:initialize',true),
 ('MATERIAL','materials:request:submit',true),
 ('MATERIAL','materials:request:edit_submitted',true),
 ('MATERIAL','materials:receive',true),
 ('MATERIAL','materials:receipt:review',true),
 ('MATERIAL','materials:receipt:reject',true),
 ('MATERIAL','materials:issue',true),
 ('MATERIAL','materials:export',true),
 ('MATERIAL','materials:receipt:withdraw',false),
 ('MATERIAL','materials:receipt:close',false),
 ('MATERIAL','materials:issue:review',false),
 ('MATERIAL','materials:opening:write',false),
 ('MATERIAL','materials:suppliers:write',false),
 ('MATERIAL','materials:environment:write',false),
 ('MATERIAL','materials:thresholds:write',false);

-- Match the original seeded management roles. An inactive or restricted role does
-- not qualify its holders for the new fixed (possibly broader) template.
CREATE TEMP TABLE wz_eligible_role ON COMMIT DROP AS
SELECT r.role_id, r.role_key FROM sys_role r
WHERE r.role_key IN ('LAB_MANAGER','MATERIAL') AND r.role_id NOT IN (1,2)
  AND r.status='0' AND r.del_flag='0' AND r.create_by='legacy-default' AND r.data_scope='5'
  AND NOT EXISTS (
    SELECT FROM wz_role_grant g WHERE g.role_key=r.role_key AND g.previous
    AND NOT EXISTS (
      SELECT FROM sys_role_menu rm JOIN sys_menu m USING (menu_id)
      WHERE rm.role_id=r.role_id AND m.status='0' AND g.perms=ANY(regexp_split_to_array(m.perms, '\s*,\s*'))
    )
  );

CREATE TEMP TABLE wz_account_role ON COMMIT DROP AS
SELECT u.user_id, u.nick_name, u.del_flag,
       coalesce(string_agg(r.role_key, ', ' ORDER BY r.role_key), '') AS old_roles,
       CASE WHEN u.user_id=1 THEN 'admin'
            WHEN bool_or(e.role_key='MATERIAL') THEN 'MATERIAL'
            WHEN bool_or(e.role_key='LAB_MANAGER') THEN 'LAB_MANAGER'
            ELSE 'common' END AS new_role
FROM sys_user u LEFT JOIN sys_user_role ur USING (user_id)
LEFT JOIN sys_role r USING (role_id) LEFT JOIN wz_eligible_role e USING (role_id)
GROUP BY u.user_id;

-- Keep the original role rows and grants for audit, but retire the old keys.
UPDATE sys_role SET status='1',del_flag='2' WHERE role_id NOT IN (1,2) AND del_flag='0';
UPDATE sys_role SET role_name='系统管理员',role_key='admin',role_sort=1,data_scope='1',status='0',del_flag='0' WHERE role_id=1;
UPDATE sys_role SET role_name='普通角色',role_key='common',role_sort=4,data_scope='5',status='0',del_flag='0' WHERE role_id=2;
INSERT INTO sys_role(role_name,role_key,role_sort,data_scope,menu_check_strictly,dept_check_strictly,status,del_flag,create_by,create_time)
VALUES ('实验室主任','LAB_MANAGER',2,'5',true,true,'0','0','labos-wz',now()),
       ('物资管理员','MATERIAL',3,'5',true,true,'0','0','labos-wz',now());

DELETE FROM sys_user_role;
INSERT INTO sys_user_role(user_id,role_id)
SELECT a.user_id,r.role_id FROM wz_account_role a JOIN sys_role r ON r.role_key=a.new_role AND r.del_flag='0'
WHERE a.del_flag='0';
CREATE UNIQUE INDEX wz_one_role_per_user ON sys_user_role(user_id);

DELETE FROM sys_role_menu WHERE role_id=2;
INSERT INTO sys_role_menu(role_id,menu_id)
SELECT DISTINCT r.role_id,m.menu_id FROM wz_role_grant g JOIN sys_role r USING (role_key)
JOIN sys_menu m ON m.perms=g.perms AND m.status='0' WHERE r.del_flag='0' AND NOT (g.role_key='LAB_MANAGER' AND g.perms='materials:request:submit');

INSERT INTO lab_audit_event(action,entity,entity_id,user_id,display_name,detail)
SELECT 'ROLE_MIGRATE','users',user_id::text,1,'系统迁移',
       format('账号 %s，原角色：%s，现角色：%s',user_id,coalesce(nullif(old_roles,''),'无'),new_role)
FROM wz_account_role WHERE del_flag='0' AND old_roles IS DISTINCT FROM new_role;

COMMIT;
