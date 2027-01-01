import { request, requestBlob, checkedDownloadBlob } from "./labos-client";
import { queryString, type Query } from "./materials";

export type Row = Record<string, any>;
export const copyMaterial = <T>(value: T): T =>
  JSON.parse(JSON.stringify(value));
export interface MaterialOperation {
  path: string;
  method: string;
  body: Row;
  idempotent?: boolean;
}
export const materialApi = <T = Row>(path: string, options?: RequestInit) =>
  request<T>("/api/lab/materials" + path, options);
export const resolveMaterialLabel = (kind: string, code: string) =>
  materialApi(`/scan/labels/${encodeURIComponent(kind)}/${encodeURIComponent(code)}`);
export const materialQuery = (path: string, query: Query = {}) =>
  materialApi(path + "?" + queryString(query));
export function writeMaterial(operation: MaterialOperation) {
  const isImport = operation.path.endsWith("/import");
  return materialApi(operation.path, {
    method: operation.method,
    body: JSON.stringify(operation.body),
    ...(isImport ? { signal: AbortSignal.timeout(120_000) } : {}),
  });
}

export function batchIdentity(row: Row): Row {
  return {
    catalogId: Number(row.catalogId),
    regionId: Number(row.regionId),
    warehouse: row.warehouse,
    batch: row.batch || "",
    expiryDate: row.expiryDate || "",
  };
}

export function decimalInput(
  value: unknown,
  places: number,
  label: string,
  zero = false,
): string {
  const text = String(value ?? "").trim();
  if (!new RegExp(`^\\d+(?:\\.\\d{1,${places}})?$`).test(text))
    throw Error(`${label}最多${places}位小数。`);
  const [whole, fraction = ""] = text.split(".");
  const scaled =
    BigInt(whole) * 10n ** BigInt(places) +
    BigInt(fraction.padEnd(places, "0"));
  if (scaled > BigInt(Number.MAX_SAFE_INTEGER) || (!zero && scaled === 0n))
    throw Error(`${label}须在有效范围内${zero ? "" : "且大于零"}。`);
  return text;
}

export function quantityMilli(value: unknown): bigint {
  const text = decimalInput(value, 3, "数量");
  const [whole, fraction = ""] = text.split(".");
  return BigInt(whole) * 1000n + BigInt(fraction.padEnd(3, "0"));
}

export async function materialFile(
  file: File | undefined,
  excel = false,
): Promise<Row> {
  const maxBytes = excel ? 32 * 1024 * 1024 : 20 * 1024 * 1024;
  const maxLabel = excel ? "32 MiB" : "20 MiB";
  if (!file?.size || file.size > maxBytes)
    throw Error(`请选择非空且不超过${maxLabel}的文件。`);
  if (excel && !/\.xlsx$/i.test(file.name)) throw Error("请选择.xlsx文件。");
  const content = await new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onerror = () => reject(Error("无法读取文件，请重新选择。"));
    reader.onload = () => {
      const raw = String(reader.result);
      resolve(raw.slice(raw.indexOf(",") + 1));
    };
    reader.readAsDataURL(file);
  });
  return {
    name: file.name,
    mimeType: file.type || "application/octet-stream",
    content,
  };
}

export async function materialDownload(path: string, name: string) {
  if (!path.startsWith("/") || path.startsWith("//") || /[\\\r\n]/.test(path))
    throw Error("下载路径无效。");
  const blob = await checkedDownloadBlob(await requestBlob("/api/lab/materials" + path), name);
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = name;
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 60000);
}
