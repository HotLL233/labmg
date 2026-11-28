# T03 旧权限 → 若依权限映射

**验收口径：183 个旧键，均有且仅有一行。** [施工方案 §10](BUILD-PLAN-20261118.md) 把计数分为 135 个分区键、24 个模块键、24 个功能键。来源是交接版 [server.js](../../labos-handoff-20261117-r2/labmg/src/server.js) 第 15–19 行构造的 `permissionCatalog`，不是 Java 的接口数或前端命中行数。

### 怎么用这张表

- **接口级粗键**用于 `@PreAuthorize`，如 `records:write`、`materials:read`、`backup:restore`。七个通用记录模块共用接口，但不可共用授权范围：如 `finance.write` 对应 `records:finance:write`；访问记录写接口还要有入口键 `records:write`。入口键是应用内配套键，不是第 184 个旧键，也不能凭它写其他模块。在列表、附件、导出和回收站同样检查实际记录的模块。
- **记录分区级细键**是 `records:<module>:<section>:<action>`；后端接口按可信记录判定，不把 `sys_menu` 可见性或前端按钮当成授权。旧版 `hasRecordPermission` / Art `recordAllowed` 的语义：先要模块动作；同模块同动作有部分分区授权时只放行相应分区，零个或全部时不缩小模块范围。旧角色迁入时须保留这种区别，不得把迁移遗漏当作“无限制”。写、删还须能读同一条记录；改分区时检查变更前后；档案保留 `access_roles` 限制。旧物资记录没有写删例外，管理员也不能借此修改旧台账。
- **状态是键的落地状态**，不是旧业务全部迁完。`已实现`＝现有 SQL 与 Java 对所注明的动作都有授权点；`待实现`＝名称已定、旧契约尚未落地；`不迁移`＝保留对照名称用于识别旧配置，**不建、不授、不执行**。表不是批量赋权脚本；未实现的键不应从前端显示、同名菜单、父键或其他动作推导授权。
- Art 旧按钮消费点号键，若依后端消费冒号键。后续适配按本表反查，不做通用标点替换。若依的 `*:*:*` 与 Art 的 `*` 都是管理员哨兵，不计入 183 行；只有已确认的超级管理员身份才能在适配时转换。`materials:*` 在本文中只是键族简写，不是可授的通配权限。

### 模块粗键（24）

| 旧键 | 新若依键 | 状态 |
|---|---|---|
| `archives.read` | `records:archives:read` | 待实现 |
| `archives.write` | `records:archives:write` | 待实现 |
| `archives.delete` | `records:archives:delete` | 待实现 |
| `templates.read` | `records:templates:read` | 待实现 |
| `templates.write` | `records:templates:write` | 待实现 |
| `templates.delete` | `records:templates:delete` | 待实现 |
| `finance.read` | `records:finance:read` | 待实现 |
| `finance.write` | `records:finance:write` | 待实现 |
| `finance.delete` | `records:finance:delete` | 待实现 |
| `assets.read` | `records:assets:read` | 待实现 |
| `assets.write` | `records:assets:write` | 待实现 |
| `assets.delete` | `records:assets:delete` | 待实现 |
| `materials.read` | `materials:read` | 已实现 |
| `materials.write` | `materials:write` | 不迁移 |
| `materials.delete` | `materials:delete` | 不迁移 |
| `quality.read` | `records:quality:read` | 待实现 |
| `quality.write` | `records:quality:write` | 待实现 |
| `quality.delete` | `records:quality:delete` | 待实现 |
| `people.read` | `records:people:read` | 待实现 |
| `people.write` | `records:people:write` | 待实现 |
| `people.delete` | `records:people:delete` | 待实现 |
| `contracts.read` | `records:contracts:read` | 待实现 |
| `contracts.write` | `records:contracts:write` | 待实现 |
| `contracts.delete` | `records:contracts:delete` | 待实现 |

### 功能键（通用 12，物资专权 12）

| 旧键 | 新若依键 | 状态 | 适用范围 |
|---|---|---|---|
| `audit.read` | `audit:read` | 待实现 | 旧实验室审计查询，不等同于若依操作日志查询 |
| `audit.write` | `audit:write` | 不迁移 | 旧目录保留项，无用户写审计入口；服务端仍自行记日志 |
| `audit.delete` | `audit:delete` | 待实现 | 删除及按条件清理旧审计 |
| `trash.read` | `trash:read` | 待实现 | 限可读记录 |
| `trash.write` | `trash:write` | 待实现 | 恢复，还要有该记录写权 |
| `trash.delete` | `trash:delete` | 待实现 | 彻底删除，还要有该记录删权 |
| `permissions.read` | `permissions:read` | 待实现 | 查看旧角色权限与管理配置 |
| `permissions.write` | `permissions:write` | 待实现 | 维护旧角色授权及管理配置；不自动授予若依系统管理权 |
| `backup.read` | `backup:read` | 待实现 | 下载备份；完整物资备份还需金额权限 |
| `backup.restore` | `backup:restore` | 待实现 | 恢复，不由备份读取推导；物资恢复还需金额权限 |
| `dashboard.read` | `dashboard:read` | 待实现 | 工作台，不等同于能登录 |
| `export.read` | `export:read` | 待实现 | 通用导出，仍受模块、记录及字段权限约束 |
| `materials.acceptance.write` | `materials:receive` | 已实现 | 当前分批验收入库；不表示旧关闭、冲正流程已实现 |
| `materials.amount.read` | `materials:amount:read` | 待实现 | 金额字段、附件及导出脱敏；不得用普通读取代替 |
| `materials.catalog.write` | `materials:catalog` | 已实现 | 当前物资建档；不表示旧目录维护全量已实现 |
| `materials.categories.write` | `materials:categories:write` | 待实现 | 分类维护，不随建档授予 |
| `materials.export` | `materials:export` | 待实现 | 物资专用导出，非通用 `export:read` |
| `materials.issue.write` | `materials:issue` | 已实现 | 当前发放或驳回；本人取消不是发放 |
| `materials.regions.write` | `materials:regions:write` | 待实现 | 区域维护 |
| `materials.request.edit_submitted` | `materials:request:edit_submitted` | 待实现 | 已提交单的编辑，区别于新建 |
| `materials.request.submit` | `materials:request:submit` | 待实现 | 旧单复核提交，区别于当前 `materials:apply` |
| `materials.stock.adjust` | `materials:stock:adjust` | 待实现 | 调账、补录 |
| `materials.stock.initialize` | `materials:stock:initialize` | 待实现 | 期初初始化 |
| `materials.stock.location` | `materials:stock:location` | 待实现 | 调整库位，不隐含调账 |

**当前五个物资键的兼容边界。** [002-materials.sql](../sql/002-materials.sql) 的菜单 3000–3004 和 [MaterialController](../backend/ruoyi-admin/src/main/java/com/ruoyi/lab/controller/MaterialController.java) 使用 `materials:read/catalog/apply/receive/issue`，本次均未更改。`materials:read` 已用于新工作流列表和详情，旧台账读取及分区限制尚待实现；旧读权不能直接扩成所有新数据的读权。`materials:apply` 同时用于新建申报和领用申请；不是旧物资记录写权，也不等价于复核提交旧草稿。当前建档、申报、验收都另需 `materials:read`。`materials:issue` 在处理端点与服务中检查；取消则校验申请人。[MaterialService](../backend/ruoyi-admin/src/main/java/com/ruoyi/lab/service/MaterialService.java) 还用验收或发放权决定跨人查看范围。旧 [materials.js](../../labos-handoff-20261117-r2/labmg/src/materials.js) 对多项专权另有角色限制；移植时复核角色、所有者、单据状态与字段可见性，不得把“键已实现”当成可以原样发放的授权。

### 记录分区键（135）

以下逐行保留源键；`records:materials:…` 只指旧台账，不指新物资库存和审批。

| 旧键 | 新若依键 | 状态 |
|---|---|---|
| `archives.detection_records.read` | `records:archives:detection_records:read` | 待实现 |
| `archives.detection_records.write` | `records:archives:detection_records:write` | 待实现 |
| `archives.detection_records.delete` | `records:archives:detection_records:delete` | 待实现 |
| `archives.sample_registration.read` | `records:archives:sample_registration:read` | 待实现 |
| `archives.sample_registration.write` | `records:archives:sample_registration:write` | 待实现 |
| `archives.sample_registration.delete` | `records:archives:sample_registration:delete` | 待实现 |
| `archives.method.read` | `records:archives:method:read` | 待实现 |
| `archives.method.write` | `records:archives:method:write` | 待实现 |
| `archives.method.delete` | `records:archives:method:delete` | 待实现 |
| `archives.quality.read` | `records:archives:quality:read` | 待实现 |
| `archives.quality.write` | `records:archives:quality:write` | 待实现 |
| `archives.quality.delete` | `records:archives:quality:delete` | 待实现 |
| `archives.project.read` | `records:archives:project:read` | 待实现 |
| `archives.project.write` | `records:archives:project:write` | 待实现 |
| `archives.project.delete` | `records:archives:project:delete` | 待实现 |
| `archives.equipment.read` | `records:archives:equipment:read` | 待实现 |
| `archives.equipment.write` | `records:archives:equipment:write` | 待实现 |
| `archives.equipment.delete` | `records:archives:equipment:delete` | 待实现 |
| `archives.personnel.read` | `records:archives:personnel:read` | 待实现 |
| `archives.personnel.write` | `records:archives:personnel:write` | 待实现 |
| `archives.personnel.delete` | `records:archives:personnel:delete` | 待实现 |
| `templates.equipment_use.read` | `records:templates:equipment_use:read` | 待实现 |
| `templates.equipment_use.write` | `records:templates:equipment_use:write` | 待实现 |
| `templates.equipment_use.delete` | `records:templates:equipment_use:delete` | 待实现 |
| `templates.sample_receipt.read` | `records:templates:sample_receipt:read` | 待实现 |
| `templates.sample_receipt.write` | `records:templates:sample_receipt:write` | 待实现 |
| `templates.sample_receipt.delete` | `records:templates:sample_receipt:delete` | 待实现 |
| `templates.reagent_inout.read` | `records:templates:reagent_inout:read` | 待实现 |
| `templates.reagent_inout.write` | `records:templates:reagent_inout:write` | 待实现 |
| `templates.reagent_inout.delete` | `records:templates:reagent_inout:delete` | 待实现 |
| `templates.calibration.read` | `records:templates:calibration:read` | 待实现 |
| `templates.calibration.write` | `records:templates:calibration:write` | 待实现 |
| `templates.calibration.delete` | `records:templates:calibration:delete` | 待实现 |
| `templates.maintenance.read` | `records:templates:maintenance:read` | 待实现 |
| `templates.maintenance.write` | `records:templates:maintenance:write` | 待实现 |
| `templates.maintenance.delete` | `records:templates:maintenance:delete` | 待实现 |
| `finance.income.read` | `records:finance:income:read` | 待实现 |
| `finance.income.write` | `records:finance:income:write` | 待实现 |
| `finance.income.delete` | `records:finance:income:delete` | 待实现 |
| `finance.expense.read` | `records:finance:expense:read` | 待实现 |
| `finance.expense.write` | `records:finance:expense:write` | 待实现 |
| `finance.expense.delete` | `records:finance:expense:delete` | 待实现 |
| `finance.budget.read` | `records:finance:budget:read` | 待实现 |
| `finance.budget.write` | `records:finance:budget:write` | 待实现 |
| `finance.budget.delete` | `records:finance:budget:delete` | 待实现 |
| `assets.purchase.read` | `records:assets:purchase:read` | 待实现 |
| `assets.purchase.write` | `records:assets:purchase:write` | 待实现 |
| `assets.purchase.delete` | `records:assets:purchase:delete` | 待实现 |
| `assets.acceptance.read` | `records:assets:acceptance:read` | 待实现 |
| `assets.acceptance.write` | `records:assets:acceptance:write` | 待实现 |
| `assets.acceptance.delete` | `records:assets:acceptance:delete` | 待实现 |
| `assets.filing.read` | `records:assets:filing:read` | 待实现 |
| `assets.filing.write` | `records:assets:filing:write` | 待实现 |
| `assets.filing.delete` | `records:assets:filing:delete` | 待实现 |
| `assets.calibration.read` | `records:assets:calibration:read` | 待实现 |
| `assets.calibration.write` | `records:assets:calibration:write` | 待实现 |
| `assets.calibration.delete` | `records:assets:calibration:delete` | 待实现 |
| `assets.active.read` | `records:assets:active:read` | 待实现 |
| `assets.active.write` | `records:assets:active:write` | 待实现 |
| `assets.active.delete` | `records:assets:active:delete` | 待实现 |
| `assets.check.read` | `records:assets:check:read` | 待实现 |
| `assets.check.write` | `records:assets:check:write` | 待实现 |
| `assets.check.delete` | `records:assets:check:delete` | 待实现 |
| `assets.maintenance.read` | `records:assets:maintenance:read` | 待实现 |
| `assets.maintenance.write` | `records:assets:maintenance:write` | 待实现 |
| `assets.maintenance.delete` | `records:assets:maintenance:delete` | 待实现 |
| `assets.abnormal.read` | `records:assets:abnormal:read` | 待实现 |
| `assets.abnormal.write` | `records:assets:abnormal:write` | 待实现 |
| `assets.abnormal.delete` | `records:assets:abnormal:delete` | 待实现 |
| `assets.retired.read` | `records:assets:retired:read` | 待实现 |
| `assets.retired.write` | `records:assets:retired:write` | 待实现 |
| `assets.retired.delete` | `records:assets:retired:delete` | 待实现 |
| `materials.reagent.read` | `records:materials:reagent:read` | 待实现 |
| `materials.reagent.write` | `records:materials:reagent:write` | 不迁移 |
| `materials.reagent.delete` | `records:materials:reagent:delete` | 不迁移 |
| `materials.consumable.read` | `records:materials:consumable:read` | 待实现 |
| `materials.consumable.write` | `records:materials:consumable:write` | 不迁移 |
| `materials.consumable.delete` | `records:materials:consumable:delete` | 不迁移 |
| `materials.standard.read` | `records:materials:standard:read` | 待实现 |
| `materials.standard.write` | `records:materials:standard:write` | 不迁移 |
| `materials.standard.delete` | `records:materials:standard:delete` | 不迁移 |
| `materials.inbound.read` | `records:materials:inbound:read` | 待实现 |
| `materials.inbound.write` | `records:materials:inbound:write` | 不迁移 |
| `materials.inbound.delete` | `records:materials:inbound:delete` | 不迁移 |
| `materials.outbound.read` | `records:materials:outbound:read` | 待实现 |
| `materials.outbound.write` | `records:materials:outbound:write` | 不迁移 |
| `materials.outbound.delete` | `records:materials:outbound:delete` | 不迁移 |
| `materials.inventory.read` | `records:materials:inventory:read` | 待实现 |
| `materials.inventory.write` | `records:materials:inventory:write` | 不迁移 |
| `materials.inventory.delete` | `records:materials:inventory:delete` | 不迁移 |
| `materials.supplier.read` | `records:materials:supplier:read` | 待实现 |
| `materials.supplier.write` | `records:materials:supplier:write` | 不迁移 |
| `materials.supplier.delete` | `records:materials:supplier:delete` | 不迁移 |
| `quality.manual.read` | `records:quality:manual:read` | 待实现 |
| `quality.manual.write` | `records:quality:manual:write` | 待实现 |
| `quality.manual.delete` | `records:quality:manual:delete` | 待实现 |
| `quality.procedure.read` | `records:quality:procedure:read` | 待实现 |
| `quality.procedure.write` | `records:quality:procedure:write` | 待实现 |
| `quality.procedure.delete` | `records:quality:procedure:delete` | 待实现 |
| `quality.instruction.read` | `records:quality:instruction:read` | 待实现 |
| `quality.instruction.write` | `records:quality:instruction:write` | 待实现 |
| `quality.instruction.delete` | `records:quality:instruction:delete` | 待实现 |
| `quality.form.read` | `records:quality:form:read` | 待实现 |
| `quality.form.write` | `records:quality:form:write` | 待实现 |
| `quality.form.delete` | `records:quality:form:delete` | 待实现 |
| `quality.standard.read` | `records:quality:standard:read` | 待实现 |
| `quality.standard.write` | `records:quality:standard:write` | 待实现 |
| `quality.standard.delete` | `records:quality:standard:delete` | 待实现 |
| `people.profile.read` | `records:people:profile:read` | 待实现 |
| `people.profile.write` | `records:people:profile:write` | 待实现 |
| `people.profile.delete` | `records:people:profile:delete` | 待实现 |
| `people.training.read` | `records:people:training:read` | 待实现 |
| `people.training.write` | `records:people:training:write` | 待实现 |
| `people.training.delete` | `records:people:training:delete` | 待实现 |
| `people.authorization.read` | `records:people:authorization:read` | 待实现 |
| `people.authorization.write` | `records:people:authorization:write` | 待实现 |
| `people.authorization.delete` | `records:people:authorization:delete` | 待实现 |
| `people.certificate.read` | `records:people:certificate:read` | 待实现 |
| `people.certificate.write` | `records:people:certificate:write` | 待实现 |
| `people.certificate.delete` | `records:people:certificate:delete` | 待实现 |
| `people.evaluation.read` | `records:people:evaluation:read` | 待实现 |
| `people.evaluation.write` | `records:people:evaluation:write` | 待实现 |
| `people.evaluation.delete` | `records:people:evaluation:delete` | 待实现 |
| `contracts.client.read` | `records:contracts:client:read` | 待实现 |
| `contracts.client.write` | `records:contracts:client:write` | 待实现 |
| `contracts.client.delete` | `records:contracts:client:delete` | 待实现 |
| `contracts.contract.read` | `records:contracts:contract:read` | 待实现 |
| `contracts.contract.write` | `records:contracts:contract:write` | 待实现 |
| `contracts.contract.delete` | `records:contracts:contract:delete` | 待实现 |
| `contracts.project.read` | `records:contracts:project:read` | 待实现 |
| `contracts.project.write` | `records:contracts:project:write` | 待实现 |
| `contracts.project.delete` | `records:contracts:project:delete` | 待实现 |
| `contracts.settlement.read` | `records:contracts:settlement:read` | 待实现 |
| `contracts.settlement.write` | `records:contracts:settlement:write` | 待实现 |
| `contracts.settlement.delete` | `records:contracts:settlement:delete` | 待实现 |

### Art 的实际判定范围

1. `rg -n -F 'hasPermission(' labos-handoff-20261117-r2/labmg/frontend/src` 命中 8 行。其中 2 行是 `RoutePermissionValidator` 对**路由路径**的检查；另外 6 行来自 `api/native-navigation.ts`、`views/{management,audit,trash}/index.vue`。按符号查得的 24 行还含声明、导入及同名局部变量，不是 24 个权限。
2. 导航遍历 `moduleTitles`：`materials` 入口无条件可打开，`management/permissions` 实查 `permissions.read`，`datahub` 枚举三种权限，其余合法目标查 `<target>.read`。再合并管理、审计按钮及回收站 `can` 转发，按旧 `records` 的八个合法模块展开 `row.module + '.write' / '.delete'`。合计 **34 个**可能被 `hasPermission` 比对的业务键；包括前端可能比对但旧后端拒绝执行的物资写删键。
3. 为免漏掉不叫 `hasPermission` 的判定，还核对了 `views/datahub` 的八个模块读取、`views/records` 的模块键以及 [records.ts](../../labos-handoff-20261117-r2/labmg/frontend/src/api/records.ts) 的实际 `recordAllowed`：七个记录模块、38 分区、三种动作产生 114 个细键。合并去重为 **149 个**前端直接检查的旧键。物资页面主要消费后端的 `capabilities` 或单据级布尔值，管理页还会展示整个旧目录；这些都不是额外的前端权限字符串。剩下的目录项也逐行在表中。

### 核对脚本与实测

从仓库根目录用 PowerShell 7 和既有 Node 24 运行下列命令。脚本只读文件，不启动旧服务、不连数据库、不构建。断言失败即非零退出。

```powershell
$doc = Get-Content -LiteralPath platform/docs/PERMISSION-MAP.md -Raw -Encoding utf8
[regex]::Match($doc, '(?ms)^```js\r?\n(.*?)^```').Groups[1].Value | node --disable-warning=ExperimentalWarning --input-type=module -
```

```js
import assert from 'node:assert/strict'
import { readFileSync, globSync } from 'node:fs'
import { stripTypeScriptTypes } from 'node:module'
import { pathToFileURL } from 'node:url'
const read = path => readFileSync(path, 'utf8')
const old = 'labos-handoff-20261117-r2/labmg/', fe = old + 'frontend/src/'
const server = read(old + 'src/server.js'), doc = read('platform/docs/PERMISSION-MAP.md')
const literals = s => [...s.matchAll(/'([a-z0-9_.]+)'/g)].map(m => m[1])
const decl = name => server.match(new RegExp(`^const ${name}=\\[([^\\]]+)\\]`, 'm'))[1]
const modules = literals(decl('modules')), base = literals(decl('permissionCatalog'))
assert.match(decl('materialPermissions'), /^\.\.\.materialPermissions030,/)
assert.match(server, /permissionCatalog\.push\(\.\.\.materialPermissions\)/)
const special = [...literals(decl('materialPermissions030')), ...literals(decl('materialPermissions'))]
const sections = JSON.parse(server.match(/const permissionSections=(\{[^;]+\});/)[1]
  .replace(/(\w+):/g, '"$1":').replaceAll("'", '"'))
const actions = literals(server.match(/of Object\.entries\(permissionSections\)\)for\(const section of sections\)for\(const action of \[([^\]]+)\]\)permissionCatalog\.push\(`\$\{module\}\.\$\{section\}\.\$\{action\}`\)/)[1])
assert.deepEqual(actions, ['read','write','delete'])
assert.deepEqual(new Set(modules), new Set(Object.keys(sections)))
const fine = Object.entries(sections).flatMap(([m, ss]) => ss.flatMap(s => actions.map(a => `${m}.${s}.${a}`)))
const coarse = modules.flatMap(m => actions.map(a => `${m}.${a}`))
assert.ok(coarse.every(k => base.includes(k)))
assert.deepEqual([modules.length, fine.length, coarse.length, base.length-coarse.length, special.length], [8,135,24,12,12])
const source = [...base, ...special, ...fine]
const rows = [...doc.matchAll(/^\| `([\w.]+)` \| `([\w:]+)` \| (已实现|待实现|不迁移) \|/gm)]
const mapped = new Map(rows.map(([,k,v]) => [k,v]))
assert.equal(rows.length, 183); assert.equal(mapped.size, 183)
assert.equal(new Set(mapped.values()).size, 183); assert.deepEqual(new Set(mapped.keys()), new Set(source))
const aliases = {'materials.catalog.write':'materials:catalog','materials.acceptance.write':'materials:receive','materials.issue.write':'materials:issue'}
const reserved = new Set(['audit.write','materials.write','materials.delete', ...fine.filter(k => k.startsWith('materials.') && !k.endsWith('.read'))])
const sql = read('platform/sql/002-materials.sql')
const controller = read('platform/backend/ruoyi-admin/src/main/java/com/ruoyi/lab/controller/MaterialController.java')
const enabled = new Set(['materials:read', ...Object.values(aliases)])
for (const [,k,v,status] of rows) {
  const recordKey = fine.includes(k) || coarse.includes(k) && !k.startsWith('materials.')
  assert.equal(v, aliases[k] ?? (recordKey ? 'records:' : '') + k.replaceAll('.', ':'), k)
  assert.equal(status, reserved.has(k) ? '不迁移' : enabled.has(v) ? '已实现' : '待实现', k)
  if (enabled.has(v)) assert.ok(sql.includes(`'${v}'`) && controller.includes(v), v)
}
assert.ok(![...mapped.values()].includes('materials:apply') && sql.includes("'materials:apply'") && controller.includes('materials:apply'))

const direct = new Set(), art = new Set()
const nav = await import(pathToFileURL(fe+'api/native-navigation.ts'))
// 均返回 false，让导航 OR 条件遍历每个分支；“*”只是管理员哨兵。
const probe = (set, granted) => ({includes(k) { if (k !== '*') set.add(k); return granted(k) }})
for (const target of Object.keys(nav.moduleTitles)) nav.canOpenModule(target, probe(direct, () => false))
const callFiles = globSync('**/*.{ts,tsx,vue,js,jsx,mjs}', {cwd:fe}).map(p => p.replaceAll('\\','/'))
  .map(p => [p, read(fe+p).split(/\r?\n/).filter(l => l.includes('hasPermission('))]).filter(([,ls]) => ls.length)
assert.deepEqual(callFiles.map(([p]) => p).sort(), ['api/native-navigation.ts','router/core/RoutePermissionValidator.ts','views/audit/index.vue','views/management/index.vue','views/trash/index.vue'])
const view = name => read(fe+'views/'+name+'/index.vue')
const calls = text => [...text.matchAll(/\bcan\(([^()]*)\)/g)].map(m => m[1])
function addCalls(text, set, domains) {
  for (const expr of calls(text)) {
    const literal = expr.match(/^'([\w.]+)'$/)
    if (literal) { set.add(literal[1]); continue }
    const dyn = expr.match(/^(.+?)\s*\+\s*'(\.\w+)'$/)
    assert.ok(dyn && domains[dyn[1]], 'unhandled can(): '+expr)
    for (const m of domains[dyn[1]]) set.add(m+dyn[2])
  }
}
for (const name of ['audit','trash','management']) {
  const text = view(name)
  for (const [,arg] of text.matchAll(/hasPermission\(user\.info\.buttons \|\| \[\], ([^)]*)\)/g)) {
    if (arg === 'permission') addCalls(text, direct, {'row.module':modules})
    else { assert.match(arg,/^'[\w.]+'$/); direct.add(arg.slice(1,-1)) }
  }
}
for (const k of direct) art.add(k)
const hub = view('datahub')
const hubModules = [...hub.match(/const modules = computed\(\(\) => (.*?)\.filter/)[1].matchAll(/\['(\w+)',/g)].map(m => m[1])
assert.deepEqual(new Set(hubModules), new Set(modules))
addCalls(hub, art, {'entry[0]':hubModules})
addCalls(view('records'), art, {module:nav.recordModules,'module.value':nav.recordModules})
// 仅装载 recordConfigs 与纯鉴权函数，不加载前端请求客户端。
const pure = read(fe+'api/records.ts').match(/^const choices =[\s\S]+?(?=^export function recordListPath)/m)[0]
const {recordAllowed, recordConfigs} = await import('data:text/javascript,'+encodeURIComponent(stripTypeScriptTypes(pure)))
assert.deepEqual(new Set(Object.keys(recordConfigs)), new Set(nav.recordModules))
for (const [m, cfg] of Object.entries(recordConfigs)) {
  assert.deepEqual(new Set(cfg.sections.map(([s]) => s)), new Set(sections[m]))
  for (const action of actions) recordAllowed(probe(art, k => k !== '*'), {module:m,category:'',data:{}}, action, ['ADMIN'])
}
for (const k of art) assert.ok(mapped.has(k), 'unmapped Art key: '+k)
assert.equal(direct.size,34); assert.equal(art.size,149)
console.log(`source: sections=${fine.length} modules=${coarse.length} general=${base.length-coarse.length} materials=${special.length}; map=${mapped.size}/${source.length}`)
console.log(`Art: literal hit lines=${callFiles.reduce((n,[,ls])=>n+ls.length,0)}; hasPermission=${direct.size}/${direct.size}; incl. equivalent checks=${art.size}/${art.size}; missing=0`)
console.log(`status: implemented=${enabled.size} pending=${mapped.size-enabled.size-reserved.size} not_migrated=${reserved.size}`)
```

实测输出：

```text
source: sections=135 modules=24 general=12 materials=12; map=183/183
Art: literal hit lines=8; hasPermission=34/34; incl. equivalent checks=149/149; missing=0
status: implemented=4 pending=162 not_migrated=17
```
