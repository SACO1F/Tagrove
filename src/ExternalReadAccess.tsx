import { useEffect, useId, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { Plug } from "lucide-react";
import { api, message } from "./api";
import { t as ui, msg, type UiCopy } from "./i18n";

type Status = { supported: boolean; active: boolean; otherActive: boolean };
type Connection = {
  protocolVersion: number;
  pipe: string;
  token: string;
  projectId: string;
};

export function ExternalReadAccess({
  projectId,
  blocked,
  ask,
}: {
  projectId: string;
  blocked: boolean;
  ask: (title: UiCopy, detail: UiCopy, confirm?: UiCopy) => Promise<boolean>;
}) {
  const [open, setOpen] = useState(false);
  const [status, setStatus] = useState<Status>();
  const [connection, setConnection] = useState<Connection>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [copied, setCopied] = useState(false);
  const working = useRef(false);
  const epoch = useRef(0);
  const mounted = useRef(false);
  const id = useId();

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      ++epoch.current;
    };
  }, []);
  useEffect(() => {
    if (!open) return;
    const refresh = async () => {
      if (working.current) return;
      const current = ++epoch.current;
      try {
        const next = await api<Status>("external.read.status", { projectId });
        if (current !== epoch.current) return;
        setStatus(next);
        if (!next.active) {
          setConnection(undefined);
          setCopied(false);
        }
      } catch (problem) {
        if (current === epoch.current) setError(message(problem));
      }
    };
    void refresh();
    const unlisten = listen("library-changed", refresh).catch(() => undefined);
    return () => {
      ++epoch.current;
      void unlisten.then((stop) => stop?.());
    };
  }, [open, projectId]);

  async function change(grant: boolean) {
    if (working.current || blocked) return;
    working.current = true;
    ++epoch.current;
    setBusy(true);
    setError("");
    setCopied(false);
    try {
      if (
        grant &&
        !(await ask(
          msg("开放此项目供外部读取？"),
          msg(
            "持有连接凭据的本机客户端可读取此项目的资料摘要、引用和目标。开放此项目会替换此前的授权。",
          ),
          msg("开放只读连接"),
        ))
      )
        return;
      if (!mounted.current) return;
      if (grant) {
        const next = await api<Connection>("external.read.grant", {
          projectId,
        });
        if (!mounted.current) return;
        setConnection(next);
        setStatus({ supported: true, active: true, otherActive: false });
      } else {
        const next = await api<Status>("external.read.revoke", { projectId });
        if (!mounted.current) return;
        setConnection(undefined);
        setStatus(next);
      }
    } catch (problem) {
      if (mounted.current) setError(message(problem));
    } finally {
      working.current = false;
      if (mounted.current) setBusy(false);
    }
  }

  const credentials = connection && JSON.stringify(connection);
  return (
    <section className="project-external" aria-label={ui("外部只读访问")}>
      <button
        type="button"
        className="button"
        aria-expanded={open}
        aria-controls={open ? id : undefined}
        disabled={busy}
        onClick={() => {
          setOpen(!open);
          setStatus(undefined);
          setConnection(undefined);
          setCopied(false);
          setError("");
        }}
      >
        <Plug size={15} aria-hidden="true" />
        {ui("外部只读访问")}
      </button>
      {open && (
        <div id={id} className="project-external-panel" aria-busy={busy}>
          {error && (
            <p className="board-error" role="alert">
              {error}
            </p>
          )}
          {!status && !error && (
            <p className="project-muted" role="status">
              {ui("正在读取连接状态…")}
            </p>
          )}
          {status?.supported === false && (
            <></>
          )}
          {status?.supported && (
            <>
              <p role="status">
                {status.active
                  ? ui("此项目已开放只读访问。")
                  : status.otherActive
                    ? ui("当前只读授权属于另一个项目。")
                    : ui("此项目尚未开放。")}
              </p>
              <></>
              <div className="project-actions">
                <button
                  type="button"
                  className="button"
                  disabled={busy || blocked}
                  onClick={() => void change(true)}
                >
                  {status.active ? ui("重新生成凭据") : ui("开放只读连接")}
                </button>
                {status.active && (
                  <button
                    type="button"
                    className="button"
                    disabled={busy}
                    onClick={() => void change(false)}
                  >
                    {ui("撤销只读授权")}
                  </button>
                )}
              </div>
            </>
          )}
          {credentials && (
            <>
              <label>
                {ui("连接凭据")}
                <textarea
                  readOnly
                  rows={3}
                  value={credentials}
                  spellCheck={false}
                  onFocus={(event) => event.currentTarget.select()}
                />
              </label>
              <></>
              <button
                type="button"
                className="button"
                disabled={busy}
                onClick={async () => {
                  try {
                    await navigator.clipboard.writeText(credentials);
                    if (mounted.current) setCopied(true);
                  } catch {
                    setError(ui("无法复制，请在凭据框中手动复制。"));
                  }
                }}
              >
                {ui("复制凭据")}
              </button>
              {copied && <p role="status">{ui("已复制连接凭据")}</p>}
            </>
          )}
        </div>
      )}
    </section>
  );
}
