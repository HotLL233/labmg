BEGIN;

ALTER TABLE lab_request
  DROP CONSTRAINT lab_request_review_owner_check,
  ADD COLUMN review_required boolean NOT NULL DEFAULT false,
  ADD COLUMN review_approved_by bigint REFERENCES sys_user(user_id),
  ADD COLUMN review_approved_at timestamptz,
  ADD CONSTRAINT lab_request_review_approval_pair CHECK ((review_approved_by IS NULL) = (review_approved_at IS NULL)),
  ADD CONSTRAINT lab_request_review_approval_state CHECK (review_approved_at IS NULL OR status<>'draft' OR review_requested_at IS NOT NULL);

UPDATE lab_request SET review_required=true WHERE review_requested_at IS NOT NULL OR review_returned_at IS NOT NULL;
ALTER TABLE lab_request ADD CONSTRAINT lab_request_review_required_check CHECK (
  review_required OR (review_requested_at IS NULL AND review_returned_at IS NULL AND review_approved_at IS NULL)
);

INSERT INTO sys_menu(menu_name,parent_id,path,menu_type,visible,status,perms,create_by,create_time)
SELECT '申报审核',3000,'','F','1','0','materials:request:review','admin',now()
WHERE NOT EXISTS(SELECT 1 FROM sys_menu WHERE perms='materials:request:review');
INSERT INTO sys_role_menu(role_id,menu_id)
SELECT r.role_id,m.menu_id FROM sys_role r CROSS JOIN sys_menu m
WHERE r.role_key='LAB_MANAGER' AND r.del_flag='0' AND m.perms='materials:request:review' AND m.status='0';

COMMIT;
