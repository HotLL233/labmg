BEGIN;
-- 仅移除到货复核必须不同人的旧约束；同人复核仅由业务层授予物资管理员，入库与留痕规则不变。
DO $$
DECLARE c record; n integer := 0;
BEGIN
 FOR c IN SELECT conname FROM pg_constraint WHERE conrelid='lab_arrival'::regclass AND contype='c'
  AND position('reviewer_id <> operator_id' IN pg_get_constraintdef(oid))>0
  AND position('reviewer_id <> recipient_id' IN pg_get_constraintdef(oid))>0
 LOOP EXECUTE format('ALTER TABLE lab_arrival DROP CONSTRAINT %I',c.conname); n:=n+1; END LOOP;
 IF n<>1 THEN RAISE EXCEPTION '未找到唯一的到货独立复核约束（发现 % 项）',n; END IF;
END $$;
COMMIT;
