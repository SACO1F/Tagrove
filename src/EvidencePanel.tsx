import { createPortal } from "react-dom";
import { Modal } from "./components";
import { useEffect, useRef, useState } from "react";
import { api, message } from "./api";
import { t as ui, tf, currentLanguage } from "./i18n";
import type { AnchorSource, ContentAnchor } from "./search/anchors";
import type { ProjectMemberDetail } from "./projects";
import { GlideSelect } from "./GlideSelect";
import "./evidence.css";
import { RegionSearch } from "./RegionSearch";
type Rect = { x: number; y: number; width: number; height: number };
type Body =
  | { kind: "text"; anchor: ContentAnchor }
  | {
      kind: "image";
      source: Pick<AnchorSource, "fileId" | "revision" | "identity">;
      rect: Rect;
    };
type Ref = {
  id: string;
  fileId: string | null;
  body: Body;
  note: string;
  version: number;
  validity: string;
  createdAt: number;
  quoteHash: string;
};
type Operation = {
  id: string;
  entityId: string;
  version: number;
  kind: string;
  createdAt: number;
  canUndo: boolean;
  snapshot: { before: unknown; after: unknown };
};
type Doc =
  | { kind: "text"; source: AnchorSource; body: string }
  | {
      kind: "image";
      source: Pick<AnchorSource, "fileId" | "revision" | "identity">;
    };
const whole: Rect = { x: 0, y: 0, width: 1, height: 1 };
export function EvidencePanel({
  projectId,
  projectName,
  members,
  blocked,
  refresh,
  onRead,
  onDirty,
}: {
  projectId: string;
  projectName: string;
  members: ProjectMemberDetail[];
  blocked: boolean;
  refresh: () => Promise<void>;
  onRead: (id: string, anchor?: ContentAnchor) => void;
  onDirty: (dirty: boolean) => void;
}) {
  const [open, setOpen] = useState(false),
    [refs, setRefs] = useState<Ref[]>([]),
    [total, setTotal] = useState(0),
    [offset, setOffset] = useState(0),
    [ops, setOps] = useState<Operation[]>([]),
    [opOffset, setOpOffset] = useState(0),
    [moreOps, setMoreOps] = useState(false);
  const [inspecting, setInspecting] = useState(false);
  const [fileId, setFileId] = useState(""),
    [doc, setDoc] = useState<Doc>(),
    [data, setData] = useState(""),
    [note, setNote] = useState(""),
    [start, setStart] = useState(0),
    [end, setEnd] = useState(0),
    [rect, setRect] = useState<Rect>(whole),
    [busy, setBusy] = useState(false),
    [error, setError] = useState(""),
    [notice, setNotice] = useState("");
  const [editing, setEditing] = useState<Ref>(),
    [editNote, setEditNote] = useState(""),
    [confirm, setConfirm] = useState<
      { kind: "undo"; op: Operation } | { kind: "delete"; ref: Ref }
    >();
  useEffect(() => {
    onDirty((!!doc && !inspecting) || !!editing || !!note);
    return () => onDirty(false);
  }, [doc, editing, note, inspecting, onDirty]);
  const selection = useRef<HTMLPreElement>(null),
    drag = useRef<{ x: number; y: number } | undefined>(undefined),
    epoch = useRef(0),
    request = useRef(0),
    lock = useRef(false);
  async function load() {
    const n = ++epoch.current;
    try {
      const [a, b] = await Promise.all([
        api<{ refs: Ref[]; total: number }>("evidence.list", {
          projectId,
          offset,
        }),
        api<{ operations: Operation[]; hasMore: boolean }>("operations.list", {
          projectId,
          offset: opOffset,
        }),
      ]);
      if (n === epoch.current) {
        setRefs(a.refs);
        setTotal(a.total);
        setOps(b.operations);
        setMoreOps(b.hasMore);
      }
    } catch (e) {
      if (n === epoch.current) setError(message(e));
    }
  }
  useEffect(() => {
    if (open) void load();
    return () => {
      epoch.current++;
    };
  }, [projectId, open, offset, opOffset, members]);
  useEffect(() => {
    setDoc(undefined);
    setFileId("");
    setConfirm(undefined);
    setEditing(undefined);
    setNote("");
    setOffset(0);
    setOpOffset(0);
    request.current++;
  }, [projectId]);
  async function work(fn: () => Promise<void>) {
    if (lock.current) return;
    lock.current = true;
    setBusy(true);
    setError("");
    setNotice("");
    try {
      await fn();
      await refresh();
      await load();
    } catch (e) {
      setError(message(e));
    } finally {
      setBusy(false);
      lock.current = false;
    }
  }
  async function choose(id: string, saved?: Ref) {
    const n = ++request.current;
    setInspecting(!!saved);
    setFileId(id);
    setDoc(undefined);
    setData("");
    setError("");
    setStart(0);
    setEnd(0);
    setRect(whole);
    try {
      const d = await api<Doc>("evidence.document", { fileId: id });
      if (saved) {
        const source =
          saved.body.kind === "text"
            ? saved.body.anchor.source
            : saved.body.source;
        if (
          source.revision !== d.source.revision ||
          source.identity !== d.source.identity
        )
          throw new Error(ui("来源修订已变化，请刷新后重新核对。"));
      }
      const preview =
        d.kind === "image"
          ? await api<{ data: string }>("preview", { id, large: true })
          : undefined;
      if (n !== request.current) return;
      setDoc(d);
      setData(preview?.data ? `data:image/png;base64,${preview.data}` : "");
      if (saved?.body.kind === "image") setRect(saved.body.rect);
    } catch (e) {
      if (n === request.current) setError(message(e));
    }
  }
  function selected() {
    const node = selection.current,
      s = window.getSelection();
    if (!node || !s?.rangeCount) return;
    const r = s.getRangeAt(0);
    if (!node.contains(r.startContainer) || !node.contains(r.endContainer))
      return;
    const prefix = r.cloneRange();
    prefix.selectNodeContents(node);
    prefix.setEnd(r.startContainer, r.startOffset);
    setStart(Array.from(prefix.toString()).length);
    setEnd(Array.from(prefix.toString() + r.toString()).length);
  }
  const disabled = blocked || busy;
  return (
    <section className="evidence-panel" aria-label={ui("引用与操作")}>
      <button
        type="button"
        className="button"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        {ui("引用与操作")}
      </button>
      {open && (
        <>
          <></>
          {error && !confirm && <p role="alert">{error}</p>}
          {notice && <p role="status">{notice}</p>}
          <div className="evidence-editor">
            <h3>{ui(inspecting ? "查看保存区域" : "新建引用")}</h3>
            <GlideSelect
              ariaLabel={ui("引用来源资料")}
              value={fileId}
              options={[
                { value: "", label: ui("选择当前页项目成员") },
                ...members
                  .filter((m) => !m.removed && m.fileStatus === "available")
                  .map((m) => ({ value: m.fileId, label: m.name })),
              ]}
              onChange={(v) => void choose(v)}
              disabled={disabled}
            />
            {fileId && (
              <button
                type="button"
                className="button"
                disabled={busy}
                onClick={() => {
                  request.current++;
                  setDoc(undefined);
                  setInspecting(false);
                  setFileId("");
                  setNote("");
                }}
              >
                {ui(inspecting ? "关闭区域查看" : "取消新建引用")}
              </button>
            )}
            {doc?.kind === "text" && (
              <>
                <></>
                <pre
                  className="evidence-text"
                  ref={selection}
                  tabIndex={0}
                  onMouseUp={selected}
                  onKeyUp={selected}
                >
                  {doc.body}
                </pre>
                <div className="evidence-coordinates">
                  <label>
                    {ui("起始字符")}
                    <input
                      type="number"
                      min={0}
                      max={Array.from(doc.body).length}
                      value={start}
                      onChange={(e) => setStart(Number(e.target.value))}
                    />
                  </label>
                  <label>
                    {ui("结束字符")}
                    <input
                      type="number"
                      min={0}
                      max={Array.from(doc.body).length}
                      value={end}
                      onChange={(e) => setEnd(Number(e.target.value))}
                    />
                  </label>
                </div>
                <blockquote className="evidence-quote">
                  {Array.from(doc.body).slice(start, end).join("")}
                </blockquote>
              </>
            )}
            {doc?.kind === "image" && data && (
              <>
                <p className="muted">
                  {inspecting
                    ? ui(
                        "正在查看已保存区域，图中边框和下方坐标为保存时的记录。",
                      )
                    : ui("在图片上拖动选择区域，或填写 0～1 的归一化坐标。")}
                </p>
                <div
                  className="evidence-image"
                  onPointerDown={(e) => {
                    if (disabled || inspecting) return;
                    const r = e.currentTarget.getBoundingClientRect();
                    drag.current = {
                      x: (e.clientX - r.x) / r.width,
                      y: (e.clientY - r.y) / r.height,
                    };
                    e.currentTarget.setPointerCapture(e.pointerId);
                  }}
                  onPointerMove={(e) => {
                    if (!drag.current || inspecting) return;
                    const r = e.currentTarget.getBoundingClientRect(),
                      x = Math.max(0, Math.min(1, (e.clientX - r.x) / r.width)),
                      y = Math.max(
                        0,
                        Math.min(1, (e.clientY - r.y) / r.height),
                      );
                    setRect({
                      x: Math.min(x, drag.current.x),
                      y: Math.min(y, drag.current.y),
                      width: Math.abs(x - drag.current.x),
                      height: Math.abs(y - drag.current.y),
                    });
                  }}
                  onPointerUp={() => {
                    drag.current = undefined;
                  }}
                  onPointerCancel={() => {
                    drag.current = undefined;
                  }}
                >
                  <img src={data} alt={ui("选择引用区域")} draggable={false} />
                  <span
                    className="evidence-region"
                    style={{
                      left: `${rect.x * 100}%`,
                      top: `${rect.y * 100}%`,
                      width: `${rect.width * 100}%`,
                      height: `${rect.height * 100}%`,
                    }}
                  />
                </div>
                <div className="evidence-coordinates">
                  {(["x", "y", "width", "height"] as const).map((k) => (
                    <label key={k}>
                      {ui(
                        (
                          {
                            x: "区域横坐标",
                            y: "区域纵坐标",
                            width: "区域宽度",
                            height: "区域高度",
                          } as const
                        )[k],
                      )}
                      <input
                        type="number"
                        min={0}
                        max={1}
                        step={0.01}
                        disabled={inspecting}
                        value={rect[k]}
                        onChange={(e) =>
                          setRect({ ...rect, [k]: Number(e.target.value) })
                        }
                      />
                    </label>
                  ))}
                </div>
              </>
            )}
            {doc && !inspecting && (
              <>
                <label>
                  {ui("引用说明")}
                  <textarea
                    aria-label={ui("引用说明")}
                    value={note}
                    maxLength={16384}
                    onChange={(e) => setNote(e.target.value)}
                  />
                </label>
                <button
                  type="button"
                  className="button primary"
                  disabled={disabled || (doc.kind === "text" && end <= start)}
                  onClick={() =>
                    void work(async () => {
                      let body: Body;
                      if (doc.kind === "text") {
                        const r = await api<{ anchor: ContentAnchor }>(
                          "content.anchor.create",
                          {
                            source: doc.source,
                            range: { start, end },
                            coordinate: "unicodeScalar",
                            quote: Array.from(doc.body)
                              .slice(start, end)
                              .join(""),
                          },
                        );
                        body = { kind: "text", anchor: r.anchor };
                      } else body = { kind: "image", source: doc.source, rect };
                      await api("evidence.create", { projectId, body, note });
                      setNotice(ui("引用已保存"));
                      setDoc(undefined);
                      setFileId("");
                      setNote("");
                    })
                  }
                >
                  {ui("保存引用")}
                </button>
              </>
            )}
          </div>
          <h3>
            {ui("已保存引用")} · {total}
          </h3>
          <RegionSearch
            projectId={projectId}
            regions={refs}
            blocked={disabled}
            nameFor={(id) =>
              members.find((m) => m.fileId === id)?.name ?? ui("来源暂不可用")
            }
            onLocate={async (id) => {
              const saved = refs.find((r) => r.id === id);
              if (saved?.fileId) await choose(saved.fileId, saved);
            }}
          />
          {!refs.length && (
            <></>
          )}
          {refs.map((r) => (
            <article
              key={r.id}
              data-reference-id={r.id}
              className="evidence-item"
            >
              <div className="evidence-item-heading">
                <strong>
                  {ui(r.body.kind === "text" ? "原文摘录" : "图像区域")}
                </strong>
                <span>
                  {ui(
                    r.validity === "current"
                      ? "当前有效"
                      : r.validity === "needs_review"
                        ? "待核对"
                        : "暂时无法核验",
                  )}
                </span>
              </div>
              {r.body.kind === "text" ? (
                <>
                  <blockquote className="evidence-quote">
                    {r.body.anchor.quote}
                  </blockquote>
                  <p className="muted">
                    {r.body.anchor.target.kind === "pdf"
                      ? tf("PDF 第 {0} 页", r.body.anchor.target.page)
                      : r.body.anchor.target.kind === "sheet"
                        ? `${r.body.anchor.target.sheetName} ${r.body.anchor.target.cell}`
                        : r.body.anchor.target.kind === "word"
                          ? tf(
                              "Word 第 {0} 段或块",
                              r.body.anchor.target.block + 1,
                            )
                          : ui("提取正文")}{" "}
                    · {r.body.anchor.range.start}–{r.body.anchor.range.end}
                  </p>
                </>
              ) : (
                <p>
                  {Object.entries(r.body.rect)
                    .map(([k, v]) => `${k}: ${v.toFixed(3)}`)
                    .join(" · ")}
                </p>
              )}
              <p className="evidence-source">
                {ui("来源修订")}：
                {r.body.kind === "text"
                  ? r.body.anchor.source.revision
                  : r.body.source.revision}
              </p>
              {editing?.id === r.id ? (
                <label>
                  {ui("引用说明")}
                  <textarea
                    aria-label={ui("引用说明")}
                    value={editNote}
                    maxLength={16384}
                    onChange={(e) => setEditNote(e.target.value)}
                  />
                </label>
              ) : (
                <p>{r.note}</p>
              )}
              <div className="project-actions">
                {r.fileId && (
                  <button
                    type="button"
                    className="button"
                    disabled={disabled || r.validity !== "current"}
                    onClick={() => {
                      if (r.body.kind === "text")
                        onRead(r.fileId!, r.body.anchor);
                      else void choose(r.fileId!, r);
                    }}
                  >
                    {ui(r.body.kind === "text" ? "定位原文" : "查看保存区域")}
                  </button>
                )}
                {editing?.id === r.id ? (
                  <>
                    <button
                      type="button"
                      className="button"
                      disabled={disabled}
                      onClick={() =>
                        void work(async () => {
                          await api("evidence.update", {
                            id: r.id,
                            expectedVersion: r.version,
                            note: editNote,
                            state: "active",
                          });
                          setEditing(undefined);
                        })
                      }
                    >
                      {ui("保存说明")}
                    </button>
                    <button
                      type="button"
                      className="button"
                      disabled={busy}
                      onClick={() => setEditing(undefined)}
                    >
                      {ui("取消")}
                    </button>
                  </>
                ) : (
                  <button
                    type="button"
                    className="button"
                    disabled={disabled}
                    onClick={() => {
                      setEditing(r);
                      setEditNote(r.note);
                    }}
                  >
                    {ui("编辑说明")}
                  </button>
                )}
                <button
                  type="button"
                  className="button"
                  disabled={disabled}
                  onClick={() => setConfirm({ kind: "delete", ref: r })}
                >
                  {ui("删除引用")}
                </button>
              </div>
            </article>
          ))}
          {total > 50 && (
            <div className="project-actions">
              <button
                type="button"
                className="button"
                disabled={!offset || disabled}
                onClick={() => setOffset(Math.max(0, offset - 50))}
              >
                {ui("上一页")}
              </button>
              <button
                type="button"
                className="button"
                disabled={offset + 50 >= total || disabled}
                onClick={() => setOffset(offset + 50)}
              >
                {ui("下一页")}
              </button>
            </div>
          )}
          <h3>{ui("持久操作记录")}</h3>
          <></>
          <ol className="evidence-operations">
            {ops.map((o) => (
              <li key={o.id} data-operation-id={o.id}>
                <div>
                  <strong>
                    {ui(
                      (
                        {
                          "project.create": "创建项目",
                          "project.update": "修改项目",
                          "project.member.put": "保存项目成员",
                          "project.member.remove": "移除项目成员",
                          "evidence.change": "修改引用",
                        } as Record<string, string>
                      )[o.kind] ?? o.kind,
                    )}
                  </strong>
                  <time>
                    {new Date(o.createdAt).toLocaleString(
                      currentLanguage() === "en" ? "en-US" : "zh-CN",
                    )}
                  </time>
                  <details>
                    <summary>{ui("查看操作前后")}</summary>
                    <pre>{JSON.stringify(o.snapshot, null, 2)}</pre>
                  </details>
                </div>
                <button
                  type="button"
                  className="button"
                  disabled={disabled || !o.canUndo}
                  onClick={() => setConfirm({ kind: "undo", op: o })}
                >
                  {ui("撤回此操作")}
                </button>
              </li>
            ))}
          </ol>
          <div className="project-actions">
            <button
              type="button"
              className="button"
              disabled={!opOffset || disabled}
              onClick={() => setOpOffset(Math.max(0, opOffset - 50))}
            >
              {ui("上一页")}
            </button>
            <button
              type="button"
              className="button"
              disabled={!moreOps || disabled}
              onClick={() => setOpOffset(opOffset + 50)}
            >
              {ui("下一页")}
            </button>
            <button
              type="button"
              className="button"
              disabled={disabled}
              onClick={() => void load()}
            >
              {ui("刷新记录")}
            </button>
          </div>
          {confirm &&
            createPortal(
              <Modal
                title={ui("确认引用操作")}
                onClose={() => {
                  if (!busy) setConfirm(undefined);
                }}
                dismissDisabled={busy}
                className="evidence-confirm"
              >
                {error && <p role="alert">{error}</p>}
                <p>
                  {ui(
                    confirm.kind === "undo"
                      ? "确认撤回此操作？将新增补偿记录，不删除原始操作。"
                      : "确认删除此引用？原文件和项目成员不受影响，可在操作记录中撤回。",
                  )}
                </p>
                <button
                  type="button"
                  className="button"
                  disabled={disabled}
                  onClick={() =>
                    void work(async () => {
                      if (confirm.kind === "undo")
                        await api("operations.undo", {
                          id: confirm.op.id,
                          expectedVersion: confirm.op.version,
                        });
                      else
                        await api("evidence.update", {
                          id: confirm.ref.id,
                          expectedVersion: confirm.ref.version,
                          note: confirm.ref.note,
                          state: "deleted",
                        });
                      setConfirm(undefined);
                      setEditing(undefined);
                    })
                  }
                >
                  {ui("确认操作")}
                </button>
                <button
                  type="button"
                  className="button"
                  disabled={busy}
                  onClick={() => setConfirm(undefined)}
                >
                  {ui("取消")}
                </button>
              </Modal>,
              document.body,
            )}
        </>
      )}
    </section>
  );
}
