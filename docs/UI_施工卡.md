# UI 施工卡（执行指令）

基线：`0.10.1`／`docs/UI_DESIGN_SYSTEM.md`。编写日期：2026-10-22。

2026-10-26 续篇：本轮 0.13.1 按 [R 系列整改方案](UI_整改方案.md)执行 R0–R2。本卡下文保留原 T 系列历史指令；冲突处由文末第 10 节限定替代。

## 0. 这张卡怎么用

**这张卡是施工指令，不是设计参考。** 每一条都写明了「改哪个文件、哪个选择器、现在是什么、改成什么」。

- **不要重新做设计判断。** 卡里写 `13px` 就写 `13px`，不要因为"看起来可以 14px"而改。所有数值已按中文可读性和 WCAG AA 验过。
- **卡里没写的，不要改。** 你觉得该改但卡里没有 → 停下来记进提交说明的"待确认"，不要顺手做。
- **设计意图与实现冲突时，以卡为准，并在提交说明里写明冲突点。**
- 设计规范原文（`docs/UI_DESIGN_SYSTEM.md`）只在卡里指向它时去查，不要通读后自行发挥。

---

## 1. 三条铁律（违反即返工）

1. **不改压缩行。** `src/public/styles.css` 第 1 行是整份压缩 CSS（约 3000 字符单行，含 `:root` 变量与全部基础样式）。**不要编辑它、不要格式化它、不要拆行。** 所有改动以新文件覆盖层的形式追加，靠加载顺序生效。
2. **不写第二套模板。** 手机端表格转卡片**只允许 CSS 重排**，禁止在 `material.js` 里按屏宽分支输出不同的 `innerHTML`。
3. **旧类名全部保留。** 新样式用新类名叠加。不重命名、不删除 `.side` / `.nav` / `.page` / `.table` / `.pill` / `.primary` 等现有类，否则会连带打断 11 个前端脚本和现有测试。

---

## 2. 文件归属

| 文件 | 动作 | 说明 |
| --- | --- | --- |
| `src/public/tokens.css` | **新建** | 设计令牌 + 全局排版覆盖层 |
| `src/public/responsive.css` | **新建** | 断点与表格转卡片（第 4 节） |
| `src/public/index.html` | 改 | 在两个 `<link>` 处按顺序插入新文件（见 2.1） |
| `src/public/styles.css` | **不动** | 见铁律 1 |
| `src/public/material.css` | 追加 | 只在文件末尾追加物资模块的新类名，不改已有规则 |
| `src/public/*.js` | 按卡改 | 仅限第 5、6 节点名的位置 |

### 2.1 加载顺序（决定覆盖是否生效）

`tokens.css` 必须在 `styles.css` **之后**；`responsive.css` 最后。

```html
<link rel="stylesheet" href="/styles.css">
<link rel="stylesheet" href="/material.css">
<link rel="stylesheet" href="/tokens.css">      <!-- 新增：令牌 + 排版覆盖 -->
<link rel="stylesheet" href="/responsive.css">  <!-- 新增：断点 + 表格转卡片 -->
```

> `index.html` 里现有的 `<link>` 若是别的顺序，**只插入这两行，不重排已有行**。

---

## 3. 令牌层（`tokens.css`）

### 3.1 变量必须映射旧变量

现有变量在 `styles.css` 第 1 行 `:root` 内，只有 8 个：`--navy --blue --bg --line --text --muted --green --red`。

**新令牌必须用 `var()` 引用旧变量，不许重新硬编码同一个色值。** 这样以后调整品牌色只需改一处。

```css
:root{
  /* 品牌（全部引用旧变量，禁止写死色值） */
  --c-navy:        var(--navy);
  --c-primary-500: var(--blue);
  --c-bg:          var(--bg);
  --c-line:        var(--line);
  --c-text:        var(--text);
  --c-text-2:      var(--muted);
  --c-success:     var(--green);
  --c-danger:      var(--red);

  /* 新增派生色（旧变量里没有的） */
  --c-primary-50:#eef4ff;
  --c-subtle:#fafbfd;
  --c-surface:#fff;
  --c-text-3:#8a98ab;

  /* 字号阶梯：6 级，无 11px */
  --fs-page:22px;   /* 页面标题 */
  --fs-panel:18px;  /* 面板标题 */
  --fs-body:14px;   /* 正文、表格主字段 */
  --fs-label:13px;  /* 表单标签、表头、次级信息 */
  --fs-note:12px;   /* 唯一的说明文字档 */

  /* 间距阶梯：8 的倍数 */
  --sp-1:4px; --sp-2:8px; --sp-3:12px; --sp-4:16px; --sp-5:20px; --sp-6:24px;
  --sp-7:32px;

  /* 控件 */
  --h-control:36px;
  --h-row:44px;
  --h-row-2:64px;
  --r-sm:8px; --r-md:12px; --r-lg:14px;
  --ring:0 0 0 3px #2c6df63d;   /* 品牌色 8 位透明变体：审计脚本允许此例外，纯色值仍必须写 var() */
}
```

### 3.2 排版覆盖（写完 3.1 立刻跟上，否则令牌没生效）

```css
/* 表格：主字段 14px，标签 13px，单元格 11/14，数字右对齐 */
.page .table th{font-size:var(--fs-label)}
.page .table td{font-size:var(--fs-body);padding:11px 14px}
.page .table th{padding:10px 14px}
.page .table td:has(> strong){line-height:1.35}

/* 状态徽章：11px → 13px（现有 .pill 是 11px） */
.pill{font-size:var(--fs-label);padding:3px 9px;border-radius:20px;font-weight:500}
.mw-badge,.mw-toolbar label,.mw-field label{font-size:var(--fs-label)}
.ms-files input{font-size:var(--fs-label)}

/* 说明文字：12px 是下限，不得再小 */
td small,.card small,.field small,.mw small,.mw-dialog small,.mw-field small,.mw-version{font-size:var(--fs-note)}

/* 数字列：右对齐 + 等宽数字（只作用于打了 .num 的列，见第 6 节） */
.page .table .num,.page .table td.num{text-align:right;font-variant-numeric:tabular-nums}

/* 焦点环：深色侧栏与浅色面板都要看得见 */
:is(button,input,select,textarea,a,[tabindex]):focus-visible{
  outline:2px solid var(--c-primary-500);outline-offset:2px;box-shadow:var(--ring)
}
.side :is(button,a):focus-visible{outline-color:#7fa9ff}
```

> `:has()` 在 2023 年后的所有主流浏览器可用；本项目无 IE 需求。若 `:has()` 因故不可用，删掉那条规则，不要用 JS 补。

---

## 4. 断点与表格转卡片（`responsive.css`）

### 4.1 断点定义（替换旧的 900/600）

| 名称 | 范围 | 行为 |
| --- | --- | --- |
| 桌面 | ≥ 1280px | 侧栏 245px（保持现值）、表格全列 |
| 窄桌面 | 1024–1279px | 侧栏 72px 图标条、表格全列 |
| 平板 | 768–1023px | 侧栏 72px、表格横向滚动留在自身容器内 |
| 手机 | ≤ 767px | 侧栏变抽屉、**表格必须转卡片** |
| 小屏 | ≤ 390px | 卡片单列、控件全宽 |

**旧的 `900px` / `600px` 规则不要删**（它们在 `styles.css` 压缩行内，删不得）。新断点写在 `responsive.css`，靠加载顺序覆盖；新旧重叠区段以新文件为准。

### 4.2 表格转卡片（最容易做错的一处，照抄）

**前提**：表格必须是现有结构 `<div class="table"><table><thead><tr><th>…`。不要改 HTML 结构。

```css
@media (max-width:767px){
  /* 容器不再横向滚动——这是手机端溢出的根源，
     现状是 table{min-width:760px} 把容器撑破 */
  .page .table{overflow:visible;border:0;background:transparent}
  .page .table table{min-width:0;display:block}
  .page .table thead{display:none}
  .page .table tbody{display:block}

  .page .table tr{
    display:grid;grid-template-columns:1fr 1fr;gap:6px 12px;
    padding:12px 14px;margin-bottom:10px;
    background:var(--c-surface);border:1px solid var(--c-line);border-radius:var(--r-md);
  }
  .page .table td{
    display:block;padding:0;border:0;font-size:var(--fs-body);min-width:0;
    overflow-wrap:anywhere;
  }

  /* 字段名来自 data-label，见 4.3 */
  .page .table td[data-label]::before{
    content:attr(data-label);
    display:block;font-size:var(--fs-note);color:var(--c-text-2);
    margin-bottom:2px;
  }

  /* 首列（名称/勾选框）占满一行并加粗 */
  .page .table td:first-child{grid-column:1/-1;font-weight:600}

  /* 分组行：colspan 行会错位，单独压成组标题卡 */
  .page .table tr:has(td[colspan]){grid-template-columns:1fr;background:var(--c-subtle)}

  /* 操作列：按钮撑满并靠右 */
  .page .table td.cell-act{grid-column:1/-1;display:flex;justify-content:flex-end;gap:8px;padding-top:4px}
}
```

### 4.3 `data-label` 注入（唯一允许的一次性脚本改动）

手机端卡片的字段名靠 `td::before{content:attr(data-label)}`，`data-label` 必须来自 `thead`。**在表格渲染完成后统一注入，不要在每张表的 render 函数里手写。**

在 `src/public/app.js` 顶部工具区（与其它 `function` 同级）加：

```js
// 表格转卡片：从 thead 取字段名注入 data-label（手机端卡片用）
function labelTable(root){
  (root || document).querySelectorAll('table').forEach(table=>{
    const ths = [...table.querySelectorAll('thead th')].map(th=>th.textContent.trim());
    if(!ths.length) return;
    table.querySelectorAll('tbody tr').forEach(tr=>{
      const tds = [...tr.children];
      // 分组行（colspan）跳过，否则标签整体错位
      if(tds.some(td=>td.hasAttribute('colspan')) || tds.length !== ths.length) return;
      // 首列是勾选框时 th 文本为空，字段名应取第 2 列，勾选框浮到卡片右上角
      tds.forEach((td,i)=>{
        const label = ths[i] || (i === 0 ? ths[1] : '') || '';
        if(i === 0 && /checkbox|radio/.test(td.querySelector('input')?.type || '')) return;
        if(label) td.setAttribute('data-label', label);
        else if(i === 0 && ths[1]) td.setAttribute('data-label', ths[1]);
      });
    });
  });
}
```

调用点：每个把 `innerHTML` 写进列表容器的函数**末尾**加一行 `labelTable(容器)`。物资模块在 `material.js` 的列表渲染函数中调用。

> 若某张表首列是勾选框，额外加 CSS：`.page .table tr{position:relative}` 且 `.page .table td:first-child input{position:absolute;top:12px;right:14px}`。

### 4.4 手机导航（三态同一份 DOM）

```css
@media (max-width:767px){
  .side{
    width:min(280px,82vw);transform:translateX(-100%);
    transition:transform .26s cubic-bezier(.32,.72,0,1);z-index:80;
  }
  body.drawer-open .side{transform:none}
  body.drawer-open .scrim{display:block}
  .scrim{display:none;position:fixed;inset:0;background:#0f172399;z-index:75}
  main{margin-left:0;width:100%}
  header{height:auto;position:sticky;top:0;z-index:40}
  .page{padding:14px}
  /* 触控下限 44px */
  .page button,.nav button{min-height:44px}
  /* 批量操作条贴底，避开底部导航 */
  .bulkbar{bottom:calc(68px + env(safe-area-inset-bottom))}
}
@media (max-width:390px){
  .page{padding:12px}
  .page .table tr{grid-template-columns:1fr}
  .grid{grid-template-columns:1fr}
}
```

底部导航（≤767px 固定 5 项：工作台 / 物资 / 验收 / 库存 / 更多）需要新增 DOM，归到批次 F，**不要在本批次顺手做**。

---

## 5. 逐项施工清单

按批次顺序，每项独立可交付、可回滚。

### 5.1 T1 令牌与排版（可独立于任何功能批次，风险最低）

| 位置 | 现在 | 改成 |
| --- | --- | --- |
| 新建 `tokens.css` | 无 | 第 3.1 + 3.2 节全文 |
| `index.html` `<link>` 区 | 只有 `styles.css` / `material.css` | 追加 `tokens.css` |
| `.pill` | `font-size:11px` | `13px`（3.2 已含） |
| `th` | `12px` | `13px` |
| `td` | `13px` / padding `13px 15px` | `14px` / padding `11px 14px` |

**验收**：桌面端表格一屏多显示 2–3 行；状态徽章明显变大；无任何 11px 正文。

#### 5.1.1 全部 7 处 11px 的处理（已逐个核实，不要自己再找）

全部靠 `tokens.css` 末尾的覆盖层解决，**不要编辑 `material.css` / `material-scan.css` 的原规则**（它们也是紧凑单行格式，与 `styles.css` 同理）。

| # | 选择器 | 文件 | 用途 | 目标 |
| --- | --- | --- | --- | --- |
| 1 | `.pill` | `styles.css` | 状态徽章 | **13px** |
| 2 | `.mw-toolbar label` | `material.css` | 表单标签 | **13px** |
| 3 | `.mw-badge` | `material.css` | 物资徽章 | **13px** |
| 4 | `.ms-files input` | `material-scan.css` | 文件输入 | **13px** |
| 5 | `.mw small` / `.mw-dialog small` | `material.css` | 说明文字 | **12px** |
| 6 | `.mw-field small` | `material.css` | 字段说明 | **12px** |
| 7 | `.mw-version` | `material.css` | 版本号 | **12px** |

前 4 处是正文级（必须 ≥13px），后 3 处是说明级（12px 为下限）。改完后 `node scripts/ui-audit.js` 的「字号下限」应报 0 处违规、「字号存量」警告消失。

### 5.2 T2 断点与表格转卡片

| 位置 | 动作 |
| --- | --- |
| 新建 `responsive.css` | 第 4 节全文 |
| `index.html` | 追加 `responsive.css`（最后一行） |
| `app.js` | 加 `labelTable()` 函数（4.3） |
| 各列表渲染函数 | 末尾加 `labelTable(容器)` 调用 |

**验收**：390px 宽度下，任一列表页**无横向滚动**，每行显示为带字段名的卡片。

### 5.3 T3 验收页就地匹配/新建（对应优化方案批次 B）

| 位置 | 现在 | 改成 |
| --- | --- | --- |
| 验收表单 | 物资信息为空时只能退出 | 表单内加"物资信息"区块：名称预填申报值、检索命中即关联、未命中展开「规格/单位/分类」并调建档接口 |

前端结构参考 `docs/prototypes/ui-redesign.html` 的 `data-page="acceptance"`，**只取结构与字段，不取配色**（配色以 `tokens.css` 为准）。

### 5.4 T4 库存台账七列（对应优化方案批次 C）

列顺序固定：**入库时间 · 名称 · 数量 · 规格 · 单位 · 厂家 · 备注**。

```css
/* material.css 末尾追加 */
.page .table td.num{text-align:right;font-variant-numeric:tabular-nums}
.stock-group-head{background:var(--c-subtle);font-weight:600}
.stock-expiry-soon{border-left:3px solid #d98324}   /* 临期：行首色条，不整行变色 */
```

规则：数量列加 `class="num"`；临期标记只加行首色条，**不得改整行背景色**（会破坏可读性与打印）。

---

## 6. 禁止事项（每条都有具体理由）

| 不要做 | 为什么 |
| --- | --- |
| 编辑 `styles.css` 的压缩行 | 单行 3000+ 字符，任何编辑都极易破坏相邻规则且 diff 不可读 |
| 为手机端另写卡片 `innerHTML` | `material.js` 会维护两份模板，后续每次改字段都要改两处，这是本项目最易出错的位置 |
| 重命名现有类名 | 11 个前端脚本 + 现有测试都依赖 `.page` / `.table` / `.pill` 等 |
| 引入 CSS 框架 / Web Font / 构建链 | `AGENTS.md`：不新增运行时依赖，交付特征是"4 个直接依赖 + 无构建" |
| 用 JS 按屏宽切换布局 | 断点应在 CSS；JS 判断屏宽会导致 resize 时不重算、打印时错乱 |
| 删掉旧 `@media(max-width:900px/600px)` | 它们在压缩行内，删改风险高于收益；新断点靠覆盖生效 |
| 把 `:has()` 换成 JS 补丁 | 不支持时删掉该规则即可，功能不受影响 |

---

## 7. 交付前自检（必须执行并贴结果）

```pwsh
node scripts/ui-audit.js      # 设计合规审计：存量 / 新增两类，新增违规会让退出码为 1
npm test                      # 现有基线不得变红
node scripts/check.js         # 语法
```

浏览器实测（项目已有真实浏览器断言基建，见 `tests/mobile-layout.test.js`）：

- 390px 宽度：列表页无横向滚动，卡片字段名齐全
- 768px 宽度：侧栏为图标条，表格留在自身容器内滚动
- 1440px 宽度：桌面双栏布局与此前一致
- 打印预览：单据列不缺、不截断

**提交说明里必须写清**：做了哪几项 T 编号、审计输出的新增违规数、实测了哪几个宽度、哪些没验证。

---

## 8. 与优化方案的关系

- 本文是 `docs/优化方案.md` 的**界面部分施工细则**，不改变其批次划分。
- T1 可与任意批次并行（纯样式）；T2 必须在 T3/T4 之前（否则新页面又要补一遍适配）。
- 冲突时以 `docs/优化方案.md` 的硬约束为准，本文只补充"怎么做"。

## 9. W1–W4：记录工作区（0.13.0，2026-10-23）

用户已批准[页面密度与记录工作区方案](UI_WORKSPACE_OPTIMIZATION.md)实施。本节补充原T1–T4未覆盖的页壳、导航和滚动边界，不把此前原型验证当成正式页面验收。

| 编号 | 文件与选择器 | 施工要求 |
| --- | --- | --- |
| W1 | `server.js` `/api/auth/me`；`app.js` `.header-identity`、`#logout` | 复用package版本返回`appVersion`，常驻账号、版本和“退出登录”；保留真实注销与未保存／提交保护。搜索和新建放业务工具栏，避免挤压账号区 |
| W1 | 新增`workspace.js`／`workspace.css`，在`responsive.css`后加载 | 复用原table／dialog与事件，统一表头、记录网格、完整工作区详情及分页；已有服务端分页不得再次切DOM，派生分页不能复制后失去处理器或上下文 |
| W2 | `material.js` 物资信息库／基础设置，`material.css`追加 | 物资库真实翻页、名称14px主显／编码12px次显；分类、区域、库位、编号分别查看，保留原能力，不增加区域改名等业务 |
| W3 | `material.js` 各记录表／详情 | 保留库存七列与全局合计，批次数量分别标注；验收进度与历史事件分区；三级返回保留查询、页码和原页签，历史流水不变成可编辑单元格 |
| W4 | `archive.js`／`asset.js`／`contract.js`／`quality.js`／`audit.js`／`datahub.js`，新增`module-workspace.css` | 去重复横幅，分类用紧凑页签；设备保留真实统计摘要，生命周期使用记录表；导出／备份按用途分区，已有权限与导出内容不变 |

桌面普通列表以1366×768和1440×900核对筛选、完整记录和分页同屏；900×650、768×1024与390×844验证必要滚动及同DOM卡片，1366×480验证末字段和保存仍可达。不能用硬裁切、缩小字号或隐藏错误来达成“一屏”。长文本、更多菜单、未保存离开、版本缺失、真实注销和打印必须单独检查。

本节继续遵守原三条铁律和字号／颜色令牌。交付运行普通及严格UI审计、语法、完整现有回归，并追加正式页面真实API与浏览器检查；仅新增共享JS/CSS时不引入构建链或运行依赖。

## 10. R0–R2 施工补充（0.13.1，2026-10-26）

- 本轮只执行 R0–R2；R3/R4 留在后续 0.13.2，不将其验收项写成本轮完成。
- 字号采用 micro 11／note 12／label 13／body 14／panel 18／page 22／metric 24 七档，行高采用 tight 1.3／body 1.5／prose 1.7。正文与表单标签下限仍为 13px，说明下限仍为 12px。
- 替代第 3、5.1.1 节的 pill 13px 要求：仅 `.pill`、`#app-version`、`.ws-context [data-ws-version]` 可用 `font-size:var(--fs-micro)`；禁止裸 11px、正文引用 micro、通过其他变量间接引用 micro。新的单位／角标选择器须明确补充用途与审计，不默认放行。
- 统一屏幕表格 8×12px 内边距、表头 13px、正文 14px 和竖线；fixed 仅作用于桌面／平板的真实 `<table>`。通过既有 `cell-act` 标记识别操作列，不能把库存末列备注当操作。
- R2 允许修改 `material.js` 的共享页签显示及其明确点击调用者；复用原 resize 监听更新溢出状态，首次进入从头显示，用户点击才显露选中项，不创建第二套 DOM。
- `styles.css` 与其他压缩前缀保持不动；屏幕排版不覆盖打印。按五档真实浏览器、必要的低高度与打印检查验收，审计通过只说明静态规则符合，不能代替视觉与业务回归。
- 回滚涉及本轮 CSS、页签 JS、审计与相应测试，不再使用“只回滚四份 CSS”的旧描述。

## 11. M1–M4 施工补充（0.14.0，2026-10-26）

用户已批准[按单验收简化方案](MATERIAL_WORKFLOW_SIMPLIFICATION.md)及其补充流程。本节限定本次新增范围，不以此标记旧 R3/R4 全部完成。

| 编号 | 文件、选择器 | 施工要求 |
| --- | --- | --- |
| M1 | `material.js` 主入口、物资设置 | 主页只保留申报／验收／库存；物资信息库及原设置移入设置区，保留普通人员查询及既有角色＋操作权限 |
| M2 | 新增 `material-acceptance.js`；`material.css` 追加 `.mw-order-*`／`.mw-arrival-*` | 按单分页、完整明细；剩余量预填，实付金额、申报／实到厂家、位置常驻，差异就地展开；办理验收与到货清单切签，资料不得挤压验收表。桌面扣除表头后至少可见一整行，本区操作列在768px以上固定右侧；低高度及手机允许必要滚动，手机可返回选单列表；错误、返回、提交和退出均可达 |
| M3 | 新增 `material-original.js`／`material-original.css`；`app.js` 登录恢复；`index.html` 引入 | 固定修订原单复用单套表格 DOM、集中 `labelTable()`；纸面单号／修订／QR 和勾选、实到、备注留白。二维码采用当前有效访问 origin，登录后回到同一修订。原单 A4 打印独立作用域，不改实物标签校准 |
| M4 | `material.js` `.mw-compact` 短操作 | 只精简申报明细、资料维护、领用及期初补录短表单；长记录、标签设计和复杂明细继续原工作区，不全站压缩 dialog |

继续遵守压缩前缀不动、同 DOM 响应式、原类名及令牌。五档宽度、低高度、长单据和真实 API 工作流需单独验证；普通及严格 UI 审计通过不能替代事务、权限、设备或视觉验收。

## 12. 0.14.2：物资表列宽与库存页内领用（2026-10-27）

本轮只调整明确物资表的列宽、库存短领用表单与重复账号栏，不据此标记旧 R3/R4 全部完成。以下规则替代第 10 节及此前覆盖层中“全部桌面表 fixed、首列统一 26%、按数字单元格或列号猜日期／数量宽度”的实现；表格字号、内边距、手机同 DOM 卡片与真实操作列 sticky 规则继续保留。

| 文件、选择器 | 施工要求 |
| --- | --- |
| `tokens.css` 桌面表格覆盖 | 删除通用 fixed／首列宽度、数字统一 104px 及根据内容猜日期／名称宽度；保留换行、数字对齐与真实 `cell-act` 操作列规则 |
| `material.js` 共享 `table()` | 通过可选表类参数把语义类放到实际 `<table>`，不得加第二套表格 DOM；仅四类主表 fixed，其余表保留原生 auto，按单验收已有 fixed 独立保留 |
| `material.css` 末尾 `screen and (min-width:768px)` | 库存 `.mw-stock-table` 依次为 116px／23%／96px／18%／68px／10%／余宽；末列是备注，不按操作列处理。申报 `.mw-request-table` 为余宽／88px／88px／116px／104px／176px；领用 `.mw-issue-table` 为 116px／22%／10%／96px／余宽／12%／144px；物资库 `.mw-catalog-table` 为余宽／18%／80px／80px／68px／104px／160px。六类表内的旧文本 min/max-width 不参与列分配，不新增宽表 min-width |
| `.mw-request-items-table`／`.mw-opening-items-table` | 保留 auto，明确申报数量 88px、进度 116px、操作 152px；期初数量金额 128px、批次有效期 132px、操作 96px。余列由浏览器按内容分配，避免现有最小表宽下用途或位置被固定列挤空 |
| `material.js`／`material.css` `.mw-issue-inline`、`.mw-issue-summary` | 复用原领用表单、校验、版本保护与请求流程，嵌入库存表上方 `#mw-inline-form-slot`，不打开模态遮罩。摘要按名称规格／批次位置分成两逻辑行，允许完整换行；数量与用途两列，用途初始两行且可扩展，手机单列。提交、取消、错误与长文本均可达，不靠裁切或隐藏错误压缩高度 |
| `workspace.js` | 页内短表单不重复插入账号／退出栏，完整工作区保持原账号上下文与真实退出流程 |

新增 CSS 只在分行区或文件末尾追加，不触碰压缩前缀；列宽只作用于 768px 以上屏幕，不覆盖手机或打印。先运行普通及严格审计，再以真实浏览器核对四主表长名稳定、库存名称与规格相对宽度、备注可读、768px 表内滚动与操作可达、390px 同 DOM 卡片，以及内联领用取消／错误／提交和打印七列。静态审计通过不代表浏览器、API 或设备验收完成。

## 13. 截图纠正：全局账号与下级工作区（2026-10-27）

用户在0.14.2截图中确认完整验收记录仍重复账号栏、申报及物资库首列占据过多空白、短表单贴到屏幕左侧。以下要求替代第12节“完整工作区保持原账号上下文”和相关列宽，不把旧版静态／浏览器通过作为本次问题已解决的证据。

- `workspace.js`：所有经Workspace打开的下级工作区只使用主框架现有账号、版本与退出，不再注入`.ws-context`。外置工作区用非模态`show()`，只禁用业务背景和非当前子层；主header及侧栏保留实际可点击能力，继续经过未保存、忙态和未知结果保护。保留原专门关闭事件、Escape、嵌套返回及焦点恢复；扫码／标签等独立模态不在本次替换范围。
- `workspace.css`末尾：外置子工作区位于全局header下方及侧栏右侧，背景业务内容隐藏且不可操作，只显示当前子层。短表单在该内容区域水平居中、最大760px，限制可用高度、表体必要滚动；手机单列、底部操作可达。手机以`.ws-dialog .mw-dialog-body>.mw-table table{min-width:0}`覆盖旧600px表格限制，内部卡片和操作按钮也不得横向被裁。页内领用表单保持原布局，屏幕规则不覆盖打印。
- `material.css`末尾，768px以上：申报表六列依次32%／9%／9%／18%／12%／20%；物资库七列30%／22%／11%／8%／8%／9%／12%。各列总和100%，不把全部余宽交给名称；删除`tokens.css`按按钮内容猜物资操作列宽的三条旧规则，通用96px规则排除已有六类语义表，由各语义表自行配置。库存七列及手机卡片规则保持，长内容可换行，不新增表格最小宽度。
- 验证必须包含完整验收记录、物资详情／批次／单件三级返回和新建／编辑表单：全局账号仅一份、header位置不动、真正点击退出触发原脏输入保护（不得以脚本直接调用onclick替代），背景不可编辑，Escape与保存状态正确；宽屏、125%缩放相当尺寸、五档宽度及低高度检查列宽、居中和操作可达。普通及严格审计仍须通过，未实际执行的设备／发布验证单独说明。

## 14. 布局密度V1施工（2026-10-29，用户已批准实施）

用户明确“按此方案优化一版”，批准[布局方案第0节](UI_LAYOUT_BALANCE_PLAN.md#0-优化方案v1本次评审稿)。本节仅替代第12／13节的申报、物资库列宽，以及第4节本范围手机390单列与通用首列主显；其他业务、权限、字号、打印和工作区保护继续遵守旧卡。旧原型和0.14.4测试不当成本轮实现证据。不改版本、依赖、压缩前缀、冻结工作树或NAS。

| 编号／文件与选择器 | 本次明确施工要求 |
| --- | --- |
| V1-A `material.js` `.mw-head`、`.mw-nav`、`.mw-subnav`、`#mw-filters` | 保留三主入口与全部原动作；扫码、使用说明及库存的领用记录／期初等低频动作收进原生details更多，不能删入口或权限。搜索／查询保持一行，高级状态／日期／区域／仓库按需展开；当前条件可见且可重置。查询字段与原绑定、页码返回合同保留 |
| V1-A `material.js` `table()`、`requestRows()`、物资库表；`module-workspace.css`末尾 | 表头允许字符串或`[文字,语义类]`，仍转义文字、同一table DOM。申报创建人128px／项数96px／日期150px／状态112px／操作132px，主题吸收余宽；物资库单位管理128px／分类112px／状态88px／库存96px／操作132px，名称规格共享余宽。仅明确语义表生效，768至1279允许必要表内滚动，不新增全局宽表min-width，不覆盖打印 |
| V1-A `material.js` `fitRecords()`、分页、设置页；`module-workspace.css`末尾 | 本批普通物资列表改为稳定每页10条并提供10／20／50选择，沿用原服务端分页，不按最长行动态重请求或再切DOM。切换条数回第1页、返回保留条数。设置正文最大1040px，176px局部导航，手机同DOM顺排，编号位数约72px；原五类规则与流水合同不改 |
| V1-A `archive.js` `.archive-layout`、`.archive-toolbar`、档案表 | 分类栏改为有可见标签的select、当前结果计数及清除，保留原过滤状态与load返回；七列不删。查看／编辑改为有title与aria-label的图标并排，原data-permission及处理器保留，导出不变。档案表容器标`data-ws-fixed=true`供本次固定条数分页使用 |
| V1-B `material-acceptance.js` `.mw-order-layout`、`#mw-order-picker`、`.mw-order-panel` | 选单改按需打开，选中单据显示紧凑摘要与切单；编辑区占完整内容宽度，选单不再常驻220px争宽。保留原8列及`data-wf-*`关联，厂家申报值与实际值、数量与金额含义不变，切单仍经原guard，开关选单不丢草稿。保留历史／到货资料分区及未知结果原正文重试 |
| V1-B `material.css`末尾 `.mw-order-*`语义表 | 桌面给出选择36px／进度120px／合格数量100px／总额128px／厂家位置260px／状态80px／操作104px起始宽度，名称用余宽；不新增最小表宽。实际厂家与位置同单元分组。1100px及以下同DOM变多行网格，标签可见；保留表格直接容器与全部编辑字段。取消本区硬高度裁切，错误／提交／末字段可滚到；打印隔离 |
| V1-C `material.js`库存td；`responsive.css`末尾 `.mw-stock-table` | 原七列DOM不动，添加stock-date／stock-name／stock-quantity／stock-spec／stock-unit／stock-manufacturer／stock-note语义类。360至767两列：名称整行优先，数量单位随后，日期规格再次，厂家与备注各整行；≤359再单列。取消库存日期的通用首列加粗，字段名来自既有labelTable，不写第二套手机模板 |
| V1-C `workspace.css`末尾；`material.js`短表单字段类 | 仅`#mw-dialog.mw-compact`保持760px居中、去装饰阴影，单位约160px／数量金额约220px／日期约200px，手机解除短宽度限制；名称备注整行，系统编号只读。`#mw-view`及档案详情最大1120px居中，信息项去单独边框卡片。低高度内容滚动、底部动作可达，不改扫码／标签专用模态与页内领用流程 |
| V1-C `workspace.js` `show()`、`enhance()`、`fit()` | 只补`data-ws-module`供档案详情定域；为显式`data-ws-fixed=true`表增加10／20／50条固定派生分页并保留原DOM／事件。其他共享表仍按旧行为，不借此全站改分页。不得改变dirty／busy／unknown、show／close／Escape／焦点恢复及服务端wsSkip |
| V1共用 `workspace.js` `Workspace.icon()` | 可从已验证HTML中抽取实际用到的Lucide静态图标节点，以白名单名称返回固定SVG；复用所有调用，不接收任意SVG／属性或业务文本。图标aria-hidden，按钮自身有可访问名称；补充原Lucide／Feather许可，无运行依赖、无外网字体 |

施工细化：768至1279px仅申报／物资库两张语义表可用`width:max(100%,900px)`留出可读的名称列，滚动限定在表容器，不能扩展为全局最小表宽。非编号设置表标`.mw-settings-table`，其显式操作列128px，防止“设置字段类型”被通用96px列挤换行；编号表72px列标题用“位数”。紧凑搜索输入需清除旧max-width限制以填满搜索标签区，不在输入与查询之间留下不可用的空段。手机原有输入16px特例保留，不以正文14px要求缩小输入控件。

状态保留细化：候选搜索／翻页不能隐式换掉已选单据；重绘选单恢复本区焦点，不抢其他工作区焦点。条数／筛选的保留回调需重新经过原guard消费许可，不能泄漏到下一次导航；更多菜单不抢子工作区Escape。已选单被外部作废时保留原草稿、显示状态说明并禁新验收／结案，既有未知结果仍只允许原operation重试，不能清空原正文或幂等键。

补充验证：新增有针对性的前端VM断言，收紧安全测试为业务文本不能生成注入节点，不得因允许可信静态SVG而放松转义。真实专用PG＋Edge覆盖1920／1440／1366／1093等效缩放／900／768／390／360及低高度，标准1366验收无被迫横向编辑、390库存首条目标320px内、长名与更多菜单、离开保护、三级返回及打印。普通／严格审计、现有回归和新增检查均须记录真实结果及未验边界。

## 15. 综合方案V2施工（2026-10-30，用户已授权下一版开发及发布）

用户明确“按此方案开始下个版本的开发，注意按照惯例打包和发布”并续令继续，授权[综合方案V2](UI_CONSOLIDATED_PLAN.md)进入实现和交付。本节是本轮文件级指令；仅替代下面点名的视觉、反馈及详情组织，第14节业务及保护合同继续保留。先制作新合并HTML、核对代表视口，再将同一已授权方向落实到正式代码；旧方案、参考和冻结标签不改。未授权自动升级NAS。

| 编号／文件 | 本轮施工指令 |
| --- | --- |
| V2-A 新增`docs/prototypes/ui-unified-v2.html` | 使用离线合成数据，复用原balance可用结构与Lucide白名单，展示列表／全宽验收／详情和设置限宽。三主入口、唯一账号、按需选单、可重新展开、真实本地选择计数、筛选、返回保护及未知结果的演示反馈均须可用。不能以无反应按钮或缩放动画冒充业务实现；不连接真实接口 |
| V2-B `material.js` `.mw-head`、`.mw-nav`、`more()`、列表标题动作 | 旧类与处理器保留，业务页签采用下划线，模块工具的更多有明确“物资工具”名称与作用，本页导出等动作标明本页归属。不得移除扫码／设置／说明／库存分区或权限，手机同样可达；保持服务端分页、查询提交与返回合同 |
| V2-C `material.js`库存备注／领用用途及库存详情相关渲染 | 仅点名备注／用途提供约3行摘要与显式全文展开或详情入口，不全站截断名称、删除列。全文用既有转义，打印／导出仍全文。库存详情保持物资名称／编码／范围，现有基本资料、批次／单件、来源流水操作采用少量局部导航，复用原请求和三级返回，不新建业务流程、不重复顶栏账号 |
| V2-D `material-acceptance.js` `errorsMarkup()`、`receive()`的反馈 | 区分确定的校验失败、冲突、结果待确认和成功。`uncertain`不得显示“本次未入库”；只使用原正文／幂等键重试，保留busy／unknown锁。可定位错误才渲染字段跳转按钮，普通网络或全局错误作为文字。保持八列、厂家／位置常驻、按需选单、分次资料及原所有写接口 |
| V2-E `workspace.js`共享增强及明确通用状态调用方 | 通过现有增强入口为通用`.pill`赋有限语义，中性回退，保留原状态文字；不能把任意自由状态猜成成功、改变业务状态或覆盖物资既有正确分色。不新增依赖、全局观察器或新的分页机制 |
| V2-E `datahub.js`全局日期筛选 | 原起止input及id／事件保留，增加可见“开始日期／结束日期”与“至”，窄屏可换行；不改范围请求语义或已具可见标签的物资筛选 |
| V2-E `app.js` `renderRecords()`及其空态辅助 | 通用记录列表区分无匹配和无数据；有搜索／日期条件时给“清除筛选”并清空原三个条件、走原load；无条件且有当前模块写权限才给新建。只读不指向隐藏的新建按钮，不给审计等自定义模块虚构新建动作 |
| V2-F `module-workspace.css`／`workspace.css`／`responsive.css`允许末尾覆盖 | 仅定域实现下划线页签、自然结束的点名列表、清晰工具区、备注摘要、详情导航与低权重退出；保留竖线及令牌。页标题22／区块18／正文14／标签13／说明12，手机触控44及输入16特例保持，字距0。不写永久选单双栏、手机600px宽表、填空大白卡或全局fixed列宽 |
| V2-G `app.js`等通用表单未知态（仅经调用链核实后） | 若HTTP错误元数据被丢弃，透传既有`code/uncertain`；无幂等合同的新增不得因普通catch重新开放盲目重复保存。只补防误导和防重复交互，不声称新增服务端查证／幂等接口；输入、附件、退出与未保存保护均需相应测试 |
| V2验证 | 复用现有VM／真实PG／Edge测试补新增分支与保护断言。九档及低高度、长错误、长名称备注、菜单、计数、实际退出、三级返回、七列与原单打印均需分层记录；静态检查不替代视觉或业务验收 |

所有源码改动仅在点名职责内；共享行为需覆盖直接调用方。不改压缩CSS前缀、旧类名、加载链、数据库或既有打印校准。发布另行核对真实可用版本号，使用新标签；旧标签／Release资产不覆盖，不以打包job开始代替测试、容器门禁或公开发布完成。

## 16. 物资工作区下一版（2026-11-01，用户批准借鉴预案实施）

用户明确“按此方案开发下一个版本”，批准`UI_ART_MALL_ADOPTION_PLAN.md`中已明确的B／C批次。商城登录后截图仍缺失，本轮实现本地适配规则，不声称复刻该商业页面。D跨模块推广及E新增数据接口另行排期，不自动发布或升级NAS。

| 编号／文件与选择器 | 本轮施工要求 |
| --- | --- |
| A1 `docs/prototypes/ui-material-operations.html` | 独立合成参考，保留原shadcn稿与V2稿。使用既有蓝色主操作和中性边界；展示列表、验收和详情，不安装Vue／React组件，不接业务API |
| A2 `material.js` `filterBar()`／`handleAction()` | 仅申报、领用列表增加与已有状态select同源的快捷筛选，重置第1页、保留已提交查询／日期／条数，走真实服务端过滤。复用离开、忙态、未知态保护，恢复正确焦点；不为库存虚构分类或状态查询 |
| A2 `.mw-filter-submit`／`.mw-filter-details` | 桌面查询、筛选增加可见名称；手机保留44px图标入口及可访问名称。高级条件内提供原重置动作，不改变表单提交和已生效条件语义 |
| A3 `material.js` `stockRows()`；`module-workspace.css`末尾 | 七列和顺序不变。名称作为原详情处理器入口，编码在其下；领用图标紧靠身份区域，按原cap及正余额显示，保留原真实批次范围。桌面36px、手机44px，不占额外一整行；不改变领用申请不扣库合同 |
| A3 `workspace.js` `iconPaths` | 只追加原参考中同源Lucide PackageOpen静态节点，白名单及许可保留，无新运行依赖 |
| A4 `material-acceptance.js` `receiveRows()` | 保留八列、全部原data-wf关联及输入。进度表头改“申报进度”，主显剩余数量与单位，申报／已验／结案分别以完整不拆字的标签显示；不改计算、版本、权限、批量写入或重试 |
| A5 `material.js` `loadPage()`；`app.js` `go()`；定域CSS | 桌面全局副标题显示当前物资位置，离开物资时清除该标记；手机继续使用原业务页签上下文，不增加顶栏高度。不得增加重复账号、第二套导航或可绕过guard的返回。列表标题22px、正文14／标签13／说明12；只在screen及物资范围追加覆盖，表格保留竖线、手机同DOM及打印全文 |
| A5 `material.js` `recordFields()` | 物资、库存、验收事件、领用及修订的单对象字段表使用既有data-ws-skip退出自动列表分页，字段连续显示、必要时滚动；不得把一个对象拆成一字段一页。不改变批次、逐件、流水或任何真实记录列表的分页 |
| A6 测试 | VM验证真实筛选URL、参数保留、焦点、权限和批次范围；真实PG＋Edge验证快捷筛选、只读账号、未知态、三级返回、九档视口、低高度和打印。原完整回归必须重跑，原型及静态检查不替代业务验证 |

版本候选需核实远端未占用后同步package／lock和配套部署引用，不改旧标签或同版包。允许专用PG、隔离运行目录及本地预览，不接日常库。既有参考／研究文件和中间失败证据全部保留。

## 17. Art Design Pro迁移一期（2026-11-01，用户批准开始迁移）

用户在迁移可行性评估后明确“开始迁移”，本期落实第一阶段：真实会话、导航、物资信息库、库存及只读详情。沿用0.14.10业务版本，独立feature/art-ui-migration；不是全站迁移完成或发布授权。

- `frontend/`为受版本控制的新前端，固定源自Gitee的6b6d781a63eb51782841ac9c29c2bb42a23911f2，保留MIT许可；下载的参考克隆不改。仅本目录允许使用上游Vue／Element Plus及独立构建依赖，替代旧卡对该目录“不引入构建”的限制；主package的4个运行依赖、原静态前端、后端接口和数据结构不变。
- 沿用Art的路由／菜单／表格／搜索组件，移除演示业务入口，API仅同源`/api/`。Cookie会话由后端确认，用户信息和权限不持久化到localStorage；真实注销失败不伪装退出。保留首次初始化入口与未知结果检查。
- `.labos-*`覆盖仅作用于新前端；页面22／区块18／正文14／标签13／说明12，字距0，控件桌面36／手机44px。表格自然结束，不以空表体填高；库存七字段和物资身份／数量不隐藏。手机同表DOM重排卡片，字段标签从实际表头集中注入，不维护第二套业务模板。
- 列表使用现有服务端查询和分页，详情返回保留已提交筛选、页码及每页条数；过期异步响应不得覆盖当前页面。物资库存毫单位只做精确展示，不改变金额或库存计算。角色／cap来自真实接口，首期不展示未迁移写按钮。
- `/next/`为独立入口；旧原单hash识别后保持ID／修订转回原UI，不改变历史二维码。新开发服务只监听回环，使用隔离API／测试库；不接日常数据库，不改Docker／打包脚本／NAS。
- 新前端必须真实typecheck／build、API适配回归和隔离PG＋Edge专项，覆盖登录／恢复／注销、无权限、空态、搜索／分页／返回、长文本、详情、桌面／手机／低高度与网络错误。旧项目普通／严格verify保留；未执行的全量、设备与部署范围单列。

## 18. 官方基线与迁移二期（2026-11-02，用户批准开始二开）

- 独立核实官方最新Release及main提交，记录`frontend/upstream.json`，原版克隆与运行参考放在`artifacts/`。仅合并官方侧栏折叠修复，保留一期手机断点和详情导航；不覆盖原版、用户精简副本或已有业务适配。
- `frontend/src/mock`、未注册演示路由及假通知／聊天组件移除；先备份到忽略的缓存。快捷入口与全局组件配置清空，外部Mock菜单API替换为本地真实路由，不新增假账号、统计、待办或会话。通用组件与许可保留，不对业务数据库执行清空。
- `api/workflow-query.ts`与`views/materials/workflow.vue`复用Art搜索／表格／同DOM手机标签。新增申报、整单验收待办、领用记录及只读详情；沿用真实服务端分页／查询、版本和权限。验收查询必须使用`/requests?status=submitted&acceptanceStatus=...`，不能从一页明细反推整单。
- 列表与详情切换保留条件、页码和条数；未知状态／编号不得构造任意API路径。日期过滤仅用于支持该合同的申报／验收；领用不虚构日期过滤。金额按真实cap和后端脱敏显示，不合计不同单位的数量。
- 二期不将只读查询写成写入闭环已完成。申报编辑／提交、批量验收、清单附件、发放／冲正与其他模块继续通过旧系统办理，后续逐项迁移并验收。新原版使用独立回环地址和端口，不改NAS、业务数据库、版本或既有发行脚本。
- 验证包含无Mock基线、适配器、参数边界、真实PG＋Edge的新三路径、手机详情、筛选返回与空态。普通／严格verify、类型与构建均记录，历史整轮结果不挪作二期证据。
- `ArtTable`共享标签注入追踪列配置，并仅在本表根节点监听结构变化，覆盖Element Plus延迟渲染初始列／行。不监听属性、不添加全局观察器。三个真实调用者（列表、库存历史、业务详情）统一处理，不在新页另写一份手机模板；对应真实浏览器断言必须先复现缺失再重验。
- 空库实测发现旧后端自动补示例，本轮仅例外允许server.js增加`LABOS_SEED_DEMO=0`启动条件；默认行为、业务接口与迁移不变，不用该开关删除已有数据。仅对本轮独立、未初始化预览库按精确7条核验后移除自动示例，真实PG覆盖关闭／重启／保留已有记录及默认兼容。

## 19. Art二开独立群晖测试打包（2026-11-13）

用户明确要求打包并自行在群晖测试，替代17／18节本轮“不做打包”的历史边界；不授权自动升级NAS或正式发布。仅在server.js增加`/next`、`/next/`到`next/index.html`的精确映射，保留旧`/`、API、安全边界和hash路由，不引入全局SPA回退。Art布局不因打包重新设计。

产物只复制到忽略的payload/src/public/next，保留上游及依赖许可。独立配置使用唯一测试tag、新项目／目录、3102／8545、固定相对runtime／https和LABOS_SEED_DEMO=0，不携带业务数据、生产.env或预设密码。原发行脚本和标签不改。验证静态入口、真实初始化／登录、五Art页与旧界面、空数据和最终TAR；无Linux引擎时明确不声称Docker导入／容器／NAS／ARM64运行通过。

## 20. Art工作台布局与Windows本地测试版（2026-11-13，用户批准实施）

用户明确“按此方案出一版，并出一版打包为win安装包的版本”，批准`UI_ART_LAYOUT_OPTIMIZATION_PLAN.md`的P0至P2布局进入实现，并新增独立Windows测试安装包。本节替代该方案原“待确认／不改源码或打包”的阶段边界；不授权公开Release、NAS升级或剩余写流程迁移。历史原型和测试包保留。

| 文件／职责 | 本轮施工指令 |
| --- | --- |
| `frontend/src/views/index/index.vue`、侧栏宽度配置、`assets/styles/labos.css` | 桌面72px／手机64px顶栏，单一全局账户菜单收纳版本与退出，旧版入口可达；保留注销失败反馈。导航展开224px／收起68px，1200px以上默认展开、768至1199默认图标且可实际展开、手机抽屉。保留既有inert、Escape和焦点恢复；内容留白24／16／12px |
| `components/core/forms/art-search-bar/index.vue`、两个物资列表调用者 | 复用展开能力，改原生可访问展开按钮；以keyword／status／date／region／warehouse等字段语义配置尺寸，不再nth-child猜位置。桌面默认展开、手机默认收起；关键词及查询常驻，手机状态单行、日期成对；收起不提交、不丢输入；提交前隐藏无效字段可见且可聚焦 |
| `views/materials/list.vue`、`workflow.vue` | 移除结果区重复强标题；计数和刷新独立工具条，已生效条件独立紧凑行，未提交条件不冒充已生效。保留服务端10／20／50分页、条件／页码返回、异步票据及真实错误；库存七列完整、备注／用途摘要具全文入口；仅已知状态有限分色、未知值中性 |
| `components/core/tables/art-table/index.vue`、`labos.css` | 修复Element Plus空表包装层裁切，完整显示约64至80px插图和文字；只为空态提供必要高度，有数据仍自然结束。保留延迟列标签观察器和同表DOM手机卡片，不新增全局观察器或第二套模板；库存手机名称整行、数量单位相邻、厂家备注整行 |
| `views/materials/detail.vue`、`workflow.vue`、`labos.css` | 详情最大1120px，短字段桌面三列／平板两列／手机单列，长说明独立整行；真实身份、厂家批次范围、金额权限、修订、作废原因、全部明细保留。已有流水／单件入口提前，不新增空页签或写按钮 |
| 独立`deploy/windows-art/`、`scripts/package-art-windows.*`及专项测试 | 真实每用户Windows安装器，自带已核验Node与PG和最终Art构建；回环监听、独立AppData数据、禁示例、首次自设管理员，无预设密码。开始／停止快捷入口，卸载保留业务数据；不改原发行脚本或业务版本。安装／启动／初始化／登录／五页／旧入口／停止和重启持久化须隔离实测，无法验证的边界单列 |

交付运行`node scripts/ui-audit.js`及普通／严格verify、前端类型与构建、相关回归和真实PG＋Edge专项。覆盖桌面／平板／手机／320px／低高度、长文本、空态／错误、筛选展开与返回、账户和导航键盘行为；静态检查、原型截图和安装包编译不冒充生产页面或安装运行验收。记录最终源／静态资源／安装器摘要与实际证据。

## 21. Art原生全功能前端与连续作业（2026-11-14，用户授权开发）

用户明确要求“用art重写旧版的前端，包括功能页各功能按钮和入口”。本节接续GreaterWMS评估与连续作业V2的建议，替代17／18／20节对本次“只读、写入仍走旧UI”的范围限制。**不使用iframe、不在Art中加载旧app.js或用旧页面innerHTML冒充原生迁移。**原文件先保留作功能合同与历史回归依据；正式Art入口不再提供“旧版办理”。本次不换后端、不迁库、不改版本／依赖／打印机校准、不自动发布或升级NAS。

| 文件／职责 | 施工指令 |
| --- | --- |
| `frontend/src/router/**`、菜单与`views/index/index.vue` | 统一Art壳与真实权限菜单，覆盖工作台、物资、档案、模板、财务、设备、体系、合同、人员、导出备份、管理、审计和回收站。移除旧版跳转；标题来自当前业务，不固定为物资。单账户栏、224／68px侧栏、手机drawer／inert／Escape／焦点合同不变；不得用mock统计或空路由冒充功能 |
| `views/materials/workflow.vue`、新增`workbench.vue`与`api/material-workbench.ts` | 原生实现申报创建／明细增删／提交／受控修订／作废，验收选行／批量主动作／拒收／结案／冲正／资料版本，领用申请／取消／驳回／实际发放。连续新增清空本行事实，仅沿用本单明确可覆写的区域／仓库；复核必须对应用户实际看到的版本。验收默认不隐式选择，明确全选与单选均保留；本次入库成功取得arrivalId后才管理其资料，不能把后续GET失败当POST失败 |
| 新增`views/materials/request-original.vue`及相关原单路由 | 固定ID／修订读取、原单内容／Excel／打印继续可达，旧二维码进入Art时保持ID和revision，不静默切最新；原件与历史修订不因界面迁移重写 |
| `views/materials/list.vue`、`detail.vue`及新增`tools.vue`／`api/material-tools.ts` | 保留查询、真实分页／返回与库存七字段；补真实物资资料维护、分类／区域／库位／编号设置、期初与补录、调整／冲正、库存位置、单件、扫码、标签及下载入口。沿用原后端精确数量／金额和校验，不自行增加库存预占或WMS物流阶段 |
| 新增`views/records/**`、`api/records.ts` | 用Art／Element Plus重写档案、模板、财务、设备、体系、委托单位合同和人员的原功能页与按钮；可复用现有后端字段定义，不引入新业务。各原分类分区、CRUD／专属动作、附件、关联、历史、导出／打印和权限必须逐项映射；不能只保留通用CRUD便宣称全功能迁移 |
| 新增`views/datahub/**`、`views/management/**`、`views/audit/**`、`views/trash/**`、`views/dashboard/**` | 接真实已有API，重写导出备份恢复、用户角色／权限／配置、审计明细、回收还原／彻底删除和工作台。危险操作保留权限、后果及明确确认，不在浏览器持久化密码／业务正文／身份权限；无版本合同的接口不虚构服务端并发保障 |
| 新增原生共享组件或composable | 仅在多调用方确实需要时提取，复用现有request、ArtTable／搜索和Element Plus，不新增依赖。保存中的全部提交入口同锁；普通新增响应未知时不得解锁另一路POST。已有幂等操作仅允许原正文与键查证／重试；成功后刷新失败须标明已保存，不误导重复写入 |
| `frontend/src/assets/styles/labos.css`及新页面定域样式 | 延续施工卡20的22／18／14／13／12字号、字距0、桌面36／手机44px控件、24／16／12px工作区留白，内容自然结束。表格手机沿用同DOM标签，不复制第二模板；多物资用单据工作面，不用400px小弹窗挤长表单。新页面正常／空／载入／错误／权限与长内容状态齐全 |
| `src/server.js`静态入口、原生集成测试 | 有实际Art静态产物时根入口使用Art；`/next/`、API和同源安全合同保持。没有编译产物的旧源码回归环境不能伪称完整新应用；固定原单入口兼容须经真实浏览器核对。不得读取或清理现有业务库，测试只用独立临时库和运行目录 |

交付按功能迁移矩阵逐项记录“已实现／已验证／仍缺失”，全部入口可达不等于全部动作已验收。运行前端类型／构建、API与状态保护专项、普通／严格verify和显式UI审计；使用隔离PG与真实浏览器覆盖新各模块写入及权限／冲突／未知结果、固定原单、资料版本、扫码打印和多视口，未执行项目单列。原上轮369项和安装包不作为本轮完成证据。需打包时使用新的独立构建ID，不覆盖旧包。
