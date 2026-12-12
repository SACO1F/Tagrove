import { useSettingsPolling } from "./SettingsPage";
import SquishSwitch from "./SquishSwitch";
import "./viewing-history.css";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, message, type LocalFile } from "./api";
import { t as ui, tf, currentLanguage } from "./i18n";
import { SettingsSection } from "./SettingsSection";
import { GlideSelect } from "./GlideSelect";
import { Modal } from "./components";

export interface ViewHistory {
  enabled: boolean;
  retentionDays: number;
  version: number;
  retainedFrom: number;
  ranges: { from: number; toExclusive: number | null }[];
  counts: { events: number; viewed: number };
  completeHistory: false;
}
let recording = false,
  recordingVersion = 0;
const subscribers = new Set<() => void>();
function update(value: ViewHistory) {
  const changed =
    recording !== value.enabled || recordingVersion !== value.version;
  recording = value.enabled;
  recordingVersion = value.version;
  if (changed) subscribers.forEach((f) => f());
}
/** One app-lifetime poll also enforces retention while idle; no document data leaves the app. */
export function useMemoryHistory() {
  useEffect(() => {
    let disposed = false;
    let timer: ReturnType<typeof setTimeout>;
    const refresh = () => {
      clearTimeout(timer);
      timer = setTimeout(
        () =>
          void api<ViewHistory>("memory.status")
            .then((v) => {
              if (!disposed) update(v);
            })
            .catch(() => {}),
        150,
      );
    };
    refresh();
    const interval = setInterval(refresh, 60000);
    const unlisten = listen("library-changed", refresh);
    return () => {
      disposed = true;
      clearTimeout(timer);
      clearInterval(interval);
      void unlisten.then((f) => f());
    };
  }, []);
}
export function ViewingBoundary({
  file,
  children,
}: {
  file: LocalFile;
  children: ReactNode;
}) {
  const root = useRef<HTMLDivElement>(null);
  useEffect(() => {
    let disposed = false,
      working = false,
      complete = false,
      token: string | null = null;
    const visible = () => {
      const host = root.current;
      if (
        !recording ||
        !host ||
        file.status !== "available" ||
        document.visibilityState !== "visible" ||
        !document.hasFocus() ||
        host.closest('[hidden],[inert],[aria-hidden="true"]')
      )
        return false;
      if (host.querySelector(".reader-message,.pdf-message")) return false;
      const content = host.querySelector<HTMLElement>(
        'iframe[data-view-ready="true"],.document-plain-text,.html-source,.office-paper,.office-sheet-scroll,.presentation-page,canvas,.image-content-stage img',
      );
      if (!content || content.closest('[hidden],[inert],[aria-hidden="true"]'))
        return false;
      if (
        content instanceof HTMLImageElement &&
        (!content.complete || !content.naturalWidth)
      )
        return false;
      const r = content.getBoundingClientRect();
      const x = (Math.max(0, r.left) + Math.min(innerWidth, r.right)) / 2,
        y = (Math.max(0, r.top) + Math.min(innerHeight, r.bottom)) / 2;
      if (
        r.width < 20 ||
        r.height < 20 ||
        r.bottom < 0 ||
        r.top >= innerHeight ||
        r.right < 0 ||
        r.left >= innerWidth
      )
        return false;
      const top = document.elementFromPoint(x, y);
      return !!top && host.contains(top);
    };
    const end = () => {
      const old = token;
      token = null;
      complete = false;
      if (old) void api("memory.view.end", { token: old }).catch(() => {});
    };
    const tick = async () => {
      if (disposed || working) return;
      if (!visible()) {
        end();
        return;
      }
      if (complete) return;
      working = true;
      try {
        if (!token) {
          const result = await api<{ token: string | null }>(
            "memory.view.begin",
            { id: file.id, revision: file.revision, identity: file.identity },
          );
          if (disposed || !visible()) {
            if (result.token)
              void api("memory.view.end", { token: result.token });
          } else token = result.token;
        } else {
          const result = await api<{ expired?: boolean; complete?: boolean }>(
            "memory.view.pulse",
            { token },
          );
          if (result.expired) token = null;
          if (result.complete) complete = true;
        }
      } catch {
        end();
      } finally {
        working = false;
      }
    };
    const reset = () => {
      end();
      void tick();
    };
    subscribers.add(reset);
    const interval = setInterval(() => void tick(), 500);
    window.addEventListener("blur", end);
    document.addEventListener("visibilitychange", end);
    void tick();
    return () => {
      disposed = true;
      clearInterval(interval);
      subscribers.delete(reset);
      window.removeEventListener("blur", end);
      document.removeEventListener("visibilitychange", end);
      end();
    };
  }, [file.id, file.revision, file.identity, file.status]);
  return (
    <div ref={root} className="viewing-boundary">
      {children}
    </div>
  );
}
export function ViewHistoryNotice({ history }: { history: ViewHistory }) {
  return (
    <div className="view-history-notice" role="status">
      <strong>{ui("查看记录范围")}</strong>
      <p>
        {tf(
          "显示时区：{0}",
          Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC",
        )}
      </p>
      <></>
      {!history.enabled && <></>}
      <p>
        {tf(
          "保留最近 {0} 天，当前有 {1} 条查看记录。",
          history.retentionDays,
          history.counts.viewed,
        )}
      </p>
      {history.ranges.length ? (
        <details>
          <summary>{tf("查看 {0} 段记录范围", history.ranges.length)}</summary>
          <ul>
            {history.ranges.map((r, i) => (
              <li key={i}>
                {new Date(r.from).toLocaleString(currentLanguage())} →{" "}
                {r.toExclusive === null
                  ? ui("至今")
                  : new Date(r.toExclusive).toLocaleString(currentLanguage())}
              </li>
            ))}
          </ul>
        </details>
      ) : (
        <></>
      )}
    </div>
  );
}
export function MemorySettings() {
  const settingsActivity = useSettingsPolling();
  const [status, setStatus] = useState<ViewHistory>();
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [confirm, setConfirm] = useState(false);
  const refresh = () =>
    !settingsActivity.current
      ? Promise.resolve()
      : api<ViewHistory>("memory.status")
          .then((s) => {
            setStatus(s);
            update(s);
          })
          .catch((e) => setError(message(e)));
  useEffect(() => {
    void refresh();
    const timer = setInterval(() => void refresh(), 10000);
    return () => clearInterval(timer);
  }, []);
  async function save(enabled: boolean, retentionDays: number) {
    if (!status) return;
    setBusy(true);
    setError("");
    try {
      const s = await api<ViewHistory>("memory.settings", {
        expectedVersion: status.version,
        enabled,
        retentionDays,
      });
      setStatus(s);
      update(s);
    } catch (e) {
      setError(message(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <SettingsSection title={ui("查看与使用记录")}>
      <></>
      <></>
      {status ? (
        <>
          <SquishSwitch
            ariaLabel={ui("记录查看与使用事件")}
            label={ui("记录查看与使用事件")}
            checked={status.enabled}
            disabled={busy}
            onChange={(value) => void save(value, status.retentionDays)}
          />
          <div className="memory-setting-row">
            <span>{ui("记录保留范围")}</span>
            <GlideSelect
              ariaLabel={ui("记录保留范围")}
              value={String(status.retentionDays)}
              disabled={busy}
              options={[30, 90, 365].map((n) => ({
                value: String(n),
                label: tf("最近 {0} 天", n),
              }))}
              onChange={(v) => void save(status.enabled, Number(v))}
            />
          </div>
          <ViewHistoryNotice history={status} />
          <button
            className="button"
            disabled={busy}
            onClick={() => setConfirm(true)}
          >
            {ui("清除查看与使用记录")}
          </button>
        </>
      ) : (
        <p role="status">{ui("正在加载记录设置…")}</p>
      )}
      {error && <p role="alert">{error}</p>}
      {confirm && (
        <Modal
          title={ui("清除查看与使用记录？")}
          onClose={() => !busy && setConfirm(false)}
          dismissDisabled={busy}
        >
          <div className="modal-content">
            <></>
            <div className="project-actions">
              <button
                className="button"
                disabled={busy}
                onClick={() => setConfirm(false)}
              >
                {ui("取消")}
              </button>
              <button
                className="button primary"
                disabled={busy}
                onClick={() =>
                  void (async () => {
                    if (!status) return;
                    setBusy(true);
                    try {
                      const s = await api<ViewHistory>("memory.clear", {
                        expectedVersion: status.version,
                      });
                      setStatus(s);
                      update(s);
                      setConfirm(false);
                    } catch (e) {
                      setError(message(e));
                    } finally {
                      setBusy(false);
                    }
                  })()
                }
              >
                {ui("确认清除记录")}
              </button>
            </div>
          </div>
        </Modal>
      )}
    </SettingsSection>
  );
}
