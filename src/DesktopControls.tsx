import { listen } from "@tauri-apps/api/event";
import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type KeyboardEvent,
} from "react";
import { api, message } from "./api";
import { t as ui } from "./i18n";
import { Modal } from "./components";

type Choice = "cancel" | "background" | "exit";
export function useCloseChoice() {
  const pending = useRef<((choice: Choice) => void) | undefined>(undefined);
  const [visible, setVisible] = useState(false);
  const [remember, setRemember] = useState(false);
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState("");
  const savingRef = useRef(false);
  const answer = useCallback(async (choice: Choice, persist = false) => {
    if (savingRef.current) return;
    if (persist && choice !== "cancel") {
      savingRef.current = true;
      setSaving(true);
      setSaveError("");
      try {
        await api("settings.save", { key: "closeAction", value: choice });
      } catch (error) {
        setSaveError(message(error));
        return;
      } finally {
        savingRef.current = false;
        setSaving(false);
      }
    }
    const resolve = pending.current;
    pending.current = undefined;
    setVisible(false);
    resolve?.(choice);
  }, []);
  const choose = useCallback(async () => {
    const status = await api<Status>("desktop.status");
    if (status.closeAction === "background" || status.closeAction === "exit")
      return status.closeAction;
    setRemember(false);
    setSaveError("");
    return new Promise<Choice>((resolve) => {
      pending.current = resolve;
      setVisible(true);
    });
  }, []);
  const forceExit = useCallback(() => {
    if (!pending.current) return false;
    answer("exit");
    return true;
  }, [answer]);
  useEffect(
    () => () => {
      pending.current?.("cancel");
    },
    [],
  );
  return {
    choose,
    forceExit,
    dialog: visible ? (
      <Modal
        title={ui("关闭拾签")}
        onClose={() => void answer("cancel")}
        dismissDisabled={saving}
      >
        <div className="modal-content">
          <></>
          <></>
          <label className="desktop-remember-choice">
            <input
              type="checkbox"
              checked={remember}
              disabled={saving}
              onChange={(e) => setRemember(e.target.checked)}
            />
            <span>{ui("记住我的选择")}</span>
          </label>
          <></>
          {saveError && (
            <p role="alert" className="error">
              {saveError}
            </p>
          )}
          <div className="desktop-close-actions">
            <button
              className="button"
              disabled={saving}
              onClick={() => void answer("cancel")}
            >
              {ui("取消")}
            </button>
            <button
              className="button"
              disabled={saving}
              onClick={() => void answer("exit", remember)}
            >
              {ui("退出软件")}
            </button>
            <button
              className="button primary"
              disabled={saving}
              onClick={() => void answer("background", remember)}
            >
              {ui("后台运行")}
            </button>
          </div>
        </div>
      </Modal>
    ) : null,
  };
}

type Status = {
  shortcut: string;
  registered: boolean;
  error: string;
  backgroundAvailable: boolean;
  closeAction: "ask" | "background" | "exit";
};
export function PaletteShortcutSettings() {
  const [status, setStatus] = useState<Status>();
  const [recording, setRecording] = useState(false);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const lock = useRef(false);
  useEffect(() => {
    void api<Status>("desktop.status")
      .then(setStatus)
      .catch((e) => setError(message(e)));
  }, []);
  async function save(shortcut: string) {
    if (lock.current) return;
    lock.current = true;
    setPending(true);
    setError("");
    try {
      await api("desktop.shortcut.save", { shortcut });
      setStatus(await api<Status>("desktop.status"));
      setRecording(false);
    } catch (e) {
      setError(message(e));
    } finally {
      lock.current = false;
      setPending(false);
    }
  }
  function record(event: KeyboardEvent<HTMLInputElement>) {
    if (event.key === "Tab") return;
    event.preventDefault();
    event.stopPropagation();
    if (event.key === "Escape") {
      setRecording(false);
      event.currentTarget.blur();
      return;
    }
    if (event.repeat || ["Control", "Alt", "Shift", "Meta"].includes(event.key))
      return;
    const key = /^(Key[A-Z]|Digit[0-9])$/.test(event.code)
      ? event.code.replace(/^(Key|Digit)/, "")
      : /^F([1-9]|1[0-9]|2[0-4])$/.test(event.key)
        ? event.key
        : "";
    if (event.metaKey || (!event.ctrlKey && !event.altKey) || !key) {
      setError(ui("请按 Ctrl 或 Alt 加字母、数字或功能键"));
      return;
    }
    void save(
      [
        event.ctrlKey ? "Ctrl" : "",
        event.altKey ? "Alt" : "",
        event.shiftKey ? "Shift" : "",
        key,
      ]
        .filter(Boolean)
        .join("+"),
    );
  }
  return (
    <div className="setting-row desktop-shortcut-row">
      <div>
        <strong>{ui("标签浮窗开关快捷键")}</strong>
        <></>
        {(error || status?.error) && (
          <p role="alert" className="error">
            {error || (status?.error ? message(status.error) : "")}
          </p>
        )}
      </div>
      <div className="desktop-shortcut-controls">
        <input
          readOnly
          aria-label={ui("标签浮窗开关快捷键")}
          
          value={
            recording ? ui("请按新的组合键") : status?.shortcut || ui("未启用")
          }
          disabled={pending || !status}
          onFocus={() => {
            setRecording(true);
            setError("");
          }}
          onBlur={() => setRecording(false)}
          onKeyDown={record}
        />
        <></>
        <div className="desktop-shortcut-buttons">
          <button
            className="button"
            disabled={pending || !status}
            onClick={() => void save("Ctrl+Alt+T")}
          >
            {ui("恢复默认")}
          </button>
          <button
            className="button"
            disabled={pending || !status?.shortcut}
            onClick={() => void save("")}
          >
            {ui("停用快捷键")}
          </button>
        </div>
      </div>
    </div>
  );
}

export function CloseActionSettings() {
  const [mode, setMode] = useState<Status["closeAction"]>();
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  useEffect(() => {
    let disposed = false;
    const refresh = () =>
      void api<Status>("desktop.status")
        .then((status) => {
          if (!disposed) setMode(status.closeAction);
        })
        .catch((error) => {
          if (!disposed) setError(message(error));
        });
    refresh();
    const subscription = listen("library-changed", refresh);
    return () => {
      disposed = true;
      void subscription.then((stop) => stop());
    };
  }, []);
  async function reset() {
    setSaving(true);
    setError("");
    try {
      await api("settings.save", { key: "closeAction", value: "ask" });
      setMode("ask");
    } catch (e) {
      setError(message(e));
    } finally {
      setSaving(false);
    }
  }
  return (
    <div className="setting-row">
      <div>
        <strong>{ui("关闭主窗口时")}</strong>
        <p>
          {mode === "background"
            ? ui("已记住：后台运行")
            : mode === "exit"
              ? ui("已记住：退出软件")
              : ui("每次询问退出或后台运行")}
        </p>
        {error && (
          <p role="alert" className="error">
            {error}
          </p>
        )}
      </div>
      <button
        className="button"
        disabled={saving || !mode || mode === "ask"}
        onClick={() => void reset()}
      >
        {ui("恢复关闭时询问")}
      </button>
    </div>
  );
}
