# LabOS 开发交接文档

核对日期：2026-11-17。用途：迁往另一台电脑继续开发，而不是安装旧发布包代替源码交接。

## 1. 先看结论

| 项目 | 本次核实状态 |
| --- | --- |
| 实际维护目录 | `C:\labmg` |
| 开发分支 | `feature/art-ui-migration` |
| 当前 HEAD | `ec4e8f465205295b18df13aeb0db4e10d053e4d2`，2026-11-01；但有大量后续未提交成果 |
| 业务源码版本 | 根 `package.json` 为 `0.14.10` 候选；前端包的 `0.0.0` 不是业务版本 |
| 当前后端 | Node 原生 HTTP + PostgreSQL，不是 Java 或 Rust |
| 当前新前端 | `frontend/`，Art 风格的 Vue 3 + TypeScript + Element Plus 原生业务页 |
| 旧前端 | `src/public/` 保留业务合同和回归参考；新导航不再依赖旧办理页 |
| 发布状态 | 本地记录的最新正式版是 `0.14.9`（2026-10-30）；本次没有联网刷新发布状态 |
| 完整 Art 重写交付 | 已有源码和历史隔离验收证据；尚无包含完整重写的新 Windows 安装器、正式镜像、发布或 NAS 部署 |
| 用户使用规模 | 50 个账号，约 10 人同时使用；仍处开发阶段，尚未实际投入生产 |

**最重要：不能只 clone 仓库，也不能只复制环境中显示的旧 release worktree。** 本次 `git status` 确认 `frontend/`、`deploy/windows-art/`、新增 Art 测试、若依参考和 AOCI 等仍未跟踪，另有已跟踪文件的未提交修改。只切换到当前 HEAD 会缺失后续开发成果。

环境中旧路径 `C:\Users\liqin\.codex\worktrees\release-0-14-4\labmg` 是 detached HEAD `0d51684...`，其 `.git` 只是指向 `C:\labmg\.git\worktrees\labmg` 的链接文件，不是最新独立仓库。**交接应以实际维护工作目录的文件快照加 Git 历史为准。** 本次未替用户提交、清理或覆盖工作树。

## 2. 已确认需求与方向

- 旧版全部功能页、按钮和入口用 Art 原生重写，不以 iframe 或跳旧站冒充迁移；标签设计、编号、回收站、备份恢复也保留。
- 物资申报和验收需要减少切页与重复输入，但不丢失精度、权限、历史、分次验收和追溯能力。
- 用户后续希望采用 Art 的布局样式、若依的现成管理后台能力，继续使用 PostgreSQL。
- **若依后端迁移和 Rust 重写都没有实际实施。** 最近的架构讨论不是已完成状态，也不是本交接任务对迁移工程的启动授权。
- 设备候选为 E3-1225 v6 / 8GB / SSD+HDD 或 J1900 / 8GB。优先 E3+SSD；50/10 是需求规模，不是已完成的容量压测结论。
- 新 Windows 测试版必须用独立本地数据目录、首次自行设管理员密码，不连接或覆盖 NAS。没有可交接的默认账号密码。

## 3. 原 LabOS 与 Art 原生功能总表

以下是后续LabOS与当前Art的页面、按钮和业务合同级清单。“源码已有”不等于全部权限组合、硬件或新电脑已经验收。逐动作和历史测试出处见 [Art 原生能力矩阵](UI_ART_NATIVE_CAPABILITIES.md)。用户后续明确最初基线为桌面“实验室管理”；本表不能替代其全部参数交接，补充核对见[原始MVP功能与参数](ORIGINAL_MVP_FUNCTION_PARAMETERS_20261117.md)，特别注意旧物资只读不等于专业字段已迁入新业务。

### 3.1 共享界面与安全状态

| 范围 | 当前功能 | 边界 |
| --- | --- | --- |
| 登录与初始化 | 首次管理员设置、登录、注销、真实 Cookie 会话、失效后原地恢复 | 恢复须同一用户；不把旧草稿交给新账号 |
| 主壳与导航 | 权限导航、224/68px 侧栏、手机抽屉、工作台与各业务原生路由、列表条件返回 | 按钮隐藏不能替代后端授权；Art 保留组件不一定已启用 |
| 未保存保护 | 脏输入提醒；保存中、提交结果未知时禁止离页和重复写入 | 不能用普通“放弃修改”绕过未知结果锁 |
| 冲突与异常 | 409 保留输入并显式核对新版本；加载、空态、错误和重试状态 | 不自动换 version 重提；管理接口并无统一幂等查询合同 |
| 历史链接 | 保留固定原单的 ID/revision，旧 hash 映射到新原生页 | 不把历史二维码偷偷切换到最新修订 |

### 3.2 物资全流程

| 模块 | 原有及当前保留的功能、按钮与入口 | 当前限制或注意点 |
| --- | --- | --- |
| 物资信息库 | 搜索、分类、管理方式、详情、创建/编辑、启用/停用、无引用删除、说明全文 | 删除及身份变更由后端检查引用和版本 |
| 实验室字段 | CAS、纯度、储存条件、SDS、通用/化学分类字段 | 历史缺失值不猜测回填 |
| 包装码 | 包装条码绑定/解绑、查询与扫码定位 | 包装码不等同永久单件码 |
| Excel 主档 | 模板、导入、导出、行列错误定位 | 以现行表头合同为准；不能以原型 CSV 替代正式 Excel |
| 基础字典 | 分类/区域新增、分类资料类型维护；分层库位新增/编辑/启停/删除 | 分类/区域不具备完整CRUD；已引用库位身份受限，不任意改名或移动 |
| 编号规则 | 物资、申报、期初/补录、单件等规则维护与编号分配 | 不重写历史编号或已有单件码 |
| 协同申报 | 草稿、表头、连续增行、逐行编辑/删除、建档关联、整单复核提交 | 明细草稿逐行保存，不是整单原子保存 |
| 受控修订 | 提交快照、修订历史、修改原因、作废、整单草稿删除 | 原单及历史快照保留，不能覆盖历史事实 |
| 本次到货验收 | 默认不预选、明确勾选本次到货、实收数量/金额、批次/效期、厂家核对、零元原因、现有物资匹配或事务内建档、批量提交 | 只验选中行，整批原子入账；不隐式验收整单 |
| 分次与异常验收 | 多次到货、拒收、混合到货、差缺结案、整笔冲正、原因确认 | 拒收不抵扣未到需求；冲正须符合业务状态和权限 |
| 验收历史 | 全局事件分页、详情、来源定位、跳到精确事件办理 | 深链只定位，不能自动执行冲正 |
| 到货资料 | 按 arrivalId 归属、上传、替换原因、版本、历史文件下载；申报/验收附件 | 入库和之后上传是两个事务，上传失败不能再次入库 |
| 原单与报表 | 完整筛选结果导出、当前完整单据 Excel、首次提交快照、固定 revision Excel、十列核对打印、二维码 | 查看/打印不入库；Office/WPS 及 PDF 渲染回扫仍待实机验收 |
| 库存 | 服务端查询分页、七字段清单、厂家分行、批次/效期、详情和条件返回 | 厂家展示片段不是独立批次成本账；不套用 WMS 预占模型 |
| 领用 | 批次申请、取消、驳回、实际发放、逐件实物码与扫码 | 申请不预占，发放才扣库；无部分发放或领用单冲正合同 |
| 期初与补录 | 草稿/明细、Excel 追加导入、模板/导出、整单入库、删除草稿、永久关闭期初 | 关闭后走有原因补录；重复导入不自动去重 |
| 库存调整 | 有原因增减、金额、批次、厂家和真实单件减少 | 不无理由改账；已发放录错走有原因调整，不伪造领用冲正 |
| 库存位置 | 批次位置、分级库位、读取版本冲突检查 | 不通过改名称破坏历史定位 |
| 单件与流水 | 永久码、状态、来源、操作者、日期、批次/效期、全流水追溯 | 不重复验收已入库单件；不重编永久码 |
| 旧物资台账 | 只读旧记录、历史附件、来源查阅 | 不编辑旧账或重复计入新库存 |
| 扫码 | 实时相机、拍照/选图、本地 ZXing、多码选择、手输，按任务转验收/领用/追溯 | 实时相机需可信 HTTPS 或回环；实机相机/扫码枪未全面验收 |
| 标签 | 模板设计、保存/迁移、JSON 导入导出、纸张/偏移/0或90度、拖动和微调、文字溢出检查、首张试打、范围/批量打印 | 模板按浏览器来源保存，换机须导出 JSON；最多1000件；预览/PDF不证明实体出纸 |

主要实现：`frontend/src/views/materials/`、`frontend/src/api/material-workbench.ts`、`material-tools.ts`、`materials.ts`，以及后端 `src/materials.js`、`material-lab.js`、`material-xlsx.js`。

### 3.3 七类原有业务模块

七类模块均有原生列表、分区/搜索/日期筛选、分页/条件返回、详情、新建/编辑、version 冲突保护、软删除、附件、清单导出和打印。保存保留未知 `data` 字段，通用金额/数量不套用新版物资定点单位。部分列表仍为本地分页，不可称全站服务端分页。

| 模块 | 原有分区和专属功能 | 不应误称已具备的扩展能力 |
| --- | --- | --- |
| 资料档案 | 检测记录、样品登记、方法、体系、项目、设备、人员能力；版本、关键词、归档目录、查看角色、当前目录导出 | 独立的文件系统目录授权引擎 |
| 电子模板 | 设备使用、样品接收、试剂出入库、检定校准、维护；自定义字段临时填写和打印 | 填写实例持久化、Word 编辑引擎 |
| 收支管理 | 收入、支出、预算、金额、经费账户和专属清单导出 | 会计过账、预算执行引擎 |
| 设备管理 | 申购、验收、建档、校准、使用、期间核查、维护、异常、报废九阶段；统计、30日校准提醒、附件计数/时间线、模板导入、生命周期展示 | 完整不可变阶段事件账本；模板重复导入自动去重 |
| 体系文件 | 质量手册、程序文件、作业指导书、表单、法定标准；版本、当前显示、批准人、附件、当前板块新建和导出 | 不可变版本链、完整审批流、已证明的并发唯一约束 |
| 委托单位与合同 | 委托单位、合同、项目、结算；独立新建入口、类型、编号、金额、起止日期、关联项目文字、结算状态、分类导出 | 关系型项目流程、自动结算 |
| 人员管理 | 档案、培训、能力授权、证书、评价、附件、导出 | 人员业务记录自动转为登录账号 |

体系文件特别更正：`src/schema.js` 的 `labos_quality_current()` 会在一条记录置为当前版时，把同标题、同 `quality_section` 的其他未删除当前记录改为“否”并递增 version。原能力矩阵“没有自动约束”的文字不准确，本次已更正；不据此扩大为完整审批或并发唯一保证。

七类入口实现位于 `frontend/src/views/records/index.vue` 和 `frontend/src/api/records.ts`；旧专属动作合同参考 `src/public/archive.js`、`asset.js`、`quality.js`、`contract.js` 和 `app.js`。

### 3.4 系统管理与维护

| 模块 | 已有功能 | 限制 |
| --- | --- | --- |
| 工作台 | 真统计、指标名称/说明/排序/显隐、权限业务入口 | 仍为通用 records 口径，不是新版物资库存/办理统计 |
| 账号 | 新增/编辑、多角色、留空不改密码、CSV 模板/预览/最多200条导入/导出、错误定位 | 密码按原文本处理；不交接任何旧真实密码 |
| 权限 | 新角色、模块/分区/物资专权、通配控制和影响确认 | 管理员与物资实际办理角色不能简单等同；后端裁决 |
| 导航与工作台设置 | 增删、改字段、显隐、顺序、批量保存入口 | 顺序改为数字保存，非旧拖动手势；多条保存不原子 |
| 审计 | 对象筛选、最新500条、本地分页、已加载 CSV、单条删除、按截止日期清理和后果确认 | 导出不是全历史；服务端清理可能超出500条 |
| 回收站 | 已删记录、还原、彻底删除、原模块与回收权限联查 | HTTP成功/附件404不单独证明磁盘文件已清完 |
| 通用数据 | 模块/日期 JSON 导出、备份、格式预检、追加恢复、二次确认 | 重复恢复可能追加；不能恢复新版物资全账 |
| 物资完整数据 | schema8 JSON 备份、空新目标恢复、同名用户映射、数量金额/流水/单件/修订/附件恢复 | 账号须同名预建，需相应金额权限；非空目标拒绝重复恢复 |
| 完整灾备 | 四服务Compose的PostgreSQL逻辑转储及运行文件/附件/HTTPS/配置备份方案 | 两类业务JSON不等于完整灾备；原生Windows需另确认原生备份流程，新目标仍需恢复演练 |

实现：`frontend/src/views/dashboard/`、`management/`、`audit/`、`trash/`、`datahub/`、`api/native-admin.ts`、`api/user-import.ts`；灾备见 [BACKUP_RESTORE.md](BACKUP_RESTORE.md)。

## 4. 原始项目和参考源码分别是什么

| 目录/项目 | 身份、可复用内容及边界 |
| --- | --- |
| `C:\Users\liqin\Desktop\实验室管理` | 用户明确的原始业务基线：package标记0.1.0的Node/SQLite MVP；无可用Git HEAD，不能认定等同仓库v0.1.0标签。功能/参数及搬迁风险见独立附录，必须另带原始快照 |
| `src/` + `src/public/` | 后续演进的LabOS后端和旧前端，是当前业务回归基线；不是桌面原始MVP的同义词，也不是要改造成另一套并行办理入口 |
| `frontend/` | 实际二开前端。`upstream.json` 记录官方 Art 提交 `f3aaf58eec1a0e988f162352c33862327a484f95`，核对日期2026-11-02、稳定版记录v3.0.2；初始Gitee提交为 `6b6d781a63eb51782841ac9c29c2bb42a23911f2`。不是今天最新版声明 |
| `art-design-pro-3.0.2/` 及 ZIP | 原版参考副本，保留源码对比；不是已接入真实业务的前端 |
| `artifacts/references/art-design-pro-official-20261102/` | 历史固定官方只读参考克隆；通常不在 Git 内 |
| `RuoYi/` 及 `RuoYi-Vue-master.zip` | 若依参考源码，当前未接入主程序。目录无独立 `.git`，精确上游提交尚未可核验；不能把目录名当官方最新基线 |
| `artifacts/references/greaterwms-8344f3872155/` | GreaterWMS master/V2.1.54 固定提交 `8344f3872155d75acce5c5d5d7d95b5b8e18dfc1` 的稀疏参考，未安装运行；不是另一个 Rust/Bomiot 项目 |

### 4.1 Art 原版能力与本项目取舍

原版提供主题/布局/菜单/页签、表单/搜索/表格、图表与统计卡、富文本、Excel导入导出、图片裁剪、视频、异常/结果/登录视图、搜索/锁屏/水印/节庆等组件。这些是 UI 组件或演示能力，**不自带 LabOS 的库存事务、权限或业务后端**。

二开保留相应源码和 MIT 许可，采用真实 LabOS 会话、业务路由、搜索表格和原生业务组件；清理 Mock、示例业务、假通知/聊天等入口。保留但未挂载的页签、特效、锁屏等不算功能遗漏，不要为“还原原版”重新启用外部演示接口，也不要对 `frontend/` 执行原版破坏性清理脚本。

原版包、精简版和二开版是三个不同用途，不能拿原版演示登录成功证明本项目业务可用。来源和归属见 [frontend/UPSTREAM.md](../frontend/UPSTREAM.md) 及 [THIRD_PARTY.md](THIRD_PARTY.md)。

### 4.2 若依原生管理能力，不等于已经集成

本地参考 README 列出的18项：用户管理、部门管理、岗位管理、菜单管理、角色管理、字典管理、参数管理、通知公告、操作日志、登录日志、在线用户、定时任务、代码生成、接口文档、服务监控、缓存监控、在线构建器、连接池监视。

本地有 `ruoyi-admin/common/framework/generator/quartz/system` 六个后端模块、SQL和脚本；README/pom 标记3.9.2、Java17/Spring Boot4.1.2，仅代表本地内容，本次未运行或联网认证来源。配置及 Mapper 仍用 MySQL JDBC/函数/元数据，**改成 PostgreSQL 不只是换连接串**。

如后续确认采用若依，须先固定来源，再适配 PG 驱动/JDBC、PageHelper、系统初始化 SQL、MyBatis 方言和主键返回；代码生成器另适配表/列元数据；对接身份、菜单及按钮权限。部门数据范围不能直接替代实验室角色、仓库或领用本人范围。

### 4.3 桌面原始业务基线的补充交接

[原始MVP功能与参数附录](ORIGINAL_MVP_FUNCTION_PARAMETERS_20261117.md)覆盖八业务模块、16个物资视图、21个物资字段、其他模块字段/枚举、权限/系统/运行参数、源码摘要及未完工事项。此前本交接将后续`src/public/`称为“原始LabOS”，没有逐项核对桌面目录；本节纠正来源范围，不抹去已完成的后续Art功能。

**新发现的承接差异**：最低库存与临期预警、合格供应商、标准品证书/赋值/不确定度/溯源、开封效期、温湿度、旧操作/复核人，以及盘点/退库/在库异常的专用登记不能以“旧台账只读”或新申报验收已实现结项。旧版这些多为通用记录字段/筛选，并非已有完整事务；后续须逐项确认保留形式，再做迁移开发。

原始SQLite里的实际动态模板/角色/菜单等配置未读取；README提及的更早方案正文未找到。两者均是交接未知项，不称全部原始需求和实际参数已恢复，也不自行启动原程序或读取业务库。

## 5. 未完成项与后续任务

### 5.1 真正待完成或待验收

| 优先级 | 工作 | 完成判据 |
| --- | --- | --- |
| P0 | 先保全当前 dirty 工作目录及未跟踪源码 | 新机能看到 Art、测试、Windows打包源码和本交接文档，而不只是旧HEAD |
| P0 | 保全桌面原始MVP并认领参数差异 | 带走独立原始快照，按附录O1-O7核对；21个物资字段区分新版可维护、历史只读和待设计，不以模块同名认定完整迁移 |
| P0 | 新电脑恢复独立开发/测试环境 | 不接日常库/NAS，前端能构建，真实API及浏览器业务闭环通过 |
| P0 | 明确继续现后端还是启动若依迁移 | 用户确认目标架构和实施范围；不能默默把讨论写成已迁移 |
| P1 | AOCI索引治理收尾 | 本次Maintain返回338个候选，首批28个均为若依参考文件；先确认参考源码的正式索引/观察边界，再按实时Guide处理完整批次，当前未对齐 |
| P1 | 完整 Art 重写的新安装器/镜像和配套链 | 最终源码/静态文件摘要绑定，真实安装/运行/升级/保留数据验收；旧包不沿用 |
| P1 | 真实角色组合和高风险操作复验 | 申报、验收、拒收/结案/冲正、申请/实际发放、附件、删除和恢复的允许/拒绝路径 |
| P1 | 目标设备容量和响应测量 | 约10人并发、真实数据量，记录列表/提交P95、锁等待、内存和慢SQL，再决定优化 |
| P1 | 完整灾备演练 | 新空目标恢复数据库、附件、配置/秘密和HTTPS后逐项核对；不只校验备份包 |
| P2 | 实体相机/扫码枪/标签机 | 可信HTTPS、实际码识别、尺寸/偏移/90度、出纸与回扫 |
| P2 | Office/WPS与纸单 | 实际打开Excel；PDF渲染后的文字、分页、二维码回扫；不能只解析工作簿XML |
| P2 | UI与可访问性 | 目标电脑/手机、原生缩放、键盘、焦点、长中文/空数据/大列表与全面无障碍 |
| P2 | NAS/容器/ARM64 | 针对最终新镜像做docker load、健康、HTTPS、持久化、重建和升级回退；本地打包不等于部署通过 |

### 5.2 已知合同限制，不等于本次迁移漏功能

- 模板填写实例不持久化、设备无完整阶段账本、收支无会计/预算引擎、合同无关系型项目流/自动结算。
- 领用没有部分发放及整单冲正；工作台仍用旧 records 统计；通用列表/审计并非全部服务端分页。
- 管理API没有统一 version/幂等核对；配置逐条保存；通用恢复追加而非覆盖；草稿逐行保存。
- 到货资料与入库仍是两个事务；库存厂家分行不等于厂家独立成本账。
- 这些需要新增需求和合同设计，不能为“迁移对等”自行补成另一套业务。
- 上述限制仅针对后续LabOS既有合同；桌面原始MVP中已存在的登记字段/入口差异另见4.3及附录O3-O5，不能全部归为用户从未提出的新需求，也不能未经确认自行升级为完整流程引擎。
- BarTender服务端/代理/任务队列在0.9.0已主动撤除，旧表/文档只是历史兼容，不是待恢复缺口。

### 5.3 若依/Rust 路线边界

讨论建议为 Art + 若依 Java 单体 + PostgreSQL，按若依所需使用 Redis；当前不建议同时做 Rust 重写、微服务或双数据库。该方向尚未实施，容量也未实测。

确认后建议先做一条隔离纵向闭环：身份/权限 → 申报 → 分次验收 → 实际领用 → 库存流水，逐项对照 Node 合同；通过后再迁七类记录、管理和维护工具。最终只留一套登录/导航和业务后端，不以 iframe 拼接两套站，也不长期并行 Node/Java/Rust 三套业务服务。旧源码留作对照不等于最终必须运行。

## 6. 迁移必须保留的业务合同

1. 固定原单 ID/revision、首次提交及修订快照、历史二维码和历史附件版本，不改成动态“最新版”。
2. 新物资数量按千分整数、金额按分整数，避免浮点记账；通用旧记录仍保留原字段语义。
3. 父单及明细读取version、乐观冲突、实际角色和服务端权限；ADMIN不能简单代替所有物资办理岗位。
4. 有持久化幂等合同的动作才允许同用户、同路由复用原正文/原键重试；无合同且结果未知时先核对，不盲重发。
5. COMMIT丢响应不等于回滚；仅确定回滚才清理附件，未知结果不删文件、不提示用户再次入库。
6. 批量验收整批原子；分次、拒收、结案、整笔冲正事实保留；拒收不抵需求。
7. 领用申请不预占，实际发放才扣账；永久单件码、批次、成本和完整流水不重建冒充历史。
8. 入库成功后的资料上传失败只补资料，不重复入账；保留arrivalId、替换原因及旧文件。
9. 附件/下载/导出/金额权限、完整备份恢复和同名账号映射必须实测。

权威接口入口：[MATERIAL_API.md](MATERIAL_API.md)、`src/materials.js`、`src/database.js`。历史JSON快照保留原TEXT字节，不能未经评估改JSONB后重写固定快照。

## 7. 换电脑要带什么

### 7.1 必带源码与工作状态

- 当前 `C:\labmg` 的 `src/`、`frontend/`、`migrations/`、`scripts/`、`tests/`、`deploy/`、`config/`、`docs/`、`.github/`。
- 根 `package.json`、`package-lock.json`、`AGENTS.md`、`README.md`、许可证、`.gitignore`、`.gitattributes` 等仓库配置；前端自己的 `pnpm-lock.yaml` 和来源/许可文件。
- 保留历史时带主目录真实 `.git/`。不要单带linked worktree的`.git`文件；旧worktree的绝对路径在新机无效。私下检查Git配置中是否含凭据，不放公开包。
- **包含未跟踪文件及已修改文件。** `git diff`不包含未跟踪内容，单独的patch、分支名或Git bundle不能替代完整工作目录快照。
- 停止编辑/构建后做源码快照，复制后核对分支、HEAD、`git status`、关键文件SHA256和目录存在。不要使用会删除源文件或镜像覆盖新机目录的同步方式。

### 7.2 参考、认知与证据

- **另带桌面 `C:\Users\liqin\Desktop\实验室管理` 的原始源码、README和配置/打包脚本**，核对[附录](ORIGINAL_MVP_FUNCTION_PARAMETERS_20261117.md)摘要。它不在`C:\labmg`里，clone主仓库或复制主工作目录都不会自动带走。原始数据和附件如需保留则按附录私密停写快照，不能混入源码公开包或直接套用PG流程。
- 继续研究时带 `RuoYi/`、对应ZIP、`art-design-pro-3.0.2/`、对应ZIP，以及第4节需要的 `artifacts/references/` 子目录；不要假设这些已入Git。
- 带 `aoci.txt`、`aoci.meta.txt`、`aoci.code.txt` 和需保留的 `.aoci/`。新机按AGENTS和实时AOCI Guide重新绑定仓库根、服务和证据；旧receipt不是新机完整认知证明。
- `.codex/config.toml` 是机器绑定配置，不照搬旧绝对程序路径。全局Codex记忆/技能不随项目自动迁移，项目文档是接手必需入口。
- 本次索引维护发现`RuoYi/README.md`按default production规则进入Whole-Index，而非参考观察；返回338个待处理候选，不仅是本交接的文档增量。未擅改Scope或凭路径补写若依语义，正式索引尚未对齐；交接功能结论依赖本次源码核对，不依赖过期索引。
- 建议保存 `artifacts/cache/art-native-20261114/`、`art-native-followup-20261114/` 的冻结清单/报告/TAP/必要截图及本次交接证据；按需筛选，不把整个巨大artifacts当必带。

### 7.3 通常可重建

`node_modules/`、`frontend/node_modules/`、`frontend/dist/`可从锁文件重装/构建。不要只带dist而丢前端源码，也不要把旧dist直接认作新机最终构建。

### 7.4 数据与秘密单独私密迁移

`var/`、`runtime/`、`backups/`、`https/`、`.env*`和其他忽略目录可能包含附件、数据、密码或CA私钥；Git忽略不代表可丢弃。不把这些放公开源码包，不在文档中抄真实密码。

如只继续开发，可在新机建全新空测试库，不迁旧测试数据。如需要保留数据，先确认确切实例/运行目录：四服务Compose按 [备份恢复规程](BACKUP_RESTORE.md) 操作；原生Windows开发库或安装器实例须另行确认停写范围，用对应原生`pg_dump`配套附件/配置/秘密备份，不能直接套用依赖Docker的脚本。均恢复到空隔离目标。**不要直接复制正在运行的PGDATA，也不要只带JSON/数据库而遗漏附件。** 标签模板等浏览器本地设置需单独导出。

### 7.5 继续制作 Windows 安装器的额外输入

当前脚本有以下忽略目录硬依赖，新机须私下带走或核对来源后重建：

| 输入 | 当前路径 |
| --- | --- |
| 固定Node运行时 | `artifacts/cache/art-original-app-20261102/node-v24.18.0-win-x64.zip` |
| 固定PG运行时 | `artifacts/cache/art-windows-20261113/postgresql-18.4-1-windows-x64-binaries.zip` |
| 原版依赖许可来源锁 | `artifacts/cache/art-original-app-20261102/source/pnpm-lock.yaml` |
| 许可正文目录 | `artifacts/packages/art-design-pro-original-app-20261102-6b6d781/common/licenses/` |

还需Inno Setup6、Microsoft SDK `mt.exe`、官方签名Visual C++ x64 CRT；脚本支持`--iscc`、`--mt`、`--crt-dir`明确指定。`scripts/package-art-windows.cjs`不会自动构建前端，须先生成当前dist，使用新的`--build-id`，不覆盖既有输出。保留原始归档及来源摘要，不把经UTF-8 manifest变换的PG包内程序称为官方原字节。

## 8. 新电脑恢复步骤

以下是接手人操作清单，本次没有安装依赖、启动服务或执行数据库命令。

### 8.1 工具链与源码核对

建议Windows x64、PowerShell7、Node24（当前本机/Windows包用24.18.0）、Git、PostgreSQL18。根最低Node22.13；前端有独立要求，统一Node24更易复现。若依未启动迁移前，无需先安装Java/Redis/Rust全套环境。

```powershell
Get-Command pwsh
$PSVersionTable.PSVersion
Set-Location C:\labmg
git branch --show-current
git rev-parse HEAD
git status --short
Test-Path frontend/src/views/materials/workbench.vue
Test-Path tests/art-native-material-restore-browser.test.js
Test-Path deploy/windows-art/launcher.cjs
node --version
npm.cmd --version
```

目标目录不必同名，但所有历史绝对路径和机器配置须重新核对。不要为追求“干净”执行`git reset --hard`、`git clean`、重跑原版清理脚本或覆盖未提交文件。

### 8.2 从各自锁文件安装并构建

```powershell
npm.cmd ci --omit=dev --ignore-scripts
npm.cmd exec --yes --package=pnpm@10.18.3 -- pnpm --dir frontend install --frozen-lockfile --ignore-scripts
npm.cmd --prefix frontend run build
npm.cmd run verify
```

前端当前没有精确`packageManager`钉版，上述pnpm10.18.3沿用已使用工具，不代表上游强制版本。根用npm锁，前端用pnpm锁，不在frontend用npm install生成另一份锁。内存不足时先关闭多余Node/浏览器任务，串行构建/测试；不要把esbuild原生内存故障直接归咎业务代码，也不要无依据放大Node堆。

### 8.3 独立运行

先在**本机专用PG实例**准备新的开发数据库和拥有建表权限的应用账号。服务端不会自动加载`config/.env.example`，不配置PG不会回退SQLite；启动会初始化结构，必须先确认连接目标。

终端A，从项目根启动后端：

```powershell
$env:DATABASE_URL = Read-Host -MaskInput '专用开发库连接串，不要使用NAS或日常库'
$env:LABOS_RUNTIME_DIR = 'var/development/handoff-20261117'
$env:LABOS_HOST = '127.0.0.1'
$env:LABOS_SEED_DEMO = '0'
$env:PORT = '3003'
npm.cmd run dev
```

终端B，启动前端：

```powershell
Set-Location C:\labmg
$env:LABOS_API_PROXY_URL = 'http://127.0.0.1:3003'
npm.cmd --prefix frontend run dev
```

浏览器访问 `http://127.0.0.1:3006/next/`，首次自行设密。后端`dev`默认3001，但Vite默认代理3003，所以上面显式对齐。端口占用就同时调整后端和代理，并用前端`--port`指定空闲端口；不要杀未知服务。开发默认运行目录本是`var/development/0.14.10/`，这里显式另设便于隔离。

`LABOS_SEED_DEMO=0`只阻止新库自动补示例，不会删除已有示例或清空库。分支、工作目录和运行目录都不隔离数据库。不要对现有有数据实例试跑`migrate`、恢复或清理命令。

历史3012/3013/63232及旧3006等只代表各轮预览记录，本次未检查其监听状态。旧`start-preview.ps1`每次新建空库，不是恢复已有测试数据的入口。

### 8.4 恢复测试环境

`npm run verify`只检查JS语法和旧UI静态规则，不执行数据库、Art浏览器、全部CJS/TS类型或安装器测试。Art需另构建；浏览器还需独立恢复Playwright及浏览器环境，不擅自改根生产依赖。

```powershell
$env:LABOS_TEST_DATABASE_URL = Read-Host -MaskInput '专用测试PG实例连接串，账号需CREATEDB'
$env:LABOS_TEST_BROWSER_MODULE = Read-Host '测试工具环境中Playwright模块的可解析路径'
$env:LABOS_TEST_BROWSER_PATH = Read-Host '可用Chromium或Edge可执行文件完整路径'
$env:LABOS_TEST_CACHE_DIR = 'artifacts/cache/handoff-new-machine'
node --test --test-concurrency=1 tests/*.test.js
```

先验证工具路径有效；所用测试实际`require`指定浏览器模块。`tests/helpers/postgres.js`会创建并DROP随机`labos_test_*`库，故必须专用实例和测试账号，不能把日常库连接串当测试配置。无浏览器模块/无dist时部分浏览器测试会跳过，不能据“0失败”称浏览器已验；Docker条件跳过同理。

低配机器串行测试，保留失败输出，修复后重跑受影响范围；先跑`verify`可快速确认静态环境，不要在缺测试库时硬跑全量再把环境失败当业务缺陷。

## 9. 历史验证、包与发布边界

| 证据 | 已记录结果 | 不能据此声称 |
| --- | --- | --- |
| 2026-11-14完整Art基线 | 串行50文件，444项、441通过、0失败/取消、3 Docker条件跳过；404输入及66份dist冻结 | 所有硬件、容器/NAS、新机或全部权限组合通过 |
| 同日后续高风险补验 | 3浏览器文件3/3通过；双库恢复、危险动作、未知结果等专项；405输入冻结 | 与444相加成一次全量，或追加测试后重跑过整仓 |
| layout3 Windows旧包 | 2026-11-13有真实安装与保留数据验收 | 包含后续完整Art原生重写 |
| 旧群晖二开测试包 | 有静态文件/归档等证据 | 当前完整重写已部署、docker运行或ARM实机验收 |

详细证据：`artifacts/cache/art-native-20261114/verification.json`、`all-tests.tap`，以及`artifacts/cache/art-native-followup-20261114/verification.json`。本次只核对这些历史记录，没有重跑业务/浏览器套件。

正式交付按 [DEVELOPMENT.md](DEVELOPMENT.md) 和 [CHANGELOG.md](CHANGELOG.md)：冻结最终输入、构建前端、核对产物摘要、跑相应验收，再生成真实新版本资产和发布记录；不覆盖旧同版本包、不移动旧标签、不为交接文档虚构业务版本。

**发布链待接入点**：`scripts/package.ps1`不收`frontend/`源码、不构建Art；`deploy/Dockerfile`及其白名单不直接构建/复制`frontend/dist/`；`package-docker.ps1`不自动把Art同步到`src/public/next/`。Windows独立脚本虽复制dist但不构建。下一次发布必须显式解决并核对最终包内Art资源，不能只运行旧打包命令就宣布新UI已交付。本次没有修改这些脚本。

## 10. 接手阅读地图与历史时态

| 要解决的问题 | 先读 |
| --- | --- |
| 当前上下文和维护规矩 | `AGENTS.md`、[CONTEXT.md](CONTEXT.md)，按关键词定位MEMORY/HISTORY |
| 本交接后的变化 | [MEMORY.md](MEMORY.md)、[HISTORY.md](HISTORY.md)、[CHANGELOG.md](CHANGELOG.md) |
| 当前Art功能、按钮和验收 | [UI_ART_NATIVE_CAPABILITIES.md](UI_ART_NATIVE_CAPABILITIES.md)、[UI_ART_MIGRATION.md](UI_ART_MIGRATION.md) |
| UI施工 | [UI_施工卡.md](UI_施工卡.md)第21节及对应前端样式/组件；涉及旧src/public先读整张相关施工卡 |
| 物资业务合同 | [MATERIAL_API.md](MATERIAL_API.md)、[EXCEL_IMPORT_EXPORT.md](EXCEL_IMPORT_EXPORT.md) |
| 简化流程/参考路线 | [MATERIAL_WORKFLOW_SIMPLIFICATION_V2.md](MATERIAL_WORKFLOW_SIMPLIFICATION_V2.md)、[GREATERWMS_FEASIBILITY.md](GREATERWMS_FEASIBILITY.md) |
| 备份/部署/扫码/标签 | [BACKUP_RESTORE.md](BACKUP_RESTORE.md)、[SYNOLOGY.md](SYNOLOGY.md)、[SCANNING_HTTPS.md](SCANNING_HTTPS.md)、[LABEL_PRINTING.md](LABEL_PRINTING.md) |

旧V2方案页首“待确认/未实施”、早期Art只读/旧界面办理、旧Windows包说明及`frontend/UPSTREAM.md`的早期“不完整替换”文字均有历史阶段含义。**当前原生功能实现以施工卡21、后续能力矩阵和源码为准；发布和部署另看实际资产证据。** 不删除旧需求和失败记录，也不把早期TODO整份照抄为当前缺口。

## 11. 给下一位开发者/AI的启动说明

> 当前接手的是LabOS 0.14.10候选的dirty开发工作目录，不是旧release worktree。先核对真实目录、Git状态和未跟踪frontend/测试/Windows交付源码，禁止清理覆盖。另带桌面“实验室管理”原始MVP并读参数附录，标准品/供应商/预警/仓储环境等仍有承接差异，不以只读旧台账视为全部保留。读AGENTS、CONTEXT及本交接；按实时AOCI rules/Guide重新建立绑定认知，旧receipt不跨机器复用。项目仍是Node+PostgreSQL，Art已承载后续旧前端的原生功能入口；这不证明桌面原始MVP全部参数已迁入。若依/Java/PG适配及Rust只是后续讨论，先确认方向。开发测试用独立PG和运行目录，不操作NAS。先构建Art并做静态检查，再恢复专用测试库/浏览器做业务闭环；历史444项和旧安装器不是本机验收。保留固定revision、定点账务、权限、幂等、未知提交、附件与真实发放合同。任务结束更新MEMORY/HISTORY/CHANGELOG，受管对象稳定后按AOCI合同维护；无发布授权不改标签或部署。

## 12. 本次交接核对范围

本次完成本地源码、路由/API、能力矩阵、旧功能专属动作、参考目录、Git/worktree、安装构建命令、测试条件及打包输入的静态核对，并更正体系文件的过期说明。不修改业务逻辑、依赖、数据库或版本，不复制工作目录、不迁移数据、不连接NAS、不打包发布。

本次静态验证结果在同日`docs/HISTORY.md`事件中记录；不以文档交付宣称新机运行或业务全面验收。AOCI收尾结果以`artifacts/cache/aoci-bootstrap-20261114/handoff-20261117-maintain.json`及其后续机器签发处理记录为准，不把历史治理/认知收据当当前对齐证明。

2026-11-17用户补充原始来源后，另行只读核对桌面MVP代码/配置与dist/ZIP对应文件，新增参数附录、更正本交接来源范围和待办；未读SQLite或业务附件正文，实际动态参数、跨版本数据恢复、原程序运行和新机验收仍未完成。此补充不是业务功能补齐或数据搬迁。
