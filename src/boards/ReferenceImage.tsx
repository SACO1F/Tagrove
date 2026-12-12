import { useEffect, useRef, useState } from "react";
import { api } from "../api";
import { t as ui } from "../i18n";
import type { BoardReference } from "./references";
import { loadReferenceImage, regionStyle } from "./imagePreview";

export function ReferenceImage({
  reference,
  enabled,
}: {
  reference: BoardReference;
  enabled: boolean;
}) {
  const [data, setData] = useState(""),
    [busy, setBusy] = useState(false),
    [error, setError] = useState(false);
  const request = useRef(0);
  useEffect(() => {
    ++request.current;
    setData("");
    setBusy(false);
    setError(false);
    return () => {
      ++request.current;
    };
  }, [enabled]);
  async function load() {
    const token = ++request.current;
    setData("");
    setBusy(true);
    setError(false);
    try {
      const value = await loadReferenceImage(reference, (action, payload) =>
        api(action, payload),
      );
      if (token === request.current) setData(value);
    } catch {
      if (token === request.current) setError(true);
    } finally {
      if (token === request.current) setBusy(false);
    }
  }
  if (!enabled || reference.body.kind !== "image") return null;
  return (
    <section
      className="board-reference-preview"
      aria-label={ui("保存区域预览")}
    >
      <button
        type="button"
        className="button"
        disabled={busy}
        onClick={() => void load()}
      >
        {ui(busy ? "正在读取区域预览" : "预览保存区域")}
      </button>
      {error && (
        <p role="alert">{ui("区域预览不可用，请刷新引用状态后重试。")}</p>
      )}
      {data && (
        <figure>
          <div className="board-reference-image">
            <img
              src={data}
              alt={ui("原图与保存引用区域")}
              draggable={false}
              onError={() => {
                setData("");
                setError(true);
              }}
            />
            <span
              className="board-reference-region"
              style={regionStyle(reference.body.rect)}
              aria-hidden="true"
            />
          </div>
          <figcaption>{ui("框线标示保存区域，图片按原比例显示。")}</figcaption>
        </figure>
      )}
    </section>
  );
}
