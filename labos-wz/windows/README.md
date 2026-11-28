# LabOS 物资管理 Windows x64

使用 `LabOS-WZ-Setup-0.1.10-windows-x64.exe` 安装或覆盖升级，已有数据目录不变。首次启动按托盘提示设置 `admin` 密码。网页默认使用 `http://127.0.0.1:8188`。接入衡析从 **系统管理 → API 接入** 复制地址并生成专用令牌，见 [接口说明](../docs/INTEGRATION.md)。首次盘库可从 **物资管理 → 库存台账 → 期初盘库导入** 下载模板并上传实盘清单。

| 项目 | 默认值 |
| --- | --- |
| 程序目录 | `%LOCALAPPDATA%\Programs\LabOS-WZ` |
| 数据目录 | `%LOCALAPPDATA%\LabOS-WZ\Data` |
| 本机 Web、后端、数据库和缓存 | `8188`、`18180`、`55433`、`56380` |
| 内置 HTTPS | 默认 `8543`，可在托盘设置中修改，支持 `443` |
| 自启和产品标识 | `LabOS-WZ` |
| 浏览器登录 Cookie | `LabOS-WZ-Token` |

执行 `LabOS.exe --stop` 可停止该数据目录的服务，`--status` 可查看状态。覆盖升级沿用原独立版程序目录和数据目录，不用先卸载。卸载保留数据目录。完整目录备份应在停机后复制到独立位置。

设备完整灾备需要保存**实际数据目录和部署配置**。物资完整备份、通用台账备份都不能恢复设备的阶段历史、校准维修履历及证书。恢复时使用隔离目录核对设备记录和证书，回退使用升级前备份和原版本，不直接降级已迁移的数据库。

## 小升级包

`LabOS-WZ-Update-0.1.6-windows-x64.exe` 用于匹配的 0.1.5 → 0.1.6 覆盖升级，也可修复 0.1.6 本版改动的文件。双击运行，无需重新选数据目录；安装器会在停止服务前校验需复用的文件。缺少文件或校验不一致时改用完整包。安装时 LabOS 会短暂停机，完成后可在向导中启动。

首次安装、从 0.1.4 或更早版本升级、以及修复运行环境均使用完整包。两个安装包都可离线运行，可用同名 `.sha256` 核对 `Get-FileHash -Algorithm SHA256` 的结果。

复现构建（从独立版根目录运行）：

```powershell
.\windows\build-small-update.ps1 -ReleaseStage $TargetStage -BaseReleaseStage $Version015Stage
```

## 在线更新

0.1.3 及更早版本没有在线更新客户端，需先用完整包手动升级。更新功能位于运行服务的 Windows 主机托盘。正式更新源需要管理员配置，不会默认连接公网。

1. 发布管理员将同版完整包和可选的跨版本小包放在同一个发布目录。以 PowerShell 7 运行下列脚本生成 `update.json`。用于发行的 RSA 私钥（至少 2048 位，未加密 PEM）须在发布目录之外；只向客户分发对应的 `PUBLIC KEY` PEM。签名密钥不是 Lucky 的 HTTPS 证书私钥。

   ```powershell
   .\windows\publish-update-manifest.ps1 -FullInstaller $SetupExe -SmallInstaller $UpdateExe -PrivateKey $ReleasePrivateKey
   ```

2. 通过能被 Windows 正常验证证书的 HTTPS 文件服务发布 `update.json` 和对应 EXE，文件地址不重定向。清单默认有效 30 天，过期需重新发布。先上传安装包，最后替换清单。
3. 在托盘 **更新源设置** 填写以 `/update.json` 结尾的地址，导入发布者公钥。点击 **检查更新**，适用时可在小包与完整包之间选择。程序校验发布签名和包哈希，下载期间服务继续运行；确认安装后短暂停机，更新助手会重启并验证本机网页。在数据目录的 `logs\online-update.log` 查看结果。

## 手机扫码

同机 Lucky 可转发至 `http://127.0.0.1:8188`，保留原始 Host。在托盘设置选择 **Lucky / 外部 HTTPS**，填写办公域名和 Lucky 的监听端口后保存。手机连办公 Wi-Fi 后访问该域名并授权摄像头。[可信 HTTPS 配置](../docs/DOMAIN-LAN-HTTPS.md)

构建、公司档案和业务入口见 [独立版说明](../README.md)。实际验证范围和安装包校验值见 [0.1.6 验收](../docs/VERIFICATION-0.1.6.md)。
