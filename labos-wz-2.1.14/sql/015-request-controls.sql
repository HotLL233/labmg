-- T13. Replay: additive cancellation metadata and insert-missing permission only; no role grants.
BEGIN;
ALTER TABLE lab_request ADD COLUMN IF NOT EXISTS cancelled_by bigint REFERENCES sys_user(user_id),
 ADD COLUMN IF NOT EXISTS cancelled_at timestamptz, ADD COLUMN IF NOT EXISTS cancel_reason varchar(1000);
LOCK TABLE sys_menu IN SHARE ROW EXCLUSIVE MODE;
INSERT INTO sys_menu(menu_name,parent_id,order_num,path,menu_type,visible,status,perms,create_by,create_time)
 SELECT '已提交申报受控修订',3000,22,'','F','0','0','materials:request:edit_submitted','admin',now()
 WHERE NOT EXISTS(SELECT 1 FROM sys_menu WHERE perms='materials:request:edit_submitted');
COMMIT;
