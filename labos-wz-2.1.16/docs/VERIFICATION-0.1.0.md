# LabOS 物资独立版 0.1.0 验收

2026-11-23 在 Windows 隔离库中验证。安装包为 `windows/dist/LabOS-WZ-Setup-0.1.0-windows-x64.exe`，大小 294,045,387 字节，SHA-256 为 `35A427FBECDC893177EA320B4C8D081E0CEEBCAA2E50AB0AD7030D5CC2F3DB2C`。

| 项目 | 结果 |
| --- | --- |
| 两版构建 | JDK 21、Maven `verify`、Vue TypeScript 检查和 Vite 构建通过。两版 Maven 各执行 93 项，另有 14 项需指定集成数据库的用例在 Maven 环节跳过。实际 PostgreSQL 业务用例单独运行。 |
| 公司档案 | 原 `.XLS` 按摘要一致复制。导入 10,789 条、170 个不同大类名称。查编码、缺规格补填、不可采购校验、普通人员查询权限、物资管理员导入权限及无效上传回滚通过。导入前后的主档、库存、流水条数一致。 |
| 申报与验收 | 精确复用既有主档，物资管理员可为待关联明细建档。汇总与固定原单均保留公司编码，同一主档的不同公司编码分别汇总。确认验收时建档并入账，验收快照保留公司编码，金额待补状态正确。 |
| 移动界面和扫码 | Edge 390px 视口验证导入、查询、申报选择和字段带入。模拟相机验证多件扫码后确认发放、在库显示领用、出库显示归还、普通退库及借用归还。500 mL 试剂归还 300 mL 正确计入库存。 |
| HTTPS | 临时 CA 和测试反代下验证域名证书、浏览器安全上下文、扫码、标签地址和游客借用。手机设备、实体标签打印和 NAS 上的 Lucky 访问留待部署验收。 |
| 原 LabOS 接入 | 默认内置 API 可用，切换独立版后原物资 API 返回 404，账号服务和入口查询可用。浏览器将物资入口和完整标签 UUID 跳转到配置地址。两版在 21:49:00 从各自中文路径并行初始化并启动成功。 |
| 独立版 Windows 实装 | 用本安装包测试拒绝使用其他 LabOS 的程序和数据目录、中文路径启动、同版本覆盖安装、公司档案和账号保留、卸载后数据库保留。 |
| 容器配置 | 解析 Compose、HTTPS 覆盖配置和两份 Caddyfile，通过初始化密钥脚本回归。群晖上的镜像构建和容器启动待目标 NAS 验收。 |

历史账号、库存和已打印标签随正式切换单独核对和迁移。公司原表含 1,992 条未填规格，按实际申报补齐。文件 SHA-256 为 `AE17EDFFA1BDA91B94D3F304A6C27EB63F7C5A639298B79FC792A65D518CA023`。

## 复测入口

在 `labos-wz/` 运行。Python 3.10 的公司档案回归用 `openpyxl` 读取导出结果。浏览器回归使用 Edge 和 Playwright，`NODE_PATH` 填 Playwright 所在的 `node_modules` 目录。HTTPS 测试另需 Python `cryptography`。

```powershell
$env:LABOS_TEST_STAGE = (Resolve-Path .\windows\build\release-stage-0.1.0-f0accb5f).Path
$env:LABOS_WZ_CATALOG_SMOKE = '1'
$env:LABOS_SCAN_WORKFLOW_SMOKE = '1'
$env:LABOS_SCAN_UI = '1'
python -u .\windows\tests\staged-smoke.py

$env:LABOS_WZ_CATALOG_UI = '1'
python -u .\windows\tests\smoke.py --installer .\windows\dist\LabOS-WZ-Setup-0.1.0-windows-x64.exe
python -u .\windows\tests\https-smoke.py
```

复测其他构建时，将 `LABOS_TEST_STAGE` 指向构建脚本本次输出的 `STAGE`。源码构建入口见 [独立版说明](../README.md)。原平台开关测试见 [LabOS 维护索引](../../platform/docs/MAINTENANCE.md)。
