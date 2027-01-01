# LabOS 物资管理独立版 0.1.2 验收

2026-11-24 验证 Windows x64 安装包 `LabOS-WZ-Setup-0.1.2-windows-x64.exe`。文件大小 **294,058,230 字节**，SHA-256 为 `4ABBCDAC18C301DE3AB9E9732541D61D07B59B072E23F72BD7C6F086FDB7929A`。

| 项目 | 结果 |
| --- | --- |
| 构建 | Maven `verify` 通过，94 项通过，14 项依赖指定数据库的用例跳过。前端 TypeScript 和 Vite 构建通过，Windows 启动器通过 .NET 发布，Inno Setup 编译通过。 |
| Windows 覆盖安装 | 用两个版本的正式 EXE 在临时目录完成 0.1.1 → 0.1.2 覆盖安装。原账号密码、库存和待复核申报保留，验证角色迁移及兼任账号归为物资管理员。001–066 脚本的字节未变化，新库记录共 68 个脚本校验值。卸载保留数据。 |
| 二次复核 | 实验室主任审核或退回，物资管理员正式提交。系统管理员和普通角色不能代办这两步。退回或撤回后重新审核才能正式提交。提交后页面保留审核人与提交人。 |
| 期初与物资业务 | 物资管理员和实验室主任可以重开期初，重开原因写入审计。通过 Excel 盘库、公司参考档案、验收入库、扫码退库、试剂余量、领用借还及报表回归。 |
| 备份与接入 | 通过旧 v20 备份预检和 v21 空库恢复，凭用户名将审核人与提交人映射到目标库。只读库存接口验证鉴权、分页和基础字段。 |
| 手机 HTTPS | 实际验证内置 443、自定义端口和冲突提示。本机模拟外部 TLS 反代，Edge 模拟摄像头验证安全上下文，核对二维码的 HTTPS 地址和游客借用入口。 |
| 群晖迁移 | 用 Git Bash 和隔离 PostgreSQL 验证 Compose 初始化和迁移程序。覆盖 065 和 066 旧库、重复运行、脚本校验和原数据保留。群晖 Container Manager 与实体手机保留现场验收。 |

## 复测入口

在 `labos-wz/` 运行。业务回归使用 Python 3.10 和 `openpyxl`。浏览器回归用 Edge，在 `NODE_PATH` 中指定 Playwright 依赖目录。HTTPS 回归还需要 `cryptography`。

```powershell
$env:LABOS_TEST_STAGE = (Resolve-Path .\windows\build\release-stage-0.1.2-2f8fd1eb).Path
$env:LABOS_PHASE0_SMOKE = '1'
$env:LABOS_WZ_REVIEW_UI = '1'
$env:LABOS_WZ_OPENING_SMOKE = '1'
$env:LABOS_WZ_CATALOG_SMOKE = '1'
$env:LABOS_SCAN_WORKFLOW_SMOKE = '1'
$env:LABOS_QUICK_OPENING_SMOKE = '1'
$env:LABOS_BOTTLE_SMOKE = '1'
python -u .\windows\tests\staged-smoke.py
python -u .\windows\tests\https-smoke.py
python -u .\windows\tests\smoke.py --installer .\windows\dist\LabOS-WZ-Setup-0.1.2-windows-x64.exe --previous-installer .\windows\dist\LabOS-WZ-Setup-0.1.1-windows-x64.exe
```

安装器测试只在当前 Windows 账号没有已安装独立版时运行，并使用临时程序及数据目录。验收日志保存在 `windows/build/`，文件名包括 `staged-smoke-0.1.2-release.log`、`installer-smoke-0.1.2.log`、`https-0.1.2-final.log` 和 `compose-pg-qa-0.1.2-final.log`。
