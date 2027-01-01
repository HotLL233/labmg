<template>
  <section class="native-labels" :class="{ 'native-labels-compact': compact && !advanced }">
    <div v-if="compact"><ElButton text type="primary" @click="advanced=!advanced">{{ advanced ? '收起标签设置' : '调整标签设置' }}</ElButton></div>
    <div v-if="advanced" class="labos-list-toolbar">
      <div class="native-label-actions">
        <ElButton :icon="Check" @click="save">保存模板</ElButton>
        <ElButton :icon="Download" @click="exportTemplate">导出JSON</ElButton>
        <label
          >导入JSON<input
            type="file"
            accept=".json,application/json"
            @change="importTemplate"
        /></label>
        <ElButton :icon="RefreshLeft" @click="reset">恢复默认</ElButton>
      </div>
    </div>
    <p v-if="message" role="status">{{ message }}</p>
    <p v-if="error" role="alert" class="labos-session-error">{{ error }}</p>
    <ElForm v-if="advanced" label-position="top" class="native-label-paper">
      <ElFormItem label="纸张规格"
        ><ElSelect v-model="preset" @change="setPaper"
          ><ElOption label="60 x 40 mm" value="60x40" /><ElOption
            label="38.5 x 30.5 mm"
            value="38.5x30.5" /><ElOption
            label="自定义"
            value="custom" /></ElSelect
      ></ElFormItem>
      <ElFormItem label="纸宽 mm"
        ><ElInputNumber v-model="paper.width" :min="15" :max="200" :step="0.1"
      /></ElFormItem>
      <ElFormItem label="走纸长 mm"
        ><ElInputNumber v-model="paper.height" :min="15" :max="200" :step="0.1"
      /></ElFormItem>
      <ElFormItem label="内容方向"
        ><ElSelect v-model="paper.rotation"
          ><ElOption label="0度" :value="0" /><ElOption
            label="90度"
            :value="90" /></ElSelect
      ></ElFormItem>
      <ElFormItem label="水平偏移 mm"
        ><ElInputNumber
          v-model="paper.offsetX"
          :min="-10"
          :max="10"
          :step="0.1"
      /></ElFormItem>
      <ElFormItem label="垂直偏移 mm"
        ><ElInputNumber
          v-model="paper.offsetY"
          :min="-10"
          :max="10"
          :step="0.1"
      /></ElFormItem>
      <ElFormItem label="纸张设置"
        ><ElButton :icon="Check" @click="applyPaper">应用</ElButton></ElFormItem
      >
    </ElForm>
    <div class="native-label-workarea">
      <div class="native-label-preview-area">
        <label v-if="advanced"
          >缩放<ElSlider v-model="zoom" :min="0.5" :max="2" :step="0.1"
        /></label>
        <div
          class="native-label-stage"
          :style="{
            width: template.width * 3.7795 * zoom + 'px',
            height: template.height * 3.7795 * zoom + 'px',
          }"
        >
          <div
            class="native-label-sheet native-label-edit"
            :style="sheetStyle"
            tabindex="0"
            aria-label="标签布局"
            @keydown="keyMove"
          >
            <div class="native-label-content" :style="contentStyle">
              <div
                v-for="e in template.elements.filter((e) => e.show)"
                :key="e.field"
                class="native-label-element"
                :class="{ selected: selected === e.field }"
                :style="elementStyle(e)"
                :aria-label="fieldName(e.field)"
                @pointerdown="startDrag($event, e.field)"
              >
                <QrcodeVue
                  v-if="e.field === 'qr'"
                  :value="String(preview.qrPayload || preview.code || '')"
                  :size="256"
                  :margin="4"
                  level="M"
                  render-as="svg"
                />
                <span v-else>{{ valueText(preview, e.field) }}</span>
              </div>
            </div>
          </div>
        </div>
        <div v-if="advanced" class="native-label-actions">
          <ElTooltip v-for="move in moves" :key="move.name" :content="move.name"
            ><ElButton
              :icon="move.icon"
              circle
              :aria-label="move.name"
              @click="moveSelected(move.x, move.y)"
          /></ElTooltip>
        </div>
      </div>
      <div v-if="advanced" class="native-label-element-list">
        <ArtTable
          :data="template.elements"
          :columns="tableColumns"
          :show-table-header="false"
          column-settings-key="material-label-elements"
          row-key="field"
          border
          size="small"
          @row-click="(row: LabelElement) => (selected = row.field)"
        >
          <template #field="{ row }"><ElCheckbox v-model="row.show">{{ fieldName(row.field) }}</ElCheckbox></template>
          <template v-for="column in elementColumns" #[column.key]="{ row }">
            <ElInputNumber v-model="row[column.key]" :min="column.min" :max="column.max" :step="0.1"
              :controls="false" :aria-label="fieldName(row.field) + column.label" />
          </template>
        </ArtTable>
      </div>
    </div>
    <div v-if="rows.length" class="native-label-print-controls">
      <span>已选 {{ rows.length }} 条标签；当前范围共 {{ Math.max(0, to - from + 1) * copies }} 张</span
      ><label
        >起始<ElInputNumber v-model="from" :min="1" :max="rows.length"
      /></label>
      <label
        >结束<ElInputNumber v-model="to" :min="from" :max="rows.length"
      /></label>
      <label>每条份数<ElInputNumber v-model="copies" :min="1" :max="1000" aria-label="每条标签打印份数" /></label>
      <ElButton :icon="Printer" :loading="printing" @click="print(true)"
        >试打首张</ElButton
      ><ElButton
        type="primary"
        :icon="Printer"
        :loading="printing"
        @click="print(false)"
        >打印 / PDF</ElButton
      >
    </div>
    <div ref="output" class="native-label-print-source" aria-hidden="true">
      <section
        v-for="(row, printIndex) in printRows"
        :key="`${row.code}:${printIndex}`"
        class="native-label-sheet"
        :style="{
          width: template.width + 'mm',
          height: template.height + 'mm',
        }"
      >
        <div class="native-label-content" :style="contentStyle">
          <div
            v-for="e in template.elements.filter((e) => e.show)"
            :key="e.field"
            class="native-label-element"
            :data-field="e.field"
            :style="elementStyle(e)"
          >
            <QrcodeVue
              v-if="e.field === 'qr'"
              :value="String(row.qrPayload || row.code)"
              :size="256"
              :margin="4"
              level="M"
              render-as="svg"
            /><span v-else>{{ valueText(row, e.field) }}</span>
          </div>
        </div>
      </section>
    </div>
  </section>
</template>

<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, reactive, ref, watch } from "vue";
import {
  Check,
  Download,
  RefreshLeft,
  Printer,
  ArrowUp,
  ArrowDown,
  ArrowLeft,
  ArrowRight,
} from "@element-plus/icons-vue";
import QrcodeVue from "qrcode.vue";
import ArtTable from "@/components/core/tables/art-table/index.vue";
import { useUnsavedChanges } from "@/composables/useUnsavedChanges";
import {
  defaultLabel,
  labelKey,
  labelFields,
  labelRows,
  moveLabel,
  resizeLabel,
  validateLabel,
  type LabelElement,
} from "@/utils/material-labels";
const props = defineProps<{ rows: Record<string, any>[]; compact?: boolean }>();
const advanced = ref(!props.compact);
const template = ref(structuredClone(defaultLabel)),
  selected = ref("name"),
  error = ref(""),
  message = ref(""),
  preset = ref("60x40"),
  zoom = ref(1);
const paper = reactive({
  width: 60,
  height: 40,
  rotation: 0,
  offsetX: 0,
  offsetY: 0,
});
const output = ref<HTMLElement>(),
  from = ref(1),
  to = ref(1),
  copies = ref(1),
  printRows = ref<Record<string, any>[]>([]),
  printing = ref(false);
const baseline = ref("");
const layoutState = () => {
  const t=template.value;
  return JSON.stringify({template:[t.schema,t.width,t.height,t.rotation,t.offsetX,t.offsetY,t.elements.map(e=>[e.field,e.x,e.y,e.w,e.h,e.font,e.show])],paper:[paper.width,paper.height,paper.rotation,paper.offsetX,paper.offsetY]});
};
const dirty = computed(() => layoutState() !== baseline.value);
useUnsavedChanges({ dirty, busy: printing, uncertain: false });
function confirmClose() {
  return (
    !printing.value &&
    (!dirty.value || window.confirm("标签布局尚未保存，确定放弃并关闭吗？"))
  );
}
defineExpose({ confirmClose });
const preview = computed(
  () =>
    props.rows[from.value - 1] || {
      name: "物资名称",
      spec: "规格",
      unit: "单位",
      code: "",
      location: "",
      qrPayload: "",
    },
);
const fieldName = (field: string) =>
  labelFields.find(([key]) => key === field)?.[1] || field;
const elementColumns = [
  { key: "x", label: "X mm", min: 0, max: 200 },
  { key: "y", label: "Y mm", min: 0, max: 200 },
  { key: "w", label: "宽 mm", min: 1, max: 200 },
  { key: "h", label: "高 mm", min: 1, max: 200 },
  { key: "font", label: "字号 pt", min: 5, max: 48 },
];
const tableColumns = [
  { prop: "field", label: "元素", width: 105, useSlot: true, disabled: true },
  ...elementColumns.map(({ key, label }) => ({ prop: key, label, minWidth: 100, useSlot: true })),
];
const moves = [
  { name: "左移0.1 mm", icon: ArrowLeft, x: -0.1, y: 0 },
  { name: "右移0.1 mm", icon: ArrowRight, x: 0.1, y: 0 },
  { name: "上移0.1 mm", icon: ArrowUp, x: 0, y: -0.1 },
  { name: "下移0.1 mm", icon: ArrowDown, x: 0, y: 0.1 },
];
const sheetStyle = computed(() => ({
  width: template.value.width + "mm",
  height: template.value.height + "mm",
  transform: `scale(${zoom.value})`,
  transformOrigin: "top left",
}));
const contentStyle = computed(() => ({
  position: "absolute" as const,
  left: template.value.offsetX + "mm",
  top: template.value.offsetY + "mm",
  transformOrigin: "0 0",
  transform:
    template.value.rotation === 90
      ? `translateX(${template.value.width}mm) rotate(90deg)`
      : "none",
}));
const elementStyle = (e: LabelElement) => ({
  left: e.x + "mm",
  top: e.y + "mm",
  width: e.w + "mm",
  height: e.h + "mm",
  fontSize: e.font + "pt",
});
function valueText(row: Record<string, any>, field: string) {
  if (field === "arrivalDate") return row.arrivalDate ? "到货日期：" + row.arrivalDate : "";
  return (
    {
      unit: "单位：",
      location: "位置：",
      batch: "批号：",
      expiryDate: "效期：",
    } as Record<string, string>
  )[field]
    ? (
        {
          unit: "单位：",
          location: "位置：",
          batch: "批号：",
          expiryDate: "效期：",
        } as Record<string, string>
      )[field] + (row[field] ?? "")
    : String(
        field === "warehouse"
          ? row.warehouseName || row.warehouse || ""
          : (row[field] ?? ""),
      );
}
function syncPaper() {
  Object.assign(paper, template.value);
  preset.value =
    template.value.width === 60 && template.value.height === 40
      ? "60x40"
      : template.value.width === 38.5 && template.value.height === 30.5
        ? "38.5x30.5"
        : "custom";
}
function attempt(action: () => void) {
  error.value = "";
  try {
    action();
    return true;
  } catch (caught) {
    error.value = (caught as Error).message;
    return false;
  }
}
function applyPaper() {
  return attempt(() => {
    const t = template.value;
    template.value = validateLabel({
      ...(paper.width !== t.width ||
      paper.height !== t.height ||
      paper.rotation !== t.rotation
        ? resizeLabel(t, paper.width, paper.height, paper.rotation)
        : t),
      offsetX: paper.offsetX,
      offsetY: paper.offsetY,
    });
    syncPaper();
  });
}
function setPaper() {
  if (preset.value !== "custom") {
    const [width, height] = preset.value.split("x").map(Number);
    Object.assign(paper, { width, height });
    applyPaper();
  }
}
function save() {
  if (!applyPaper()) return;
  attempt(() => {
    const value = validateLabel(template.value);
    localStorage.setItem(labelKey, JSON.stringify(value));
    template.value = value;
    syncPaper();
    baseline.value = layoutState();
    message.value = "已保存当前浏览器的纸张与布局。";
  });
}
function download(value: string) {
  const url = URL.createObjectURL(
    new Blob([value], { type: "application/json" }),
  );
  const a = document.createElement("a");
  a.href = url;
  a.download = "labos-material-label.json";
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 60000);
}
function exportTemplate() {
  if (!applyPaper()) return;
  attempt(() =>
    download(JSON.stringify(validateLabel(template.value), null, 2)),
  );
}
async function importTemplate(event: Event) {
  const input = event.target as HTMLInputElement,
    file = input.files?.[0];
  if (!file) return;
  try {
    if (file.size > 128 * 1024) throw Error("模板文件过大。");
    const value = validateLabel(JSON.parse(await file.text()));
    if (!alive) return;
    template.value = value;
    syncPaper();
    message.value = "模板已载入，尚未覆盖保存。";
  } catch (caught) {
    error.value = (caught as Error).message;
  } finally {
    input.value = "";
  }
}
function reset() {
  if (!window.confirm("恢复默认布局？已保存的模板不会被自动覆盖。")) return;
  template.value = structuredClone(defaultLabel);
  syncPaper();
}
function moveSelected(dx: number, dy: number) {
  attempt(() => {
    template.value = moveLabel(template.value, selected.value, dx, dy);
  });
}
function keyMove(event: KeyboardEvent) {
  if (!advanced.value) return;
  const move = (
    {
      ArrowLeft: [-0.1, 0],
      ArrowRight: [0.1, 0],
      ArrowUp: [0, -0.1],
      ArrowDown: [0, 0.1],
    } as Record<string, number[]>
  )[event.key];
  if (move) {
    event.preventDefault();
    moveSelected(move[0], move[1]);
  }
}
let dragCleanup = () => {};
let alive = true;
function startDrag(event: PointerEvent, field: string) {
  if (!advanced.value || event.button !== 0) return;
  selected.value = field;
  dragCleanup();
  const startX = event.clientX,
    startY = event.clientY,
    base = JSON.parse(JSON.stringify(template.value));
  const move = (e: PointerEvent) =>
    attempt(() => {
      template.value = moveLabel(
        base,
        field,
        (e.clientX - startX) / 3.7795 / zoom.value,
        (e.clientY - startY) / 3.7795 / zoom.value,
      );
    });
  dragCleanup = () => {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", dragCleanup);
    window.removeEventListener("pointercancel", dragCleanup);
  };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", dragCleanup, { once: true });
  window.addEventListener("pointercancel", dragCleanup, { once: true });
  event.preventDefault();
}
async function print(test: boolean) {
  if (printing.value) return;
  if (!applyPaper()) return;
  error.value = "";
  let popup: Window | null = null;
  try {
    validateLabel(template.value);
    labelRows(props.rows);
    if (
      !Number.isInteger(from.value) ||
      !Number.isInteger(to.value) ||
      from.value < 1 ||
      to.value < from.value ||
      to.value > props.rows.length
    )
      throw Error("打印范围无效。");
    if (!Number.isInteger(copies.value) || copies.value < 1 || copies.value > 1000 || (to.value - from.value + 1) * copies.value > 1000)
      throw Error("每次最多打印1000张，请调整份数或分批打印。");
    popup = window.open("", "_blank", "width=900,height=700");
    if (!popup) throw Error("请允许本页打开打印窗口。");
    popup.opener = null;
    printing.value = true;
    const chosen = props.rows.slice(from.value - 1, test ? from.value : to.value);
    const repeatCount = test ? 1 : copies.value;
    // Render and measure each unique label once; clone DOM nodes for duplicate copies.
    printRows.value = chosen;
    await nextTick();
    await document.fonts.ready;
    const clipped = [
      ...output.value!.querySelectorAll<HTMLElement>(".native-label-element"),
    ].filter(
      (e) =>
        e.dataset.field !== "qr" &&
        (e.scrollWidth > e.clientWidth + 1 ||
          e.scrollHeight > e.clientHeight + 1),
    );
    if (clipped.length)
      throw Error(
        "文字超出元素范围：" +
          [...new Set(clipped.map((e) => fieldName(e.dataset.field!)))].join(
            "、",
          ) +
          "。请调整字号或尺寸。",
      );
    const doc = popup.document;
    doc.title = "物资标签";
    const style = doc.createElement("style");
    style.textContent = `@page{size:${template.value.width}mm ${template.value.height}mm;margin:0}*{box-sizing:border-box}body{margin:0;font-family:Arial,"Microsoft YaHei",sans-serif}.native-label-sheet{position:relative;overflow:hidden;break-after:page;page-break-after:always}.native-label-sheet:last-child{break-after:auto;page-break-after:auto}.native-label-content,.native-label-element{position:absolute}.native-label-element{white-space:pre-wrap;overflow:hidden;overflow-wrap:anywhere;line-height:1.12}.native-label-element svg{display:block;width:100%;height:100%}`;
    doc.head.append(style);
    const fragment = doc.createDocumentFragment();
    for (const sheet of output.value!.children) {
      for (let i = 0; i < repeatCount; i++) {
        fragment.append(sheet.cloneNode(true));
      }
    }
    doc.body.append(fragment);
    popup.focus();
    popup.print();
    message.value = "已打开系统打印窗口。";
  } catch (caught) {
    popup?.close();
    error.value = (caught as Error).message;
  } finally {
    printing.value = false;
    printRows.value = [];
  }
}
try {
  const saved = localStorage.getItem(labelKey);
  if (saved) template.value = validateLabel(JSON.parse(saved), false);
  syncPaper();
} catch {
  message.value = "已保存模板无法读取，使用初始布局，未覆盖原设置。";
}
baseline.value = layoutState();
watch(
  () => props.rows,
  (rows) => {
    from.value = 1;
    to.value = rows.length || 1;
    const suggested = rows.length === 1 ? Number(rows[0]?.suggestedCopies) : 1;
    copies.value = Number.isInteger(suggested) && suggested >= 1 && suggested <= 1000 ? suggested : 1;
  },
  { immediate: true },
);
onBeforeUnmount(() => {
  alive = false;
  dragCleanup();
});
</script>

<style scoped>
.native-labels {
  display: grid;
  gap: 16px;
}
.native-label-actions,
.native-label-print-controls {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  align-items: center;
}
.native-label-actions label {
  max-width: 240px;
  font-size: 13px;
}
.native-label-actions input {
  max-width: 100%;
}
.native-label-paper {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));
  gap: 12px;
}
.native-label-paper .el-input-number {
  width: 100%;
}
.native-label-workarea {
  display: grid;
  grid-template-columns: minmax(250px, 1fr) minmax(380px, 2fr);
  gap: 24px;
}
.native-labels-compact .native-label-workarea { grid-template-columns: 1fr; }
.native-labels-compact .native-label-edit .native-label-element { cursor: default; outline: none; }
.native-label-preview-area {
  display: grid;
  align-content: start;
  gap: 16px;
  overflow: auto;
  min-width: 0;
}
.native-label-preview-area > label {
  max-width: 300px;
}
.native-label-stage {
  margin: 12px;
  border: 1px solid #aab2b9;
  flex-shrink: 0;
}
.native-label-sheet {
  position: relative;
  background: white;
  color: black;
  overflow: hidden;
}
.native-label-element {
  position: absolute;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  line-height: 1.12;
  overflow: hidden;
}
.native-label-element svg {
  display: block;
  width: 100%;
  height: 100%;
}
.native-label-edit .native-label-element {
  cursor: move;
  outline: 1px dashed #b9c1c8;
  touch-action: none;
}
.native-label-edit .selected {
  outline: 2px solid #008d7d;
}
.native-label-element-list {
  min-width: 0;
  overflow: auto;
}
.native-label-element-list .el-input-number {
  width: 80px;
}
.native-label-print-controls label {
  display: flex;
  gap: 8px;
  align-items: center;
}
.native-label-print-source {
  position: fixed;
  left: -20000px;
  top: 0;
  pointer-events: none;
}
.native-label-print-source .native-label-element {
  overflow: hidden;
}
@media (max-width: 900px) {
  .native-label-workarea {
    grid-template-columns: minmax(0, 1fr);
  }
}
</style>
