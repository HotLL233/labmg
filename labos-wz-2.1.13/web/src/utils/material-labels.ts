export const labelKey = "labos.material-label.v1";
export const labelFields = [
  ["name", "物资名称"],
  ["spec", "规格"],
  ["unit", "单位"],
  ["code", "单件编号"],
  ["qr", "二维码"],
  ["catalogCode", "物资编码"],
  ["regionName", "区域"],
  ["warehouse", "仓库"],
  ["location", "存放位置"],
  ["batch", "批号"],
  ["expiryDate", "有效期"],
  ["arrivalDate", "到货日期"],
] as const;
export interface LabelElement {
  field: string;
  x: number;
  y: number;
  w: number;
  h: number;
  font: number;
  show: boolean;
}
export interface LabelTemplate {
  schema: number;
  width: number;
  height: number;
  rotation: number;
  offsetX: number;
  offsetY: number;
  elements: LabelElement[];
}
export const defaultLabel: LabelTemplate = {
  schema: 1,
  width: 60,
  height: 40,
  rotation: 0,
  offsetX: 0,
  offsetY: 0,
  elements: [
    { field: "name", x: 2, y: 1, w: 37, h: 5, font: 11, show: true },
    { field: "spec", x: 2, y: 7, w: 37, h: 5, font: 9, show: true },
    { field: "unit", x: 2, y: 13, w: 37, h: 4, font: 8, show: true },
    { field: "code", x: 2, y: 20, w: 56, h: 4, font: 8, show: true },
    { field: "qr", x: 41, y: 1, w: 17, h: 17, font: 8, show: true },
    { field: "catalogCode", x: 2, y: 20, w: 56, h: 4, font: 8, show: false },
    { field: "regionName", x: 2, y: 31, w: 24, h: 4, font: 8, show: false },
    { field: "warehouse", x: 27, y: 31, w: 29, h: 4, font: 8, show: false },
    { field: "location", x: 2, y: 26, w: 56, h: 5, font: 9, show: true },
    { field: "batch", x: 2, y: 34, w: 28, h: 4, font: 8, show: false },
    { field: "expiryDate", x: 30, y: 34, w: 28, h: 4, font: 8, show: false },
    { field: "arrivalDate", x: 2, y: 31, w: 56, h: 4, font: 8, show: true },
  ],
};
export function validateLabel(
  input: unknown,
  calibrated = true,
): LabelTemplate {
  const value = input as LabelTemplate;
  const number = (
    v: unknown,
    min: number,
    max: number,
    name: string,
  ): number => {
    if (typeof v !== "number" || !Number.isFinite(v) || v < min || v > max)
      throw Error(name + "超出允许范围。");
    return v;
  };
  if (!value || value.schema !== 1 || !Array.isArray(value.elements))
    throw Error("不是有效的标签模板。");
  if (value.elements.filter((e) => e?.field === "barcode").length > 1)
    throw Error("标签元素重复或未知。");
  const elements = value.elements.filter((e) => e?.field !== "barcode");
  if (!elements.some((e) => e?.field === "arrivalDate"))
    elements.push({ ...defaultLabel.elements.find((e) => e.field === "arrivalDate")!, show: false });
  if (!elements.some((e) => e?.field === "unit"))
    elements.push({
      ...defaultLabel.elements.find((e) => e.field === "unit")!,
      show: false,
    });
  if (elements.length !== labelFields.length) throw Error("标签元素不完整。");
  const rotation = value.rotation ?? 0;
  if (rotation !== 0 && rotation !== 90) throw Error("内容方向只支持0或90度。");
  const result: LabelTemplate = {
    schema: 1,
    width: number(value.width, 15, 200, "纸宽"),
    height: number(value.height, 15, 200, "纸长"),
    rotation,
    offsetX: number(value.offsetX, -10, 10, "水平偏移"),
    offsetY: number(value.offsetY, -10, 10, "垂直偏移"),
    elements: [],
  };
  const seen = new Set<string>();
  result.elements = elements.map((item) => {
    if (
      !item ||
      !labelFields.some(([field]) => field === item.field) ||
      seen.has(item.field) ||
      typeof item.show !== "boolean"
    )
      throw Error("标签元素重复或未知。");
    seen.add(item.field);
    const e = {
      field: item.field,
      show: item.show,
      x: number(item.x, 0, 200, "X"),
      y: number(item.y, 0, 200, "Y"),
      w: number(item.w, 1, 200, "宽"),
      h: number(item.h, 1, 200, "高"),
      font: number(item.font, 5, 48, "字号"),
    };
    if (calibrated && e.show && e.field === "qr" && Math.min(e.w, e.h) < 12)
      throw Error("二维码宽高至少12 mm，请调整后试打回扫。");
    const dx = calibrated ? result.offsetX : 0,
      dy = calibrated ? result.offsetY : 0;
    const [x, y, w, h] =
      rotation === 90
        ? [result.width - e.y - e.h + dx, e.x + dy, e.h, e.w]
        : [e.x + dx, e.y + dy, e.w, e.h];
    if (
      e.show &&
      (x < -0.001 ||
        y < -0.001 ||
        x + w > result.width + 0.001 ||
        y + h > result.height + 0.001)
    )
      throw Error(
        (labelFields.find(([f]) => f === e.field)?.[1] || "") +
          "超出标签边界（含校准偏移）。",
      );
    return e;
  });
  return result;
}
export function resizeLabel(
  template: LabelTemplate,
  width: number,
  height: number,
  rotation = template.rotation,
) {
  const [oldWidth, oldHeight] =
    template.rotation === 90
      ? [template.height, template.width]
      : [template.width, template.height];
  const [contentWidth, contentHeight] =
    rotation === 90 ? [height, width] : [width, height];
  const sx = contentWidth / oldWidth,
    sy = contentHeight / oldHeight;
  const elements = template.elements.map((e) => ({
    ...e,
    x: e.x * sx,
    y: e.y * sy,
    w: e.w * sx,
    h: e.h * sy,
    font: Math.max(5, Math.min(48, e.font * Math.min(sx, sy))),
  }));
  const qr = elements.find((e) => e.field === "qr")!,
    original = template.elements.find((e) => e.field === "qr")!;
  if (qr.show) {
    const below = elements.filter(
      (e, index) =>
        e.show &&
        e.field !== "qr" &&
        template.elements[index].y >= original.y + original.h,
    );
    const first = Math.min(...below.map((e) => e.y)),
      span = below.length
        ? Math.max(...below.map((e) => e.y + e.h)) - first
        : 0;
    qr.w = qr.h = Math.min(
      original.w,
      original.h,
      contentWidth - 2,
      contentHeight - qr.y - 1 - (below.length ? span + 1 : 0),
    );
    if (qr.w < 12)
      throw Error(
        "纸张无法容纳至少12 mm二维码与基础信息，请增大纸张或调整布局。",
      );
    qr.x = Math.min(qr.x, contentWidth - qr.w - 1);
    if (below.length) {
      const shift = Math.max(0, qr.y + qr.h + 1 - first);
      below.forEach((e) => {
        e.y += shift;
      });
    }
    for (const e of elements)
      if (
        e.field !== "qr" &&
        e.show &&
        e.x < qr.x &&
        e.x + e.w > qr.x &&
        e.y < qr.y + qr.h &&
        e.y + e.h > qr.y
      )
        e.w = Math.max(1, qr.x - e.x - 1);
  }
  return validateLabel({
    ...template,
    width,
    height,
    rotation,
    offsetX: 0,
    offsetY: 0,
    elements,
  });
}
export function moveLabel(
  template: LabelTemplate,
  field: string,
  dx: number,
  dy: number,
) {
  if (!Number.isFinite(dx) || !Number.isFinite(dy))
    throw Error("移动距离必须是有限数值。");
  const value = validateLabel(template),
    element = value.elements.find((e) => e.field === field);
  if (!element?.show) throw Error("请选择显示中的元素。");
  const rotated = value.rotation === 90;
  const minX = Math.max(0, rotated ? -value.offsetY : -value.offsetX),
    maxX = Math.min(
      200,
      (rotated ? value.height - value.offsetY : value.width - value.offsetX) -
        element.w,
    );
  const minY = Math.max(0, rotated ? value.offsetX : -value.offsetY),
    maxY = Math.min(
      200,
      (rotated ? value.width + value.offsetX : value.height - value.offsetY) -
        element.h,
    );
  element.x = Math.max(
    minX,
    Math.min(maxX, element.x + Math.round((rotated ? dy : dx) * 10) / 10),
  );
  element.y = Math.max(
    minY,
    Math.min(maxY, element.y + Math.round((rotated ? -dx : dy) * 10) / 10),
  );
  return validateLabel(value);
}
export function labelRows(rows: Record<string, any>[]) {
  if (!Array.isArray(rows) || !rows.length || rows.length > 1000)
    throw Error("请选择1至1000件实物。");
  const codes = new Set<string>();
  for (const row of rows) {
    if (
      !row ||
      typeof row.code !== "string" ||
      !row.code.trim() ||
      codes.has(row.code)
    )
      throw Error("编码缺失或重复，请刷新。");
    codes.add(row.code);
  }
  return rows;
}
