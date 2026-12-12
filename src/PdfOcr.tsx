import { useEffect, useRef, useState } from "react";
import type { PDFDocumentProxy, RenderTask } from "pdfjs-dist";
import { api, message, type LocalFile } from "./api";
import { t as ui, tf } from "./i18n";
import type { OcrDocument, OcrLine, OcrToken } from "./ocr";
import "./ocr.css";

export function PdfOcr({
  file,
  doc,
  page,
  onHit,
}: {
  file: LocalFile;
  doc: PDFDocumentProxy;
  page: number;
  onHit: (line: OcrLine | undefined) => void;
}) {
  const [busy, setBusy] = useState(false),
    [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [result, setResult] = useState<OcrDocument>();
  const selection = useRef<OcrToken | undefined>(undefined);
  const render = useRef<RenderTask | undefined>(undefined);
  const key = `${file.id}:${file.revision}:${file.identity}:${page}`;
  const current = useRef(key);
  current.current = key;
  const hitCallback = useRef(onHit);
  hitCallback.current = onHit;
  useEffect(() => {
    current.current = key;
    let alive = true,
      polling = false;
    selection.current =
      file.contentMatch?.ocr?.page === page
        ? file.contentMatch.ocr.token
        : undefined;
    setResult(undefined);
    setError("");
    setNotice("");
    setBusy(false);
    hitCallback.current(undefined);
    const poll = async () => {
      if (polling) return;
      polling = true;
      try {
        const d = await api<OcrDocument>("ocr.pdf.document", {
          fileId: file.id,
          page,
        });
        if (alive) {
          setResult(d);
          setNotice("");
          const token = selection.current;
          if (token) {
            const line = await api<OcrLine>("ocr.resolve", token);
            if (alive) hitCallback.current(line);
          }
        }
      } catch {
        const status = await api<{
          jobs: { fileId: string; state: string; error: string }[];
        }>("ocr.status").catch(() => undefined);
        const failed = status?.jobs.find(
          (j) => j.fileId === `@pdf:${page}:${file.id}` && j.state === "failed",
        );
        if (alive && failed) {
          setError(message(failed.error));
          setNotice("");
        }
        if (alive) {
          setResult(undefined);
          hitCallback.current(undefined);
        }
      } finally {
        polling = false;
      }
    };
    void poll();
    const timer = setInterval(() => void poll(), 1500);
    return () => {
      alive = false;
      if (current.current === key) current.current = "";
      clearInterval(timer);
      render.current?.cancel();
    };
  }, [key, file.contentMatch?.ocr?.token.bodyHash]);
  async function recognize() {
    if (busy) return;
    const started = key;
    setBusy(true);
    setError("");
    setNotice("");
    let canvas: HTMLCanvasElement | undefined;
    let task: RenderTask | undefined;
    try {
      const sheet = await doc.getPage(page);
      const text = await sheet.getTextContent();
      if (current.current !== started) return;
      const nativeText = text.items
        .map((item) => ("str" in item ? item.str : ""))
        .join(" ");
      if (nativeText.length > 128 * 1024)
        throw Error(ui("文字层超限，请使用原有正文索引"));
      const valid =
        [...nativeText].filter((c) => /[\p{L}\p{N}]/u.test(c)).length >= 8 &&
        [...nativeText].filter((c) =>
          /[\u0000-\u0008\u000b\u000c\u000e-\u001f\ufffd]/u.test(c),
        ).length *
          10 <
          Math.max(1, nativeText.replace(/\s/g, "").length);
      let png = "",
        width = 0,
        height = 0;
      if (!valid) {
        const base = sheet.getViewport({ scale: 1 });
        const viewport = sheet.getViewport({
          scale: Math.min(2, 1600 / Math.max(base.width, base.height)),
        });
        canvas = document.createElement("canvas");
        canvas.width = width = Math.min(1600, Math.ceil(viewport.width));
        canvas.height = height = Math.min(1600, Math.ceil(viewport.height));
        task = render.current = sheet.render({
          canvas,
          viewport,
          background: "#ffffff",
        });
        await render.current.promise;
        if (current.current !== started) return;
        png = canvas.toDataURL("image/png").split(",")[1];
      }
      if (current.current !== started) return;
      const response = await api<{ skipped?: boolean }>("ocr.pdf.enqueue", {
        fileId: file.id,
        revision: file.revision,
        identity: file.identity,
        page,
        rotation: ((sheet.rotate % 360) + 360) % 360,
        width,
        height,
        png,
        nativeText,
      });
      if (current.current === started)
        setNotice(
          response.skipped
            ? ui("此页已有有效文字层，已跳过 OCR")
            : ui("此页已加入离线队列，可在偏好设置查看或暂停"),
        );
    } catch (e) {
      if (current.current === started) setError(message(e));
    } finally {
      if (canvas) {
        canvas.width = 1;
        canvas.height = 1;
      }
      if (render.current === task) render.current = undefined;
      if (current.current === started) setBusy(false);
    }
  }
  async function select(line: OcrLine) {
    const started = key;
    try {
      const actual = await api<OcrLine>("ocr.resolve", line.token);
      if (current.current === started) {
        selection.current = actual.token;
        hitCallback.current(actual);
      }
    } catch (e) {
      if (current.current === started) {
        hitCallback.current(undefined);
        setError(message(e));
      }
    }
  }
  return (
    <div className="ocr-reader-summary pdf-ocr-controls">
      <div className="pdf-ocr-action">
        <button
          className="button quiet"
          aria-disabled={busy}
          onClick={() => void recognize()}
        >
          {busy ? ui("正在准备选定页…") : tf("识别第 {0} 页", page)}
        </button>
        <></>
      </div>
      {notice && <p role="status">{notice}</p>}
      {error && <p role="alert">{error}</p>}
      {result &&
        (result.empty ? (
          <></>
        ) : (
          <details>
            <summary>
              {tf("第 {0} 页 OCR 文字（{1} 行）", page, result.lines.length)}
            </summary>
            <></>
            <div className="ocr-lines">
              {result.lines.slice(0, 200).map((line) => (
                <button
                  className="ocr-line"
                  key={line.token.line}
                  onClick={() => void select(line)}
                >
                  <span>
                    {line.text}
                    {line.lowConfidence ? ui("（低置信值）") : ""}
                  </span>
                  <small>{line.confidence.toFixed(2)}</small>
                </button>
              ))}
            </div>
          </details>
        ))}
    </div>
  );
}
