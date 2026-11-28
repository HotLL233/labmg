# LabOS 物资独立版 0.1.3 验收

2026-11-25，Windows x64。安装包 `LabOS-WZ-Setup-0.1.3-windows-x64.exe` 为 294,069,042 字节，SHA-256 `33C53577466456721B6868CE14FB2A8C09B04A9C1E21FF08BA7033055AAE79E3`。

- Maven `verify`：94 项通过，14 项因未配置指定数据库跳过；前端 TypeScript/Vite、.NET 发布及 Inno Setup 编译通过。
- 隔离业务验收：确认角色依赖、固定职责、权限版本冲突、既有会话授权与撤权、审计、设备阶段历史、附件访问隔离和回收站恢复。Edge 验证中文勾选页及手机宽度下的设备只读页面。
- 物资回归：实验室主任审核或退回、物资管理员正式提交、共同申报、到货验收、库存、盘点、领用借还及备份验证通过。
- 正式 EXE 覆盖升级：使用隔离中文目录实测 0.1.2 → 0.1.3。保留原账号和角色、库存、设备记录；001–068 脚本字节未改变，069 已应用，卸载保留数据。未修改实际使用中的实例。

复测入口为 `windows/tests/staged-smoke.py`（`LABOS_WZ_ASSETS_SMOKE=1`，浏览器使用 `LABOS_WZ_ASSETS_UI=1`）及 `windows/tests/smoke.py --installer <0.1.3 EXE> --previous-installer <0.1.2 EXE>`。

本轮未在群晖或实体手机上部署，未导入原基座中其他数据库的设备数据。
