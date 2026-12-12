import { useEffect, useRef, useState } from "react";
import { api, message } from "./api";
import { t as ui, tf } from "./i18n";

type Region = {
  id: string;
  fileId: string | null;
  note: string;
  version: number;
  validity: string;
  body: { kind: string };
};
type Result = {
  sessionId: string;
  totalCandidates: number;
  results: { referenceId: string }[];
};
export function RegionSearch({
  projectId,
  regions,
  blocked,
  onLocate,
  nameFor,
}: {
  projectId: string;
  regions: Region[];
  blocked: boolean;
  onLocate: (id: string) => Promise<void>;
  nameFor: (id: string | null) => string;
}) {
  const [selected, setSelected] = useState<string[]>([]),
    [text, setText] = useState("");
  const [busy, setBusy] = useState(false),
    [error, setError] = useState(""),
    [result, setResult] = useState<Result>();
  const epoch = useRef(0),
    lock = useRef(false);
  const availableKey = JSON.stringify(
    regions
      .filter((r) => r.body.kind === "image" && r.validity === "current")
      .map((r) => r.id),
  );
  useEffect(() => {
    const available = new Set<string>(JSON.parse(availableKey));
    setSelected((ids) => ids.filter((id) => available.has(id)));
  }, [availableKey]);
  const key = JSON.stringify([
    projectId,
    regions.map((r) => [r.id, r.version, r.validity]),
    selected,
    text,
  ]);
  const current = useRef(key);
  current.current = key;
  useEffect(() => {
    epoch.current++;
    setResult(undefined);
    void api("visual.regions.cancel").catch(() => {});
    return () => {
      epoch.current++;
      void api("visual.regions.cancel").catch(() => {});
    };
  }, [key]);
  useEffect(() => {
    setSelected([]);
    setError("");
  }, [projectId]);
  async function search() {
    if (lock.current) return;
    lock.current = true;
    setBusy(true);
    setError("");
    setResult(undefined);
    const token = epoch.current,
      started = current.current;
    try {
      const value = await api<Result>("visual.regions.query", {
        projectId,
        referenceIds: selected,
        text,
        limit: 5,
      });
      if (token === epoch.current && started === current.current)
        setResult(value);
    } catch (e) {
      if (token === epoch.current) setError(message(e));
    } finally {
      lock.current = false;
      setBusy(false);
    }
  }
  const eligible = regions.filter(
    (r) => r.body.kind === "image" && r.validity === "current",
  );
  return (
    <details className="region-search">
      <summary>{ui("查找已保存的图片区域 · 实验")}</summary>
      <></>
      {!eligible.length && (
        <></>
      )}
      <fieldset disabled={busy || blocked}>
        <legend>{ui("查询区域")}</legend>
        {eligible.map((r, i) => (
          <label className="region-choice" key={r.id}>
            <input
              type="checkbox"
              checked={selected.includes(r.id)}
              onChange={(e) =>
                setSelected((ids) =>
                  e.target.checked
                    ? [...ids, r.id]
                    : ids.filter((id) => id !== r.id),
                )
              }
            />
            <span>
              {tf("区域 {0}", i + 1)} · {nameFor(r.fileId)}
              {r.note ? ` · ${r.note}` : ""}
            </span>
          </label>
        ))}
      </fieldset>
      <form
        className="region-actions"
        onSubmit={(e) => {
          e.preventDefault();
          void search();
        }}
      >
        <label>
          {ui("区域画面描述")}
          <input
            className="search-focus"
            value={text}
            maxLength={256}
            disabled={busy || blocked}
            onChange={(e) => setText(e.target.value)}
          />
        </label>
        <button
          className="button primary"
          disabled={
            busy ||
            blocked ||
            !selected.length ||
            selected.length > 50 ||
            !text.trim()
          }
        >
          {ui("查找所选区域")}
        </button>
        {busy && (
          <button
            type="button"
            className="button quiet"
            onClick={() => {
              epoch.current++;
              setResult(undefined);
              void api("visual.regions.cancel").catch((e) =>
                setError(message(e)),
              );
            }}
          >
            {ui("取消查询")}
          </button>
        )}
      </form>
      {busy && <p role="status">{ui("正在本机查询区域，首次编码需要等待…")}</p>}
      {error && <p role="alert">{error}</p>}
      {result && (
        <>
          <p role="status">
            {tf(
              "已查询 {0} 个区域 · 显示前 {1} 个候选",
              result.totalCandidates,
              result.results.length,
            )}
          </p>
          <ol>
            {result.results.map((hit) => {
              const region = regions.find((r) => r.id === hit.referenceId);
              return (
                <li key={hit.referenceId}>
                  <button
                    type="button"
                    className="button quiet"
                    disabled={busy || blocked}
                    onClick={async () => {
                      const token = epoch.current;
                      try {
                        await api("visual.regions.resolve", {
                          sessionId: result.sessionId,
                          referenceId: hit.referenceId,
                        });
                        if (token === epoch.current)
                          await onLocate(hit.referenceId);
                      } catch (e) {
                        if (token === epoch.current) {
                          setError(message(e));
                          setResult(undefined);
                        }
                      }
                    }}
                  >
                    {ui("查看保存区域")} · {nameFor(region?.fileId ?? null)}
                    {region?.note ? ` · ${region.note}` : ""}
                  </button>
                </li>
              );
            })}
          </ol>
        </>
      )}
    </details>
  );
}
