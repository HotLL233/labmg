-- Replay: the two views are the factory defaults. Seed a table only on its first creation;
-- re-running this migration must neither reset edited rows nor resurrect a deleted menu.
BEGIN;
CREATE OR REPLACE VIEW lab_ui_nav_defaults(key,label,icon,description,target,sort_order,visible) AS VALUES
 ('dashboard','工作台','▦','实验室数据总览','dashboard',0,1),
 ('archives','资料档案','▤','纸质资料数字化、分类检索与附件归档','archives',10,1),
 ('templates','电子模板','▧','模板调用、在线填写、导出与打印','templates',20,1),
 ('finance','收支管理','￥','实验室收入、支出与经费台账','finance',30,1),
 ('assets','设备管理','◈','设备全生命周期、检定校准和设备档案','assets',40,1),
 ('materials','物资管理','◇','多人申报、分批验收与区域库存','materials',50,1),
 ('quality','体系文件','✓','受控文件、审核、版本与有效期管理','quality',70,1),
 ('contracts','委托单位与合同','⌘','委托单位档案、合同、项目与结算管理','contracts',75,1),
 ('people','人员管理','♙','人员档案、培训、证书与能力授权','people',80,0),
 ('datahub','导出与备份','⇩','按模块和日期导出、备份与恢复','datahub',90,0),
 ('management','管理','⚙','人员账号、角色权限、侧边栏和系统日志管理','management',100,1),
 ('permissions','管理','⚙','人员账号、角色权限、侧边栏和系统日志管理','management',100,0),
 ('audit','审计日志','◎','所有新增、修改、删除和上传操作','audit',110,1),
 ('trash','回收站','⌫','查看、恢复或彻底删除已移除的记录','trash',115,0);
CREATE OR REPLACE VIEW lab_dashboard_defaults(key,label,description,kind,target,sort_order,visible) AS VALUES
 ('metric_total','系统记录总数','全部业务模块记录数量','metric','total',10,1),
 ('metric_income','本期收入','财务收入记录合计','metric','income',20,1),
 ('metric_expense','本期支出','财务支出记录合计','metric','expense',30,1),
 ('metric_warnings','30日内提醒','即将到期的事项数量','metric','warnings',40,1),
 ('archives','资料档案','纸质资料数字化、分类检索与附件归档','module','archives',100,1),
 ('templates','电子模板','模板调用、在线填写、导出与打印','module','templates',110,1),
 ('finance','收支管理','实验室收入、支出与经费台账','module','finance',120,1),
 ('assets','设备管理','设备全生命周期、检定校准和设备档案','module','assets',130,1),
 ('materials','物资管理','多人申报、分批验收与区域库存','module','materials',140,1),
 ('quality','体系文件','质量手册、程序文件、作业指导书、表单和法定标准','module','quality',160,1),
 ('people','人员管理','人员档案、培训、证书与能力授权','module','people',170,1),
 ('contracts','委托单位与合同','委托单位档案、合同、项目与结算管理','module','contracts',175,1);
DO $$ BEGIN
 IF to_regclass('public.lab_ui_nav') IS NULL THEN
   CREATE TABLE lab_ui_nav (key text PRIMARY KEY, label text NOT NULL, icon text NOT NULL, description text NOT NULL,
     target text NOT NULL, sort_order int NOT NULL, visible int NOT NULL CHECK(visible IN (0,1)));
   INSERT INTO lab_ui_nav SELECT * FROM lab_ui_nav_defaults;
 END IF;
 IF to_regclass('public.lab_dashboard') IS NULL THEN
   CREATE TABLE lab_dashboard (key text PRIMARY KEY, label text NOT NULL, description text NOT NULL, kind text NOT NULL CHECK(kind IN ('metric','module')),
     target text NOT NULL, sort_order int NOT NULL, visible int NOT NULL CHECK(visible IN (0,1)));
   INSERT INTO lab_dashboard SELECT * FROM lab_dashboard_defaults;
 END IF;
END $$;
LOCK TABLE sys_menu IN SHARE ROW EXCLUSIVE MODE;
INSERT INTO sys_menu(menu_name,parent_id,path,menu_type,visible,status,perms,create_by,create_time)
 SELECT '工作台查看',menu_id,'','F','1','0','dashboard:read','admin',now() FROM sys_menu
 WHERE parent_id=0 AND path='lab-admin-access' AND NOT EXISTS (SELECT 1 FROM sys_menu WHERE perms='dashboard:read');
COMMIT;
