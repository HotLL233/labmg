const vendor = "/vendor/zxing-wasm/3.1.5/";
const formats = [
  "QRCode",
  "Code128",
  "Code39",
  "EAN13",
  "EAN8",
  "UPCA",
  "UPCE",
  "DataMatrix",
];
let enginePromise: Promise<any> | null = null;

export function scannerEngine(): Promise<any> {
  if (!enginePromise)
    enginePromise = (async () => {
      const global = window as any;
      if (!global.ZXingWASM)
        await new Promise<void>((resolve, reject) => {
          const script = document.createElement("script");
          const timer = setTimeout(
            () => finish(Error("扫码组件加载超时。")),
            20000,
          );
          function finish(error?: Error) {
            clearTimeout(timer);
            script.onload = script.onerror = null;
            if (error) {
              script.remove();
              reject(error);
            } else resolve();
          }
          script.src = vendor + "index.js";
          script.onload = () => finish();
          script.onerror = () =>
            finish(Error("扫码组件加载失败，可手动输入。"));
          document.head.append(script);
        });
      const library = global.ZXingWASM;
      if (!library?.readBarcodes) throw Error("扫码组件不可用。");
      await library.prepareZXingModule({
        overrides: {
          locateFile: (name: string) => vendor + name.split("/").pop(),
        },
        fireImmediately: true,
      });
      return library;
    })().catch((error) => {
      (window as any).ZXingWASM?.purgeZXingModule?.();
      enginePromise = null;
      throw error;
    });
  return enginePromise;
}

export async function decodeCanvas(canvas: HTMLCanvasElement): Promise<string> {
  return (await decodeCanvasCodes(canvas))[0] || "";
}

export async function decodeCanvasCodes(
  canvas: HTMLCanvasElement,
): Promise<string[]> {
  const context = canvas.getContext("2d", { willReadFrequently: true });
  if (!context || !canvas.width || !canvas.height) return [];
  const library = await scannerEngine();
  const results = await library.readBarcodes(
    context.getImageData(0, 0, canvas.width, canvas.height),
    { formats, tryHarder: true, maxNumberOfSymbols: 3 },
  );
  return [
    ...new Set<string>(
      results
        .filter(
          (row: any) =>
            row?.isValid !== false &&
            !row?.error &&
            typeof row?.text === "string" &&
            row.text.trim() &&
            row.text.length <= 4096,
        )
        .map((row: any) => row.text),
    ),
  ];
}
