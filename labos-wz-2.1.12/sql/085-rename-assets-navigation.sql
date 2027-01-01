BEGIN;

-- Rename assets navigation label from 设备管理 to 设备台账 to match the asset ledger UI
UPDATE lab_ui_nav
SET label = '设备台账'
WHERE target = 'assets' AND label = '设备管理';

COMMIT;
