import { useEffect, useState, type ReactNode } from "react";
import { PanelsTopLeft, FileText } from "lucide-react";
import "./reader-controls.css";
import { api, type LocalFile, message } from "./api";
import { t as ui } from "./i18n";
import {
  OFFICE_ENGINE_CHANGED,
  officeEngineKey,
  type OfficeEngine,
} from "./office-engines";
import { PdfReader } from "./PdfReader";
import { readerLocation } from "./search/anchors";
import "./office-layout.css";
export function OfficeLayout({
  file,
  children,
  legacyContent,
}: {
  file: LocalFile;
  children?: ReactNode;
  legacyContent?: (engine: string) => ReactNode;
}) {
  const [engine, setEngine] = useState(""),
    [mode, setMode] = useState(() => {
      const target = file.contentMatch?.anchor && readerLocation(file);
      const hasLocation =
        (target?.kind === "word" && /^docx$/i.test(file.extension)) ||
        (target?.kind === "sheet" && /^xlsx$/i.test(file.extension));
      return children && hasLocation ? "content" : "layout";
    }),
    [error, setError] = useState(""),
    [loading, setLoading] = useState(true),
    [attempt, setAttempt] = useState(0);
  const kind = /^(doc|docx|docm|rtf)$/i.test(file.extension)
    ? "word"
    : /^(xls|xlsx|xlsm)$/i.test(file.extension)
      ? "excel"
      : "powerpoint";
  function refresh() {
    setLoading(true);
    setError("");
    void api<{ engines: OfficeEngine[] }>("office.engines")
      .then((result) => {
        setAttempt((value) => value + 1);
        const available = result.engines.filter((e) => e.kind === kind);
        const preferred = localStorage.getItem(officeEngineKey(kind));
        setEngine(
          available.find((e) => e.engine === preferred)?.engine ||
            available[0]?.engine ||
            "",
        );
      })
      .catch((e) => setError(message(e)))
      .finally(() => setLoading(false));
  }
  useEffect(() => {
    if (mode === "layout" || legacyContent) refresh();
  }, [kind, mode]);
  useEffect(() => {
    window.addEventListener(OFFICE_ENGINE_CHANGED, refresh);
    return () => window.removeEventListener(OFFICE_ENGINE_CHANGED, refresh);
  }, [kind]);
  return (
    <section className="office-layout">
      <div className="office-layout-toolbar">
        <div
          className="reader-control-group reader-mode-control"
          role="group"
          aria-label={ui("Office 预览模式")}
        >
          <button
            className="button quiet"
            aria-pressed={mode === "layout"}
            onClick={() => setMode("layout")}
          >
            <PanelsTopLeft size={14} />
            {ui("原排版")}
          </button>
          {(children || legacyContent) && (
            <button
              className="button"
              aria-pressed={mode === "content"}
              onClick={() => setMode("content")}
            >
              <FileText size={14} />
              {ui("内容预览")}
            </button>
          )}
        </div>
      </div>
      {error && engine && (
        <p role="alert" className="office-engine-error">
          {error}
        </p>
      )}
      {mode === "content" ? (
        legacyContent && loading && !engine ? (
          <div className="office-engine-status" role="status">
            <span className="sr-only">{ui("正在检测本机预览引擎…")}</span>
          </div>
        ) : (
          children || (engine && legacyContent?.(engine)) || <></>
        )
      ) : loading && !engine ? (
        <div className="office-engine-status" role="status">
          <span className="sr-only">{ui("正在检测本机预览引擎…")}</span>
        </div>
      ) : engine ? (
        <PdfReader
          key={`${file.id}:${engine}:${attempt}`}
          file={file}
          engine={engine}
        />
      ) : (
        <div className="reader-message">
          <p>
            {error ||
              ui(
                "未检测到可用预览引擎。安装 Microsoft Office、WPS Office 或 LibreOffice 后重新检测。",
              )}
          </p>
          <button
            className="button"
            onClick={() =>
              void api("office.component").catch((e) => setError(message(e)))
            }
          >
            {ui("按需安装增强预览组件")}
          </button>
        </div>
      )}
    </section>
  );
}
