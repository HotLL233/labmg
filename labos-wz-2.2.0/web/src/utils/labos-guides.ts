export type GuidePlacement = 'top' | 'bottom' | 'left' | 'right'

export interface GuideTargetSpec {
  selector: string
  /** Substring match against trimmed textContent. */
  text?: string
  /** Exact match against trimmed textContent (checked before `text`). */
  exactText?: string
  /**
   * Match an `.el-form-item` (within `selector` scope) whose `.el-form-item__label`
   * contains this text, spotlighting the actual input/select/switch inside it when found.
   */
  formItemLabel?: string
  /** Optional fallback selector if primary element isn't rendered (e.g. empty table / permissions). */
  fallbackSelector?: string
  fallbackText?: string
  fallbackExactText?: string
  /** Preferred placement when fallback container is used (defaults to 'bottom'). */
  fallbackPlacement?: GuidePlacement
}

export interface GuideStep {
  title: string
  description: string
  /** Optional route to navigate to before highlighting this step. Omit on menu-entry steps so users see where to click first. */
  route?: string
  /** Auto-expand the left sidebar and `物资管理` group before locating `#app-sidebar` entries. */
  ensureSidebar?: boolean
  /**
   * Optional safe read-only button or tab to auto-click so the user enters the
   * sub-dialog / sub-tab / expanded panel before spotlighting `target`.
   */
  openTarget?: GuideTargetSpec | GuideTargetSpec[]
  /** Close any dialog previously opened by the guide before running this step. */
  closeDialogBefore?: boolean
  /** Pinpoint button / menu item / input / select / switch / tab to spotlight. */
  target?: GuideTargetSpec
  /** Optional hint shown below the description. */
  tip?: string
  placement?: GuidePlacement
  /** Wait up to this many ms for async route/data elements (default 2200ms). */
  waitMs?: number
  /** Require at least one of these permission keys (or admin/*). */
  anyPermissions?: string[]
  /** If true, hide this step for inventory-viewer-only users. */
  hideForViewer?: boolean
  /** If true, only show for admin or backup-capable accounts. */
  adminOrBackup?: boolean
}

export interface GuideScenario {
  id: string
  title: string
  badge: string
  summary: string
  matchPaths: string[]
  steps: GuideStep[]
}

const sidebarItem = (label: string): GuideTargetSpec => ({
  selector: '#app-sidebar .el-menu-item',
  exactText: label,
  fallbackSelector: '#app-sidebar',
  fallbackPlacement: 'right'
})

export const GUIDE_SCENARIOS: GuideScenario[] = [
  {
    id: 'print-unit-labels',
    title: '打印「一件一码」标签',
    badge: '常用',
    summary: '从左侧菜单找到入口，逐级进入「物资档案 → 单件 → 打印弹窗 → 标签模板」每处操作点。',
    matchPaths: ['/materials/tools'],
    steps: [
      {
        title: '第一步：找到「物资维护」入口',
        description: '从左侧导航「物资管理」下点击「物资维护」。所有单件码、批次标签和标签模板都在这里管理。',
        ensureSidebar: true,
        target: sidebarItem('物资维护'),
        placement: 'right',
        hideForViewer: true
      },
      {
        title: '找到一级页签「物资档案」',
        description: '进入「物资维护」后，顶部共有 4 个功能分组；打印单件标签在第一个分组「物资档案」里。',
        route: '/materials/tools?mode=catalog',
        target: {
          selector: '.native-tools-nav-row .el-tabs__item',
          exactText: '物资档案',
          fallbackSelector: '.native-tools-nav-row',
          fallbackPlacement: 'bottom'
        },
        placement: 'bottom',
        hideForViewer: true
      },
      {
        title: '点击二级页签「单件」',
        description: '点「单件」就能看到所有一件一码的试剂单瓶（如 LAB-20261224-01）。',
        route: '/materials/tools?mode=units',
        target: {
          selector: '.native-tools-subtabs .el-tabs__item',
          exactText: '单件',
          fallbackSelector: '.native-tools-subtabs',
          fallbackPlacement: 'bottom'
        },
        tip: '也可以从「批次维护」行内点「⋯ → 单件」，只看某一个批次。',
        placement: 'bottom',
        hideForViewer: true
      },
      {
        title: '筛选目标瓶子',
        description: '输入品名、批号或单件码，或选好「状态」（在库 / 已出库）后点击「查询」。',
        route: '/materials/tools?mode=units',
        target: {
          selector: '.native-tools-query button',
          exactText: '查询',
          fallbackSelector: '.native-tools-query',
          fallbackPlacement: 'bottom'
        },
        placement: 'bottom',
        hideForViewer: true
      },
      {
        title: '找到单瓶「标签」入口',
        description: '点行内「标签」打印系统内扫码标签；如需用手机相机直扫领用/归还，点同行「⋯ → 手机扫码标签」。多瓶打印可先勾选再点上方「选中标签」。',
        route: '/materials/tools?mode=units',
        target: {
          selector: '.labos-table tbody .labos-row-actions button',
          exactText: '标签',
          fallbackSelector: '.labos-table',
          fallbackPlacement: 'top'
        },
        placement: 'left',
        hideForViewer: true
      },
      {
        title: '弹窗内：设置「每条份数」',
        description: '已打开「标签与打印」弹窗。在底部填写每条要打几份，左侧还能调整起止范围。',
        route: '/materials/tools?mode=units',
        openTarget: {
          selector: '.labos-table tbody .labos-row-actions button',
          exactText: '标签'
        },
        target: {
          selector: '.el-dialog .native-label-print-controls label',
          text: '每条份数',
          fallbackSelector: '.el-dialog .native-label-print-controls',
          fallbackPlacement: 'top'
        },
        placement: 'top',
        hideForViewer: true
      },
      {
        title: '弹窗内：先点「试打首张」',
        description: '更换纸张或打印机时，建议先点「试打首张」校对二维码和文字位置。',
        route: '/materials/tools?mode=units',
        openTarget: {
          selector: '.labos-table tbody .labos-row-actions button',
          exactText: '标签'
        },
        target: {
          selector: '.el-dialog .native-label-print-controls button',
          exactText: '试打首张',
          fallbackSelector: '.el-dialog .native-label-print-controls',
          fallbackPlacement: 'top'
        },
        placement: 'top',
        hideForViewer: true
      },
      {
        title: '弹窗内：点击「打印 / PDF」',
        description: '确认无误后点这里正式打印或存为 PDF（若被拦截，请允许浏览器弹出打印窗口）。',
        route: '/materials/tools?mode=units',
        openTarget: {
          selector: '.labos-table tbody .labos-row-actions button',
          exactText: '标签'
        },
        target: {
          selector: '.el-dialog .native-label-print-controls button',
          exactText: '打印 / PDF',
          fallbackSelector: '.el-dialog .native-label-print-controls',
          fallbackPlacement: 'top'
        },
        placement: 'top',
        hideForViewer: true
      },
      {
        title: '弹窗内：临时调整「纸张规格」',
        description: '已展开「调整标签设置」。可切换 60×40 mm、38.5×30.5 mm 或自定义宽高与偏移量。',
        route: '/materials/tools?mode=units',
        openTarget: [
          {
            selector: '.labos-table tbody .labos-row-actions button',
            exactText: '标签'
          },
          {
            selector: '.el-dialog button',
            exactText: '调整标签设置'
          }
        ],
        target: {
          selector: '.el-dialog',
          formItemLabel: '纸张规格',
          fallbackSelector: '.el-dialog .native-label-paper',
          fallbackPlacement: 'bottom'
        },
        placement: 'bottom',
        hideForViewer: true
      },
      {
        title: '找全局模板入口：「工具与历史」',
        description: '若想永久修改默认标签尺寸与版式，点顶部一级页签「工具与历史」。',
        route: '/materials/tools?mode=units',
        closeDialogBefore: true,
        target: {
          selector: '.native-tools-nav-row .el-tabs__item',
          exactText: '工具与历史',
          fallbackSelector: '.native-tools-nav-row',
          fallbackPlacement: 'bottom'
        },
        placement: 'bottom',
        hideForViewer: true
      },
      {
        title: '点击二级页签「标签模板」',
        description: '在「工具与历史」下选择「标签模板」，即可进入全局排版画布。',
        route: '/materials/tools?mode=labels',
        target: {
          selector: '.native-tools-subtabs .el-tabs__item',
          exactText: '标签模板',
          fallbackSelector: '.native-tools-subtabs',
          fallbackPlacement: 'bottom'
        },
        placement: 'bottom',
        hideForViewer: true
      },
      {
        title: '拖拽版式后点「保存模板」',
        description: '在下方画布拖动二维码和文字位置后，点击「保存模板」长期生效（也支持导出 / 导入 JSON）。',
        route: '/materials/tools?mode=labels',
        target: {
          selector: '.native-label-actions button',
          exactText: '保存模板',
          fallbackSelector: '.native-label-workarea',
          fallbackPlacement: 'bottom'
        },
        placement: 'bottom',
        hideForViewer: true
      }
    ]
  },
  {
    id: 'scan-borrow-return',
    title: '扫码领用与归还',
    badge: '日常',
    summary: '先认识右上角扫码与左侧菜单入口，再走完扫码查询、领用工作台、归还视图与台账汇总。',
    matchPaths: ['/materials/issues', '/materials/inventory-reagent', '/materials/guest-borrows'],
    steps: [
      {
        title: '快捷入口：右上角「扫码」',
        description: '无论你在哪个页面，都可以直接点右上角「扫码」调用摄像头，或用扫码枪扫入试剂单件码。',
        target: { selector: '.labos-header-scan' },
        tip: '扫码只做识别查询，不会自动扣减库存。',
        placement: 'bottom',
        anyPermissions: ['materials.basic']
      },
      {
        title: '扫码页面入口：「物资维护 → 工具与历史」',
        description: '如果要手动输入条码查询，先在左侧点「物资维护」，再点顶部「工具与历史 → 扫码」。',
        ensureSidebar: true,
        target: sidebarItem('物资维护'),
        placement: 'right',
        hideForViewer: true
      },
      {
        title: '在「扫码」页输入编码并查询',
        description: '已来到「工具与历史 → 扫码」页。扫入或填入单件码（如 LAB-20261224-01）后点「查询」，即可查看规格、位置和状态。',
        route: '/materials/tools?mode=scan',
        target: {
          selector: '.native-tools-query button',
          exactText: '查询',
          fallbackSelector: '.native-tools-query',
          fallbackPlacement: 'bottom'
        },
        placement: 'bottom',
        hideForViewer: true
      },
      {
        title: '找菜单入口：「领用记录」',
        description: '所有领用申请、发放审批和归还办理都在左侧「领用记录」里完成。',
        ensureSidebar: true,
        target: sidebarItem('领用记录'),
        placement: 'right',
        hideForViewer: true
      },
      {
        title: '找到「申请领用」按钮',
        description: '在「领用记录」顶部点「申请领用」即可进入新建领用工作台。',
        route: '/materials/issues',
        target: {
          selector: '.labos-list-actions button',
          exactText: '申请领用',
          fallbackSelector: '.labos-list-toolbar',
          fallbackPlacement: 'bottom'
        },
        placement: 'bottom',
        hideForViewer: true
      },
      {
        title: '下级页面：申请领用工作台',
        description: '在此选择库存批次、填写领用数量和用途，提交后由管理员发放。',
        route: '/materials/issues/new/workbench',
        target: {
          selector: '.workbench-form, .workbench-section',
          fallbackSelector: '.labos-workspace',
          fallbackPlacement: 'bottom'
        },
        placement: 'bottom',
        hideForViewer: true
      },
      {
        title: '找到「归还」入口按钮',
        description: '回到「领用记录」后点「归还」筛选可退原单（有发放权限时旁边还有「无账号领用申请」入口）。',
        route: '/materials/issues',
        target: {
          selector: '.labos-list-actions button',
          exactText: '归还',
          fallbackSelector: '.labos-list-toolbar',
          fallbackPlacement: 'bottom'
        },
        placement: 'bottom',
        hideForViewer: true
      },
      {
        title: '下级视图：点击「扫码归还」',
        description: '已进入归还筛选视图。点击「扫码归还」或行内「归还」，可办理未拆封整瓶退库或已开封余量登记。',
        route: '/materials/issues?usage=returnable',
        target: {
          selector: '.labos-list-actions button',
          exactText: '扫码归还',
          fallbackSelector: '.labos-list-toolbar',
          fallbackPlacement: 'bottom'
        },
        placement: 'bottom',
        hideForViewer: true
      },
      {
        title: '找库存总览入口：「试剂耗材台账」',
        description: '随时从左侧点击「试剂耗材台账」，查看顶部实时汇总的全库种类、在库总瓶数与预警。',
        ensureSidebar: true,
        target: sidebarItem('试剂耗材台账'),
        placement: 'right'
      }
    ]
  },
  {
    id: 'request-accept-recommend',
    title: '申报、验收与智能推荐存放',
    badge: '流程',
    summary: '从菜单入口出发，依次走完新建申报、区域推荐层位、验收、建柜弹窗及规则/AI 设置。',
    matchPaths: ['/materials/requests', '/materials/acceptance'],
    steps: [
      {
        title: '第一步：找到「物资申报」入口',
        description: '从左侧导航「物资管理」下点击「物资申报」。',
        ensureSidebar: true,
        target: sidebarItem('物资申报'),
        placement: 'right',
        hideForViewer: true
      },
      {
        title: '点击「新建申报单」',
        description: '在申报列表右上角点击这里，进入新建申报工作台。',
        route: '/materials/requests',
        target: {
          selector: '.labos-list-actions button',
          exactText: '新建申报单',
          fallbackSelector: '.labos-list-toolbar',
          fallbackPlacement: 'bottom'
        },
        placement: 'bottom',
        hideForViewer: true
      },
      {
        title: '工作台：填写「申报主题」',
        description: '已进入「新建物资申报」工作台。先填本次主题（例如“12月流动相补货”）。',
        route: '/materials/requests/new/workbench',
        target: {
          selector: '.workbench-create',
          formItemLabel: '申报主题',
          fallbackSelector: '.labos-workspace',
          fallbackPlacement: 'bottom'
        },
        placement: 'bottom',
        hideForViewer: true
      },
      {
        title: '工作台：选择「本次申报范围」',
        description: '选择试剂耗材、实验室耗材或办公劳保，下方搜索已有物资会自动按范围过滤。',
        route: '/materials/requests/new/workbench',
        target: {
          selector: '.workbench-create',
          formItemLabel: '本次申报范围',
          fallbackSelector: '.labos-workspace',
          fallbackPlacement: 'bottom'
        },
        placement: 'bottom',
        hideForViewer: true
      },
      {
        title: '工作台：查询已有物资',
        description: '已为你展开一条示例行（不会自动保存）。先在这里搜索选中已有物资，也可在下方直接手填新物资。',
        route: '/materials/requests/new/workbench',
        openTarget: {
          selector: '.workbench-section-heading button',
          exactText: '添加物资'
        },
        target: {
          selector: '.workbench-new-line',
          formItemLabel: '先查询已有物资',
          fallbackSelector: '.workbench-new-line',
          fallbackPlacement: 'bottom'
        },
        placement: 'bottom',
        hideForViewer: true
      },
      {
        title: '工作台：选「归属区域」触发推荐',
        description: '选好气液相、理化或 icp 后，系统优先匹配该区域对应的房间与试剂柜，在下方实时预览「建议存放层位」。',
        route: '/materials/requests/new/workbench',
        openTarget: {
          selector: '.workbench-section-heading button',
          exactText: '添加物资'
        },
        target: {
          selector: '.workbench-new-line',
          formItemLabel: '归属区域',
          fallbackSelector: '.workbench-new-line',
          fallbackPlacement: 'bottom'
        },
        tip: '该区域暂无合规专柜时，会自动跨区域推荐并给出提醒。',
        placement: 'bottom',
        hideForViewer: true
      },
      {
        title: '工作台：点击「保存协作草稿」',
        description: '填好后点这里保存草稿；有提交权限时也可直接点右侧「送主任审核」。',
        route: '/materials/requests/new/workbench',
        target: {
          selector: '.workbench-actions button',
          text: '协作草稿',
          fallbackSelector: '.workbench-actions',
          fallbackPlacement: 'top'
        },
        placement: 'top',
        hideForViewer: true
      },
      {
        title: '找验收入口：「到货验收」',
        description: '申报审批通过、物资到货后，在左侧菜单点击「到货验收」核对数量、批号与推荐层位，验收后可首次打标。',
        ensureSidebar: true,
        target: sidebarItem('到货验收'),
        placement: 'right',
        anyPermissions: ['materials.receive', 'materials.receipt.review', 'materials.receipt.close', 'materials.receipt.withdraw', 'materials.receipt.reverse'],
        hideForViewer: true
      },
      {
        title: '找柜位配置入口：「物资维护 → 基础设置」',
        description: '要新增房间、试剂柜或修改推荐规则，先从左侧进入「物资维护」，再点顶部一级页签「基础设置」。',
        route: '/materials/tools?mode=catalog',
        target: {
          selector: '.native-tools-nav-row .el-tabs__item',
          exactText: '基础设置',
          fallbackSelector: '.native-tools-nav-row',
          fallbackPlacement: 'bottom'
        },
        placement: 'bottom',
        hideForViewer: true
      },
      {
        title: '点击二级页签「存放库位」',
        description: '在「基础设置」下选择「存放库位」，右侧会出现建柜与规则设置按钮。',
        route: '/materials/tools?mode=places',
        target: {
          selector: '.native-tools-subtabs .el-tabs__item',
          exactText: '存放库位',
          fallbackSelector: '.native-tools-subtabs',
          fallbackPlacement: 'bottom'
        },
        placement: 'bottom',
        hideForViewer: true
      },
      {
        title: '找到「按柜型新建柜」按钮',
        description: '点击这里可以按自定义柜型模板一键创建带层位规则的试剂柜。',
        route: '/materials/tools?mode=places',
        target: {
          selector: '.native-tools-actions button',
          exactText: '按柜型新建柜',
          fallbackSelector: '.labos-list-toolbar',
          fallbackPlacement: 'bottom'
        },
        placement: 'bottom',
        hideForViewer: true
      },
      {
        title: '建柜弹窗：选「自定义柜型」并创建',
        description: '已打开建柜弹窗。选好所在房间、填写柜名并选中「自定义柜型」后，点击右下角「创建试剂柜」即可生成层位。',
        route: '/materials/tools?mode=places',
        openTarget: {
          selector: '.native-tools-actions button',
          exactText: '按柜型新建柜'
        },
        target: {
          selector: '.el-dialog',
          formItemLabel: '自定义柜型',
          fallbackSelector: '.el-dialog .el-dialog__body',
          fallbackPlacement: 'bottom'
        },
        placement: 'bottom',
        hideForViewer: true
      },
      {
        title: '找到「柜型与规则设置」按钮',
        description: '关闭建柜弹窗后，点旁边的「柜型与规则设置」管理模板、混放规则、字典和 AI 模型。',
        route: '/materials/tools?mode=places',
        closeDialogBefore: true,
        target: {
          selector: '.native-tools-actions button',
          exactText: '柜型与规则设置',
          fallbackSelector: '.labos-list-toolbar',
          fallbackPlacement: 'bottom'
        },
        placement: 'bottom',
        hideForViewer: true
      },
      {
        title: '规则弹窗：混放冲突「添加/更新」',
        description: '已打开规则弹窗并切到「混放冲突规则」页签。选好标签 A/B、级别和原因后点「添加/更新」；上方还可切换「自定义柜型」和「化学属性字典」。',
        route: '/materials/tools?mode=places',
        openTarget: [
          {
            selector: '.native-tools-actions button',
            exactText: '柜型与规则设置'
          },
          {
            selector: '.el-dialog .el-tabs__item',
            exactText: '混放冲突规则'
          }
        ],
        target: {
          selector: '.el-dialog button',
          exactText: '添加/更新',
          fallbackSelector: '.el-dialog .el-tabs__header',
          fallbackPlacement: 'bottom'
        },
        placement: 'bottom',
        hideForViewer: true
      },
      {
        title: '规则弹窗：配置「主模型接口地址」',
        description: '已切到「AI 辅助模型」页签。开启顶部开关后填写局域网（Ollama/vLLM）或外网 OpenAI 兼容地址，用于补查字典外新试剂。',
        route: '/materials/tools?mode=places',
        openTarget: [
          {
            selector: '.native-tools-actions button',
            exactText: '柜型与规则设置'
          },
          {
            selector: '.el-dialog .el-tabs__item',
            exactText: 'AI 辅助模型'
          }
        ],
        target: {
          selector: '.el-dialog',
          formItemLabel: '主模型接口地址',
          fallbackSelector: '.el-dialog .el-dialog__body',
          fallbackPlacement: 'bottom'
        },
        placement: 'bottom',
        adminOrBackup: true,
        hideForViewer: true
      }
    ]
  },
  {
    id: 'photos-and-backup',
    title: '物资照片与自动备份',
    badge: '运维',
    summary: '从左侧菜单出发，依次查看台账明细参考图、档案上传照片、全量备份与网盘策略配置。',
    matchPaths: ['/datahub', '/materials/inventory-reagent'],
    steps: [
      {
        title: '第一步：找到「试剂耗材台账」入口',
        description: '在左侧导航「物资管理」下点击「试剂耗材台账」，即可查看按品名规格汇总的库存。',
        ensureSidebar: true,
        target: sidebarItem('试剂耗材台账'),
        placement: 'right'
      },
      {
        title: '点击首行「X 条明细」',
        description: '点这里展开该品名规格下不同厂家、批号和位置的独立库存与实物照片。',
        route: '/materials/inventory-reagent',
        target: {
          selector: '.labos-table tbody button',
          text: '条明细',
          fallbackSelector: '.labos-table',
          fallbackPlacement: 'top'
        },
        placement: 'left'
      },
      {
        title: '明细弹窗：「同品名规格参考图」',
        description: '顶部集中展示同品名规格参考图；某批次若未单独传图，下方列表也会自动提示同类参考图。',
        route: '/materials/inventory-reagent',
        openTarget: {
          selector: '.labos-table tbody button',
          text: '条明细'
        },
        target: {
          selector: '.el-dialog .mat-img-panel',
          fallbackSelector: '.el-dialog .wz-batch-table',
          fallbackPlacement: 'bottom'
        },
        placement: 'bottom'
      },
      {
        title: '明细弹窗：逐条批次操作',
        description: '这里列出各厂家/批号/位置和在库瓶数，每条可直接领用、编辑、调位置、补金额或看履历。',
        route: '/materials/inventory-reagent',
        openTarget: {
          selector: '.labos-table tbody button',
          text: '条明细'
        },
        target: {
          selector: '.el-dialog .wz-batch-table',
          fallbackSelector: '.el-dialog .el-dialog__body',
          fallbackPlacement: 'top'
        },
        placement: 'top'
      },
      {
        title: '找照片维护入口：「物资维护」',
        description: '要上传或更换物资照片，先在左侧导航点击「物资维护」（默认停在「物资档案 → 物资维护」）。',
        ensureSidebar: true,
        closeDialogBefore: true,
        target: sidebarItem('物资维护'),
        placement: 'right',
        hideForViewer: true
      },
      {
        title: '档案弹窗：上传或现场拍照',
        description: '已点开首条物资「编辑」。在这里选择「同品名规格通用」或「指定厂家专属」，再点「选择照片」或「现场拍照」保存到部署主机。',
        route: '/materials/tools?mode=catalog',
        openTarget: {
          selector: '.labos-table tbody .labos-row-actions button',
          exactText: '编辑'
        },
        target: {
          selector: '.el-dialog .mat-img-upload-bar',
          fallbackSelector: '.el-dialog .mat-img-panel',
          fallbackPlacement: 'top'
        },
        placement: 'top',
        hideForViewer: true
      },
      {
        title: '档案弹窗：点击「保存」',
        description: '修改 CAS 号、纯度、储存条件或备注后点这里保存（照片上传后立即生效）。',
        route: '/materials/tools?mode=catalog',
        openTarget: {
          selector: '.labos-table tbody .labos-row-actions button',
          exactText: '编辑'
        },
        target: {
          selector: '.el-dialog button',
          exactText: '保存',
          fallbackSelector: '.el-dialog .native-tools-footer',
          fallbackPlacement: 'top'
        },
        placement: 'top',
        hideForViewer: true
      },
      {
        title: '找备份入口：「导出与备份」',
        description: '在左侧主导航中点击「导出与备份」，进入全量 / 增量备份与网盘管理页。',
        ensureSidebar: true,
        closeDialogBefore: true,
        target: sidebarItem('导出与备份'),
        placement: 'right',
        adminOrBackup: true
      },
      {
        title: '点击「立即全量备份」',
        description: '这里展示主机磁盘剩余空间与照片目录大小；点「立即全量备份」同时打包数据库与全部照片（也支持增量备份）。',
        route: '/datahub',
        target: {
          selector: '.datahub-workspace button',
          exactText: '立即全量备份',
          fallbackSelector: '.bk-stat-grid',
          fallbackPlacement: 'bottom'
        },
        placement: 'bottom',
        adminOrBackup: true
      },
      {
        title: '找到「自动备份与网盘」页签',
        description: '点击该页签，即可设置自动备份频率、保留份数和网盘推送目标。',
        route: '/datahub',
        target: {
          selector: '.datahub-workspace .el-tabs__item',
          exactText: '自动备份与网盘',
          fallbackSelector: '.datahub-workspace .el-tabs__header',
          fallbackPlacement: 'bottom'
        },
        placement: 'bottom',
        adminOrBackup: true
      },
      {
        title: '自动备份：开启并保存策略',
        description: '打开顶部「启用自动定时备份」开关、填好全量/增量频率与保留个数后，点「保存自动备份策略」。',
        route: '/datahub',
        openTarget: {
          selector: '.datahub-workspace .el-tabs__item',
          exactText: '自动备份与网盘'
        },
        target: {
          selector: '.datahub-workspace button',
          exactText: '保存自动备份策略',
          fallbackSelector: '.bk-cfg-form',
          fallbackPlacement: 'top'
        },
        placement: 'top',
        adminOrBackup: true
      },
      {
        title: '网盘弹窗：选择「目标类型」',
        description: '已打开「新增备份目标」弹窗。可选 WebDAV 网盘（坚果云 / 群晖 NAS / Alist）或本地同步盘目录，填好参数后点「保存」。',
        route: '/datahub',
        openTarget: {
          selector: '.datahub-workspace button',
          exactText: '新增目标'
        },
        target: {
          selector: '.el-dialog',
          formItemLabel: '目标类型',
          fallbackSelector: '.el-dialog .el-dialog__body',
          fallbackPlacement: 'bottom'
        },
        placement: 'bottom',
        adminOrBackup: true
      }
    ]
  }
]
