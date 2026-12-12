import { useSettingsPolling } from "./SettingsPage";
import { useEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { FolderOpen, LoaderCircle } from "lucide-react";
import { api, message } from "./api";
import { t as ui, tf } from "./i18n";
import "./ocr-diagnostics.css";
import { SettingsSection } from "./SettingsSection";
import SquishSwitch from "./SquishSwitch";
type Job = {
  id: string;
  fileId: string;
  state: string;
  error: string;
  updatedAt: number;
};
type Status = {
  projectionError?: string;
  userEnabled?: boolean;
  installed: boolean;
  enabled: boolean;
  total: number;
  counts: Record<string, number>;
  jobs: Job[];
};
function stateLabel(state: string) {
  switch (state) {
    case "queued":
      return ui("等待离线处理");
    case "running":
      return ui("离线处理中");
    case "paused":
      return ui("已暂停");
    case "interrupted":
      return ui("已中断，等待重试");
    case "succeeded":
      return ui("离线任务已完成");
    case "cancelled":
      return ui("离线任务已取消");
    default:
      return ui("离线任务失败");
  }
}
export function OcrSettings() {
  const settingsActivity = useSettingsPolling();
  const [status, setStatus] = useState<Status>(),
    [path, setPath] = useState(""),
    [busy, setBusy] = useState(false),
    [error, setError] = useState("");
  const lock = useRef(false),
    mounted = useRef(true);
  async function refresh() {
    if (!settingsActivity.current) return;
    const s = await api<Status>("ocr.status");
    if (mounted.current) setStatus(s);
  }
  useEffect(() => {
    mounted.current = true;
    void refresh().catch((e) => setError(message(e)));
    const timer = setInterval(() => {
      void refresh().catch(() => {});
    }, 1500);
    return () => {
      mounted.current = false;
      clearInterval(timer);
    };
  }, []);
  async function run(action: string, payload = {}) {
    if (lock.current) return;
    lock.current = true;
    setBusy(true);
    setError("");
    try {
      await api(action, payload);
      await refresh();
    } catch (e) {
      if (mounted.current) setError(message(e));
    } finally {
      lock.current = false;
      if (mounted.current) setBusy(false);
    }
  }
  async function choose() {
    try {
      const selected = await open({
        multiple: false,
        filters: [
          { name: ui("拾签 OCR 能力包"), extensions: ["sqvisionpack"] },
        ],
      });
      if (typeof selected === "string") setPath(selected);
    } catch (e) {
      setError(message(e));
    }
  }
  const active = (status?.counts.running || 0) + (status?.counts.queued || 0);
  return (
    <SettingsSection title={ui("离线 OCR · 可选")}>
      <div className="setting-row">
        <div>
          <strong>{ui("允许离线 OCR")}</strong>
          <></>
        </div>
        <SquishSwitch
          ariaLabel={ui("允许离线 OCR")}
          checked={status?.userEnabled !== false}
          disabled={busy || !status}
          onChange={(enabled) => void run("ocr.setEnabled", { enabled })}
        />
      </div>
      <></>
      <button
        className="button"
        disabled={busy}
        onClick={() => void run("index.control", { action: "enable" })}
      >
        {ui("启用正文索引以查找 OCR 文字")}
      </button>
      <p role="status">
        {status?.installed
          ? ui("离线能力包已安装；首次使用或变更后请运行自检。")
          : ui("尚未安装离线能力包，其他查找功能仍可使用。")}
      </p>
      <label className="transfer-field">
        <span>{ui("OCR 能力包位置")}</span>
        <div className="export-destination">
          <input
            aria-label={ui("OCR 能力包路径")}
            value={path}
            disabled={busy}
            onChange={(e) => setPath(e.target.value)}
            placeholder={ui("选择或粘贴 .sqvisionpack 路径")}
          />
          <button
            className="button"
            aria-label={ui("选择 OCR 能力包")}
            disabled={busy}
            onClick={() => void choose()}
          >
            <FolderOpen size={16} />
          </button>
        </div>
      </label>
      <div className="settings-buttons" style={{ flexWrap: "wrap" }}>
        <button
          className="button"
          disabled={busy || !path.trim() || !!active}
          onClick={() => void run("ocr.install", { path })}
        >
          {busy ? <LoaderCircle size={16} className="spin" /> : null}
          {ui("安装离线能力包")}
        </button>
        <button
          className="button"
          disabled={
            busy ||
            status?.userEnabled === false ||
            !status?.installed ||
            !!active
          }
          onClick={() => void run("ocr.enqueue", { probe: true })}
        >
          {ui("运行离线自检")}
        </button>
        <button
          className="button"
          disabled={busy || !active}
          onClick={() => void run("ocr.pause")}
        >
          {ui("暂停离线任务")}
        </button>
        <button
          className="button"
          disabled={busy || !status?.installed || !!active || !status?.total}
          onClick={() => void run("ocr.resume")}
        >
          {ui("重试未完成离线任务")}
        </button>
        <button
          className="button"
          disabled={busy || !status?.total}
          onClick={() => void run("ocr.clear")}
        >
          {ui("清理 OCR 任务缓存")}
        </button>
      </div>
      <></>
      {status?.projectionError ? (
        <p className="tag-form-error" role="alert">
          {message(status.projectionError)}
        </p>
      ) : null}
      {error ? (
        <p className="tag-form-error" role="alert">
          {error}
        </p>
      ) : null}
      {status ? (
        <p className="muted">
          {tf(
            "离线任务：共 {0} 项，等待或运行 {1} 项；显示最近 50 项。",
            status.total,
            active,
          )}
        </p>
      ) : null}
      <OcrDiagnostics
        probeVersion={
          status?.jobs.find((job) => job.fileId === "@probe")?.updatedAt
        }
      />
      <OcrHistory
        version={status?.jobs.map((j) => `${j.id}:${j.updatedAt}`).join(":")}
      />
      {status?.jobs.map((job) => (
        <div className="setting-row" key={job.id}>
          <div>
            <strong>
              {job.fileId === "@probe" ? ui("离线自检") : ui("图片识别任务")}
            </strong>
            <p>{stateLabel(job.state)}</p>
            {job.error ? (
              <p className="tag-form-error">{message(job.error)}</p>
            ) : null}
          </div>
          {["queued", "running", "paused", "interrupted"].includes(
            job.state,
          ) ? (
            <button
              className="button"
              disabled={busy}
              onClick={() => void run("ocr.cancel", { id: job.id })}
            >
              {ui("取消离线任务")}
            </button>
          ) : null}
        </div>
      ))}
    </SettingsSection>
  );
}

type Diagnostics = {
  probe: {
    state: string;
    updatedAt: number;
    error: string;
    result: { output?: { engineVersion: string; runtimeVersion: string } };
  } | null;
  assets: { path: string; bytes: number; sha256: string }[];
};
function OcrDiagnostics({ probeVersion }: { probeVersion?: number }) {
  const [expanded, setExpanded] = useState(false);
  const [report, setReport] = useState<Diagnostics>();
  const [error, setError] = useState("");
  const [filter, setFilter] = useState("");
  const [offset, setOffset] = useState(0);
  useEffect(() => {
    if (!expanded) return;
    let active = true;
    setReport(undefined);
    setError("");
    void api<Diagnostics>("ocr.diagnostics")
      .then((value) => {
        if (active) setReport(value);
      })
      .catch((e) => {
        if (active) setError(message(e));
      });
    return () => {
      active = false;
    };
  }, [expanded, probeVersion]);
  const files =
    report?.assets.filter((asset) =>
      asset.path.toLowerCase().includes(filter.toLowerCase()),
    ) ?? [];
  const passed = report?.probe?.state === "succeeded";
  return (
    <details
      className="ocr-diagnostics"
      onToggle={(event) => setExpanded(event.currentTarget.open)}
    >
      <summary>{ui("OCR 自检范围与文件明细")}</summary>
      {expanded && (
        <>
          <></>
          {error && (
            <p className="tag-form-error" role="alert">
              {error}
            </p>
          )}
          {expanded && !report && !error && (
            <p role="status">{ui("正在读取自检记录…")}</p>
          )}
          {report && (
            <>
              <p role="status">
                {report.probe ? (
                  <>
                    {ui("最近一次自检")} · {stateLabel(report.probe.state)} ·{" "}
                    {new Date(report.probe.updatedAt).toLocaleString()}
                  </>
                ) : (
                  ui("尚无自检记录，请安装能力包后运行离线自检。")
                )}
              </p>
              {report.probe?.error && (
                <p className="tag-form-error">{message(report.probe.error)}</p>
              )}
              <p>
                {passed
                  ? tf(
                      "该次自检已通过：清单与全部文件校验、三个模型加载、空白图运行。当前批准清单包含 {0} 个文件。",
                      report.assets.length,
                    )
                  : ui(
                      "未完成或失败的自检不代表所有检查项通过。下方仅为当前批准清单，不是逐项通过记录。",
                    )}
              </p>
              {report.probe?.result?.output && (
                <p>
                  {tf(
                    "引擎 {0} · 运行时 {1}",
                    report.probe.result.output.engineVersion,
                    report.probe.result.output.runtimeVersion,
                  )}
                </p>
              )}
              <></>
              <label className="transfer-field">
                <span>{ui("筛选能力包文件")}</span>
                <input
                  value={filter}
                  onChange={(e) => {
                    setFilter(e.target.value);
                    setOffset(0);
                  }}
                />
              </label>
              <p>
                {tf(
                  "匹配 {0} 个文件，当前显示 {1} 个。",
                  files.length,
                  Math.min(50, Math.max(0, files.length - offset)),
                )}
              </p>
              <ul className="ocr-asset-list">
                {files.slice(offset, offset + 50).map((asset) => (
                  <li key={asset.path}>
                    <code>{asset.path}</code>
                    <small>{tf("{0} 字节", asset.bytes)}</small>
                  </li>
                ))}
              </ul>
              <div className="settings-buttons">
                <button
                  className="button"
                  disabled={offset === 0}
                  onClick={() => setOffset((n) => Math.max(0, n - 50))}
                >
                  {ui("上一页文件")}
                </button>
                <button
                  className="button"
                  disabled={offset + 50 >= files.length}
                  onClick={() => setOffset((n) => n + 50)}
                >
                  {ui("下一页文件")}
                </button>
              </div>
            </>
          )}
        </>
      )}
    </details>
  );
}

function OcrHistory({ version }: { version?: string }) {
  const [open, setOpen] = useState(false),
    [rows, setRows] = useState<
      Array<{
        fileId: string;
        name: string;
        page?: number;
        state: string;
        error: string;
        updatedAt: number;
      }>
    >([]),
    [error, setError] = useState("");
  useEffect(() => {
    if (!open) return;
    let active = true;
    void api<typeof rows>("ocr.history")
      .then((v) => {
        if (active) {
          setRows(v);
          setError("");
        }
      })
      .catch((e) => {
        if (active) setError(message(e));
      });
    return () => {
      active = false;
    };
  }, [open, version]);
  return (
    <details
      className="ocr-diagnostics"
      onToggle={(e) => setOpen(e.currentTarget.open)}
    >
      <summary>{ui("识别任务历史")}</summary>
      {open && (
        <>
          <></>
          {error && <p role="alert">{error}</p>}

          {rows.map((r, i) => (
            <div className="setting-row" key={i}>
              <div>
                <strong>
                  {r.fileId === "@probe" ? ui("离线自检") : r.name}
                </strong>
                {r.page && <span> · {tf("第 {0} 页", r.page)}</span>}
                <p>
                  {stateLabel(r.state)} ·{" "}
                  {new Date(r.updatedAt).toLocaleString()}
                </p>
                {r.error && (
                  <p className="tag-form-error">{message(r.error)}</p>
                )}
              </div>
            </div>
          ))}
        </>
      )}
    </details>
  );
}
