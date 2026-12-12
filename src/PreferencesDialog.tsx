import { GlideSelect } from "./GlideSelect";
import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { api, message } from "./api";
import { Modal } from "./components";
import { t as ui, tf } from "./i18n";
import "./preferences.css";
export type PreferenceTarget =
  | { kind: "file"; fileId: string; revision: string; identity: string }
  | {
      kind: "imageReference";
      referenceId: string;
      referenceVersion: number;
      body: {
        kind: "image";
        source: { fileId: string; revision: string; identity: string };
        rect: { x: number; y: number; width: number; height: number };
      };
    };
type Item = {
  fileName?: string | null;
  scene: string;
  dimension: string;
  target: PreferenceTarget;
  decision: "liked" | "unsuitable" | null;
  note: string;
  version: number;
  sourceStatus: string;
};
type Page = { items: Item[]; scopeVersion: number; nextCursor: unknown };
const dimensions = [
  ["overall", "整体"],
  ["space", "空间组织"],
  ["shelter", "遮蔽"],
  ["materials", "材料"],
  ["conditions", "适用条件"],
];
const statuses: Record<string, string> = {
  current: "当前有效",
  stale: "待核对",
  missing: "来源缺失",
  unavailable: "暂时无法核验",
};
export function PreferencesDialog({
  project,
  fileId,
  target,
  name,
  onClose,
}: {
  project?: { id: string; name: string; state: string };
  fileId?: string;
  target?: PreferenceTarget;
  name?: string;
  onClose: () => void;
}) {
  const [scope, setScope] = useState(project ? "project" : "library"),
    [page, setPage] = useState<Page>(),
    [cursor, setCursor] = useState<unknown>(),
    [refresh, setRefresh] = useState(0),
    [filterScene, setFilterScene] = useState(""),
    [filterDimension, setFilterDimension] = useState(""),
    [filters, setFilters] = useState<{ scene?: string; dimension?: string }>(
      {},
    ),
    [scene, setScene] = useState(""),
    [dimension, setDimension] = useState("overall"),
    [seed, setSeed] = useState(target),
    [title, setTitle] = useState(name ?? ""),
    [editor, setEditor] = useState<Item & { scopeVersion: number }>(),
    [decision, setDecision] = useState("liked"),
    [note, setNote] = useState(""),
    [error, setError] = useState(""),
    [notice, setNotice] = useState(""),
    [busy, setBusy] = useState(false),
    [loading, setLoading] = useState(true),
    [reset, setReset] = useState<{ count: number; scopeVersion: number; previewToken: string }>();
  const lock = useRef(false);
  const scopeArgs = {
    scope,
    ...(scope === "project" ? { projectId: project?.id } : {}),
  };
  const readOnly = scope === "project" && project?.state === "archived";
  useEffect(() => {
    if (!fileId) return;
    let current = true;
    void api<{ name: string; target: PreferenceTarget }>("preferences.target", {
      fileId,
    }).then(
      (r) => {
        if (current) {
          setSeed(r.target);
          setTitle(r.name);
        }
      },
      (e) => {
        if (current) setError(message(e));
      },
    );
    return () => {
      current = false;
    };
  }, [fileId]);
  useEffect(() => {
    let current = true;
    setLoading(true);
    setPage(undefined);
    void api<Page>("preferences.list", {
      ...scopeArgs,
      ...filters,
      cursor,
    }).then(
      (r) => {
        if (current) {
          setPage(r);
          setLoading(false);
        }
      },
      (e) => {
        if (current) {
          setError(message(e));
          setLoading(false);
        }
      },
    );
    return () => {
      current = false;
    };
  }, [scope, project?.id, cursor, refresh, filters]);
  async function work(fn: () => Promise<void>) {
    if (lock.current) return;
    lock.current = true;
    setBusy(true);
    setError("");
    setNotice("");
    try {
      await fn();
    } catch (e) {
      setReset(undefined);
      setError(message(e));
    } finally {
      lock.current = false;
      setBusy(false);
    }
  }
  function edit(item: Item, sv: number) {
    setEditor({ ...item, scopeVersion: sv });
    setDecision(item.decision ?? "liked");
    setNote(item.note);
    setReset(undefined);
  }
  function reload() {
    setReset(undefined);
    setCursor(undefined);
    setRefresh((n) => n + 1);
  }
  return createPortal(
    <Modal
      title={ui("显式偏好")}
      wide
      dismissDisabled={busy || !!editor}
      onClose={onClose}
      className="preferences-modal"
    >
      <div className="modal-content preferences-content" aria-busy={busy || loading}>
        <></>
        <label>
          {ui("反馈范围")}
          <GlideSelect
            ariaLabel={ui("反馈范围")}
            disabled={busy || !!editor}
            value={scope}
            onChange={(value) => {
              setScope(value);
              setCursor(undefined);
              setReset(undefined);
              setError("");
              setNotice("");
            }}
            options={[
              { value: "library", label: ui("全库偏好") },
              ...(project
                ? [
                    {
                      value: "project",
                      label: tf("项目偏好：{0}", project.name),
                    },
                  ]
                : []),
            ]}
          />
        </label>
        {readOnly && <p role="status">{ui("归档项目仅可回看偏好。")}</p>}
        {error && (
          <p role="alert" className="error">
            {error}
          </p>
        )}
        {notice && <p role="status">{notice}</p>}
        {editor ? (
          <form
            className="preference-editor"
            onSubmit={(e) => {
              e.preventDefault();
              void work(async () => {
                await api("preferences.put", {
                  ...scopeArgs,
                  scene: editor.scene,
                  dimension: editor.dimension,
                  target: editor.target,
                  decision,
                  note,
                  expectedVersion: editor.version,
                  expectedScopeVersion: editor.scopeVersion,
                });
                setEditor(undefined);
                setNotice(ui("偏好已保存"));
                reload();
              });
            }}
          >
            <h3>{ui("编辑偏好")}</h3>
            <p className="muted">
              {editor.fileName ?? ui("来源缺失")} ·{" "}
              {ui(editor.target.kind === "file" ? "整份资料" : "图像区域")}
            </p>
            <p>
              {editor.scene} ·{" "}
              {ui(
                dimensions.find((d) => d[0] === editor.dimension)?.[1] ??
                  editor.dimension,
              )}
            </p>
            <label>
              {ui("判断")}
              <GlideSelect
                ariaLabel={ui("判断")}
                value={decision}
                disabled={busy || readOnly}
                onChange={setDecision}
                options={[
                  { value: "liked", label: ui("喜欢") },
                  { value: "unsuitable", label: ui("不适合") },
                ]}
              />
            </label>
            <label>
              {ui("理由（可选）")}
              <textarea
                rows={3}
                value={note}
                disabled={busy || readOnly}
                onChange={(e) => setNote(e.target.value)}
              />
            </label>
            <></>
            <div className="preference-actions">
              <button
                className="button primary"
                disabled={
                  busy ||
                  readOnly ||
                  editor.sourceStatus !== "current" ||
                  new TextEncoder().encode(note).length > 4096
                }
              >
                {ui("保存偏好")}
              </button>
              <button
                type="button"
                className="button"
                disabled={busy}
                onClick={() => {
                  setEditor(undefined);
                  setError("");
                }}
              >
                {ui("取消编辑")}
              </button>
            </div>
          </form>
        ) : (
          <>
            {seed && (
              <form
                className="preference-editor"
                onSubmit={(e) => {
                  e.preventDefault();
                  void work(async () => {
                    const r = await api<{
                      scopeVersion: number;
                      feedback: {
                        decision: Item["decision"];
                        note: string;
                        version: number;
                      } | null;
                      sourceStatus: string;
                    }>("preferences.get", {
                      ...scopeArgs,
                      scene,
                      dimension,
                      target: seed,
                    });
                    edit(
                      {
                        scene: scene.trim(),
                        dimension,
                        target: seed,
                        fileName: title || ui("图像区域"),
                        decision: r.feedback?.decision ?? null,
                        note: r.feedback?.note ?? "",
                        version: r.feedback?.version ?? 0,
                        sourceStatus: r.sourceStatus,
                      },
                      r.scopeVersion,
                    );
                  });
                }}
              >
                <h3>{title || ui("图像区域")}</h3>
                <div className="preference-fields">
                  <label>
                    {ui("反馈场景")}
                    <input
                      required
                      maxLength={128}
                      value={scene}
                      disabled={busy || readOnly}
                      onChange={(e) => setScene(e.target.value)}
                      placeholder={ui("例如：展馆入口")}
                    />
                  </label>
                  <label>
                    {ui("评价维度")}
                    <GlideSelect
                      ariaLabel={ui("评价维度")}
                      value={dimension}
                      disabled={busy || readOnly}
                      onChange={setDimension}
                      options={dimensions.map(([value, label]) => ({
                        value,
                        label: ui(label),
                      }))}
                    />
                  </label>
                </div>
                <button
                  className="button"
                  disabled={
                    busy ||
                    readOnly ||
                    !scene.trim() ||
                    Array.from(scene.trim()).length > 64
                  }
                >
                  {ui("开始评价")}
                </button>
              </form>
            )}
            <div className="preference-actions">
              <h3>{ui("已记录偏好")}</h3>
              <button
                className="button"
                disabled={busy || loading}
                onClick={reload}
              >
                {ui("刷新")}
              </button>
            </div>
            <form
              className="preference-fields"
              onSubmit={(e) => {
                e.preventDefault();
                setCursor(undefined);
                setFilters({
                  scene: filterScene.trim() || undefined,
                  dimension: filterDimension || undefined,
                });
              }}
            >
              <label>
                {ui("筛选场景")}
                <input
                  value={filterScene}
                  maxLength={128}
                  onChange={(e) => setFilterScene(e.target.value)}
                  disabled={busy}
                />
              </label>
              <label>
                {ui("评价维度")}
                <GlideSelect
                  ariaLabel={ui("筛选评价维度")}
                  value={filterDimension}
                  disabled={busy}
                  onChange={setFilterDimension}
                  options={[
                    { value: "", label: ui("全部维度") },
                    ...dimensions.map(([value, label]) => ({
                      value,
                      label: ui(label),
                    })),
                  ]}
                />
              </label>
              <button
                className="button"
                disabled={busy || Array.from(filterScene.trim()).length > 64}
              >
                {ui("筛选偏好")}
              </button>
            </form>
            {loading ? (
              <p role="status">{ui("正在加载…")}</p>
            ) : !page?.items.length ? (
              <></>
            ) : (
              <ul className="preference-list">
                {page.items.map((item) => (
                  <li
                    key={JSON.stringify([
                      item.scene,
                      item.dimension,
                      item.target,
                    ])}
                  >
                    <div>
                      <strong>{item.scene}</strong>
                      <span>
                        {ui(
                          dimensions.find(
                            (d) => d[0] === item.dimension,
                          )?.[1] ?? item.dimension,
                        )}{" "}
                        ·{" "}
                        {ui(
                          item.decision === "liked"
                            ? "喜欢"
                            : item.decision === "unsuitable"
                              ? "不适合"
                              : "已清除",
                        )}{" "}
                        · {ui(statuses[item.sourceStatus] ?? "待核对")}
                      </span>
                      <small>
                        {item.fileName ?? ui("来源缺失")} ·{" "}
                        {ui(
                          item.target.kind === "file" ? "整份资料" : "图像区域",
                        )}
                      </small>
                      {item.note && <p>{item.note}</p>}
                    </div>
                    <div className="preference-actions">
                      <button
                        className="button"
                        disabled={busy || readOnly}
                        onClick={() => edit(item, page.scopeVersion)}
                      >
                        {ui("编辑偏好")}
                      </button>
                      {item.decision && (
                        <button
                          className="button"
                          disabled={busy || readOnly}
                          onClick={() =>
                            void work(async () => {
                              await api("preferences.clear", {
                                ...scopeArgs,
                                scene: item.scene,
                                dimension: item.dimension,
                                target: item.target,
                                expectedVersion: item.version,
                                expectedScopeVersion: page.scopeVersion,
                              });
                              setNotice(ui("判断和理由已清除"));
                              reload();
                            })
                          }
                        >
                          {ui("清除判断")}
                        </button>
                      )}
                    </div>
                  </li>
                ))}
              </ul>
            )}
            <div className="preference-actions">
              <button
                className="button"
                disabled={busy || loading || !cursor}
                onClick={() => setCursor(undefined)}
              >
                {ui("返回首页")}
              </button>
              <button
                className="button"
                disabled={busy || loading || !page?.nextCursor}
                onClick={() => setCursor(page?.nextCursor)}
              >
                {ui("下一页")}
              </button>
            </div>
            <section className="preference-reset">
              <h3>{ui("重置此范围")}</h3>
              <></>
              {reset ? (
                <>
                  <p>
                    {tf(
                      "将清除 {0} 条有效判断。确认前取消不会修改资料。",
                      reset.count,
                    )}
                  </p>
                  <div className="preference-actions">
                    <button
                      className="button danger"
                      disabled={busy || readOnly}
                      onClick={() =>
                        void work(async () => {
                          const r = await api<{ count: number }>(
                            "preferences.reset",
                            {
                              ...scopeArgs,
                              expectedScopeVersion: reset.scopeVersion,
                              expectedPreviewToken: reset.previewToken,
                            },
                          );
                          setReset(undefined);
                          setNotice(tf("已清除 {0} 条判断", r.count));
                          reload();
                        })
                      }
                    >
                      {ui("确认重置此范围")}
                    </button>
                    <button
                      className="button"
                      disabled={busy}
                      onClick={() => setReset(undefined)}
                    >
                      {ui("取消")}
                    </button>
                  </div>
                </>
              ) : (
                <button
                  className="button"
                  disabled={busy || loading || readOnly}
                  onClick={() =>
                    void work(async () =>
                      setReset(
                        await api("preferences.resetPreview", scopeArgs),
                      ),
                    )
                  }
                >
                  {ui("预览重置")}
                </button>
              )}
            </section>
          </>
        )}
        <div className="preference-actions">
          <button
            className="button"
            disabled={busy || !!editor}
            onClick={onClose}
          >
            {ui("关闭")}
          </button>
        </div>
      </div>
    </Modal>,
    document.body,
  );
}
