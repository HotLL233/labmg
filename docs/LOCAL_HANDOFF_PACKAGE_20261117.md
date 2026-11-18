# 本地开发交接包（2026-11-17）

本包是当前工作目录快照，不是旧 release worktree、Git HEAD 导出或正式发布。业务版本仍为 0.14.10 候选，不升级 NAS。包含未提交、未跟踪的 Art 原生前端、Windows 打包源码和测试。

## 在另一台 Windows 电脑测试

1. 将整个 ZIP 复制到新电脑，解压到短路径，例如 `C:\LabOS-Handoff`。不要在 ZIP 内直接运行。
2. 打开 `windows-local`，双击其中的 `*-setup.exe`。支持 Windows 10 1903+ / Windows 11 x64。
3. 选择全新空白的本地测试数据目录。不要选择已有项目、正式数据库或 NAS 目录。
4. 从开始菜单打开 `LabOS Art Test`。首次启动初始化独立 PostgreSQL，浏览器首次自行设置 `admin` 密码；没有默认密码、没有业务示例。
5. 使用后从开始菜单选择 `Stop LabOS Art Test`。仅关闭浏览器不会停止后台。卸载保留数据目录；不要删除唯一测试数据副本。

安装包自带 Node、PostgreSQL、运行库和编译后的 Art 前端。运行本地测试版不需要另装 Node、pnpm、Docker，也不需要下载安装依赖。安装器未签名，可能触发 SmartScreen；请先核对同目录 `SHA256SUMS.txt`。只监听 `127.0.0.1`，不是局域网服务器版。

## 包内内容

| 路径 | 内容 |
| --- | --- |
| `labmg/` | 当前主项目源码、Art 源码、迁移、测试、部署脚本、设计原型和全部开发文档 |
| `labmg/docs/DEVELOPMENT_HANDOFF_20261117.md` | 功能、未完成项、技术路线和接手步骤 |
| `labmg/docs/ORIGINAL_MVP_FUNCTION_PARAMETERS_20261117.md` | 桌面“实验室管理”原始功能、字段、参数和迁移差异 |
| `original-mvp/` | 桌面原始 MVP 的独立安全源码快照，不是主项目的旧标签 |
| `labmg/RuoYi/` | 本地若依参考源码，两份来源未核实的应用配置已排除 |
| `labmg/art-design-pro-3.0.2/` | 现有本地 Art 参考副本，含与官方参考不同的 7 份文件；不能称未修改原版 |
| `labmg/artifacts/references/` | 固定官方 Art、GreaterWMS 参考源码；无嵌套 Git、依赖及运行数据 |
| `labmg/artifacts/cache/` 等选定位置 | Windows 重打包所需的固定 Node/PG 归档、来源锁、许可和选定历史验证报告，不是旧电脑的全部缓存 |
| `history/labmg.bundle` | 主仓库全部本地 refs 的 Git 历史；不含当前未提交内容，不能代替 `labmg/` 快照 |
| `windows-local/` | 本轮重建的独立 Windows 测试安装器、清单和摘要 |
| `evidence/` | 本轮验证及排除记录；历史验证另标历史日期，不冒充本轮全量测试 |
| `files.json`、`SHA256SUMS.txt` | 包内逐文件清单和摘要（不包含清单自身），用于迁移完整性核对 |

若依排除 `ruoyi-admin/src/main/resources/application.yml`、`application-druid.yml`。若继续研究，先固定官方来源恢复默认示例，再自行填写隔离配置；不要把缺件参考直接当可启动成品。官方 Art 环境文件和 GreaterWMS 配置仅为已核对的公开上游默认参考，不应作为安全部署凭据沿用。

## 继续开发

以包内 `labmg/` 为开发工作目录，先读 `AGENTS.md`、`docs/CONTEXT.md` 和两份交接文档。本包没有 `.git` 及旧 worktree 绑定。`history/source-state.txt` 记录来源分支和 HEAD；`history/git-status.txt` 记录打包时未提交状态。

需要原 Git 历史时，用下述命令将 bundle 克隆到另一个全新目录（将包目录改为实际路径）。克隆会校验历史包；独立 `git bundle verify` 需要已有 Git 仓库上下文，不能直接在无 `.git` 的解压根目录执行。

```powershell
git clone --branch feature/art-ui-migration 'C:\LabOS-Handoff\history\labmg.bundle' 'C:\LabOS-dev'
```

最后把快照 `labmg/` 的全部内容（包括隐藏文件）覆盖到该新克隆。不要仅克隆 bundle 后开始开发，否则会丢失未提交成果；不要覆盖正在使用的另一份项目。

开发依赖没有随包搬运。前端 pnpm 依赖含指向旧电脑的绝对 Junction，因此必须按锁重装；首次安装开发依赖需要网络。准备 PowerShell 7、Git 和 Node 24 x64 后，在项目目录运行：

```powershell
npm.cmd ci --ignore-scripts
Set-Location frontend
npm.cmd exec --yes --package=pnpm@10.18.3 -- pnpm install --frozen-lockfile --ignore-scripts
npm.cmd run build
Set-Location ..
npm.cmd run verify
npm.cmd run verify:strict
```

业务开发/全量测试需要专用 PostgreSQL，按主交接文档设置隔离数据库与临时运行目录。不能借用正式库、NAS 库或本地安装器正在使用的 PGDATA；Git 分支不隔离数据。不要直接启动唯一一份原始 MVP，它有自动改配置、删旧样例和空表补示例行为。

Windows 重打包仍复用 `scripts/package-art-windows.cjs`。包内携带其固定归档、锁和许可输入，但新机还需安装 Inno Setup 6、Windows SDK Manifest Tool 及合法 Visual C++ CRT 来源，按交接文档或脚本参数配置。携带运行时不等于可完全离线重建开发环境。

## 不包含什么

- 当前/原始项目的数据库、附件、上传、备份、证书私钥、真实环境配置、密码和会话。
- `var/`、`runtime/`、`data/`、`uploads/`、`node_modules/`、重复旧 ZIP、旧安装包及机器绑定 Codex 配置。
- AOCI 的机器状态目录；只保留 `aoci*.txt` 历史认知文本。治理尚未对齐，新机需重新绑定维护，不能把旧认知收据当当前认证。

因此本包在新电脑从空库开始，不恢复旧测试数据。数据库内动态模板、角色和菜单的实际值也未搬迁。Git 历史没有进行全历史秘密审计，整个交接包按私密开发资料传递，不公开上传。

本轮范围是构建、打包、隔离本地运行抽查和解压摘要核对；不代表新机安装、完整业务回归、实体相机/打印机或 NAS 验收。原始 MVP 专业参数差异 O1-O7、若依/PostgreSQL 适配及 Rust 重写仍按主交接文档列为未完成/待决策。
