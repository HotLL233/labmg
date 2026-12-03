# LabOS 物资独立版接入接口

- `GET /api/lab/integration/v1/manifest` 公布固定应用标识 `labos-wz`、接口版本 `1`、角色键和库存接口地址，可匿名读取。
- `GET /api/lab/integration/v1/inventory?afterId=0&limit=50` 使用独立版登录后取得的 `Authorization: Bearer <token>`。凭证须具备 `materials:basic`，也就是独立版启用账号的基础权限。
- 响应沿用 `code`、`msg`、`data`。`data.items` 按物资 `id` 升序返回启用的主档。字段为 `id`、`code`、`name`、`spec`、`unit`、`category`、`trackingMode`、`onHand`。`onHand` 是按物资计量单位汇总的十进制字符串。
- `limit` 范围为 1–200。`data.hasMore` 为真时，用 `data.nextAfterId` 继续读取。请求每页读取该时点的业务数据，使用物资 `id` 更新调用端缓存。

原 LabOS 的物资入口接入使用 `GET /api/lab/materials-entry`。统一登录及跨应用写入属于后续的平台接入工作。

## 经营分析物资费用

从 **0.1.8** 起，`manifest` 通过 `datasets: ["material-expenses"]` 声明支持衡析自动同步。调用 `GET /api/lab/integration/v1/material-expenses?afterId=0&limit=200` 读取完整快照，不传 `month`；衡析保存接入后自动读取，不需要逐月审批。旧版客户端使用的 `materialExpensesPath`、带 `month=YYYY-MM` 请求和 `inventory` 均保持兼容。

从 **0.1.12** 起，`manifest` 同时声明 `material-outbound`。调用 `GET /api/lab/integration/v1/material-outbound?afterId=0&limit=200` 可读取已实际发放的领用／借用出库明细；接口使用同一枚物资费用专用令牌，完整快照金额固定为 `"0"`，数量为物资计量单位字符串。出库记录来自已过账的 `lab_issue_item`，不把待办申请或库存余额当作出库；返回的 `documentNo` 为 `LY-<issue_item_id>`。

调用费用 API 时把专用令牌放在 `X-LabOS-Integration-Token` 请求头，不要放在地址栏、请求日志或 RuoYi 的用户登录 `Authorization` 头里。

1. 部署包含 `071-material-expense-credential.sql` 的版本后，以系统管理员登录 LabOS，打开 **系统管理 → API 接入**，复制接入地址并生成专用令牌。令牌仅在生成成功时展示一次，服务端只保存 SHA-256 摘要。
2. 在衡析 **数据接入** 中填入地址、来源名称和专用令牌，测试连接后选择 **物资费用** 并保存。同一批物资沿用已有业务范围（默认 `公司物资`），避免重复统计。跨机器连接使用衡析可访问的可信 HTTPS 地址，将该源地址加到衡析的 `LAB_ANALYSIS_API_ORIGINS` 后重启衡析；不开放数据库端口。
3. 轮换和撤销立即使旧令牌失效，不需要重启 LabOS。轮换后编辑衡析已有连接、更新令牌，不要重复新建来源；撤销期间衡析保留上次成功数据。忘记录下新令牌时可重新轮换。

在尚未通过页面生成或撤销令牌时，仍兼容 `LABOS_MATERIAL_EXPENSES_TOKEN_SHA256` 部署配置；通过页面管理后以数据库状态为准，撤销不会回退到旧环境变量凭证。部署方式请保存 32 字节以上随机令牌的 UTF-8 SHA-256 十六进制摘要，不保存可直接使用的明文。Docker Compose 从本机 `.env` 读取摘要，Windows 从启动器进程的环境变量继承摘要。

- 首次读取返回 `snapshot`、`items`、`hasMore`、`nextAfterId`、`totalCount` 和整数分字符串 `totalAmountCents`。完整快照返回 `throughMonth`（中国业务时区的当前月）；旧月度快照仍返回 `month`。`items` 中每条包含验收事件 `id`、`businessDate`、`amountCents`、固定状态 `accrued` 和关联申报单编号 `documentNo`。
- 部署端可选设置 `LABOS_MATERIAL_EXPENSES_FIRST_MONTH=YYYY-MM`，声明从哪个月份起数据完整，并排除更早的未验证记录；使用与令牌摘要相同的环境变量部署方式。未设置则返回全部有效验收记录，由衡析推断覆盖起点。只迁移了部分旧历史时，应明确设置真实起点；衡析会保留未覆盖的旧统计。
- `hasMore` 为真时携带 `snapshot` 和 `afterId=nextAfterId`，保持请求模式不变。每页 1–200 条，每份快照最多 100000 条；快照最长保留 10 分钟，同进程最多保留 8 个跨页快照。快照失效返回 `409`，超出上限返回 `422`；不能视为空数据。没有有效费用时正常返回空列表和零金额。
- 按审批通过的合格验收 `event_date` 归月；不猜测缺日期的旧记录。待补价、取消或冲正、期初、拒收和库存现量不纳入；补价取更正后的有效金额，撤销从原验收月移除，不生成负数流水。`accrued` 并不代表已付款。

其他业务系统开发检测应收、独立工作量等接口时，见 [《衡析 API 接入规范》](../../公司运营/衡析API接入规范.md)。
