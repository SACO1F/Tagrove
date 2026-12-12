import { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  ReactFlow,
  Background,
  Controls,
  Handle,
  Position,
  type Node,
  type NodeProps,
  type ReactFlowInstance,
} from "@xyflow/react";
import "@xyflow/react/dist/style.css";
import { api, message } from "../api";
import { t as ui, tf, msg, type UiCopy } from "../i18n";
import type { ContentAnchor } from "../search/anchors";
import {
  changes,
  reconcile,
  type Board,
  type Card,
  type Link,
  type Operation,
} from "./model";
import "./boards.css";
import { reuseVisualCards } from "./projection";
import {
  orderedCards,
  groupTargets,
  reparentCard,
  dissolveGroup,
} from "./groups";
import { ReferenceImage } from "./ReferenceImage";
import { BoardExportDialog } from "./BoardExportDialog";
import { branches, type Branch } from "./branchApi";
import { BranchWorkspace } from "./BranchWorkspace";
import type { Project, ProjectMemberDetail } from "../projects";
import {
  describeBranchReference,
  type BoardReference as Reference,
} from "./references";

type FlowCard = Node<
  {
    title: string;
    body: string;
    kind: string;
    status?: string;
    group?: boolean;
  },
  "card"
>;
const BoardCard = memo(function BoardCard({ data }: NodeProps<FlowCard>) {
  return (
    <article
      className={data.group ? "board-card board-card-group" : "board-card"}
    >
      <Handle type="target" position={Position.Left} />
      <span className="board-card-type">{data.kind}</span>
      <p className={data.status ? "board-reference-summary" : undefined}>
        {data.body || data.title}
      </p>
      {data.status && <span className="board-card-status">{data.status}</span>}
      <Handle type="source" position={Position.Right} />
    </article>
  );
});
const nodeTypes = { card: BoardCard };
const relations: { value: Link["relation"]; label: string }[] = [
  { value: "related", label: "相关" },
  { value: "supports", label: "支持" },
  { value: "contrasts", label: "对照" },
];
const kindNames = { text: "文字卡片", reference: "引用卡片", group: "分组" };
export function ResearchBoard({
  project,
  members,
  blocked,
  onDirty,
  ask,
  onRead,
  openRequest,
}: {
  project: Project;
  members: ProjectMemberDetail[];
  blocked: boolean;
  onDirty: (value: boolean) => void;
  ask: (title: UiCopy, text: UiCopy, label?: UiCopy) => Promise<boolean>;
  onRead: (id: string, anchor?: ContentAnchor) => void;
  openRequest?: { compare: boolean };
}) {
  const projectId = project.id;
  const [branch, setBranch] = useState<Branch>();
  const [schemeDirty, setSchemeDirty] = useState(false);
  const branchReadOnly =
    !!branch && (branch.status === "archived" || project.state === "archived");
  const [open, setOpen] = useState(false),
    [items, setItems] = useState<{ id: string; title: string }[]>([]),
    [boardId, setBoardId] = useState("");
  const boardButton = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (!openRequest) return;
    setOpen(true);
    boardButton.current?.focus({ preventScroll: true });
    boardButton.current?.scrollIntoView({ block: "start" });
  }, [openRequest]);
  const [base, setBase] = useState<Board>(),
    [draft, setDraft] = useState<Board>(),
    [busy, setBusy] = useState(false),
    [loading, setLoading] = useState(false);
  const [exportBoard, setExportBoard] = useState<{
    id: string;
    version: number;
  }>();
  const [newTitle, setNewTitle] = useState(""),
    [error, setError] = useState(""),
    [paused, setPaused] = useState(false),
    [remote, setRemote] = useState(false);
  const [selection, setSelection] = useState<{
      type: "node" | "edge";
      id: string;
    }>(),
    [refs, setRefs] = useState<Reference[]>([]),
    [refTotal, setRefTotal] = useState(0),
    [refId, setRefId] = useState("");
  const [refsLoaded, setRefsLoaded] = useState(false),
    [refFailed, setRefFailed] = useState(false),
    [refStale, setRefStale] = useState(false),
    [refsBusy, setRefsBusy] = useState(false);
  const refLoad = {
    loaded: refsLoaded,
    complete: refsLoaded && refs.length >= refTotal,
    failed: refFailed || refStale,
  };
  const [history, setHistory] = useState<Operation[]>([]),
    [historyOffset, setHistoryOffset] = useState(0),
    [historyTotal, setHistoryTotal] = useState(0);
  const [from, setFrom] = useState(""),
    [to, setTo] = useState(""),
    [dragging, setDragging] = useState(false);
  const current = useRef({ base, draft });
  current.current = { base, draft };
  const lock = useRef(false),
    alive = useRef(true),
    epoch = useRef(0),
    canvas = useRef<ReactFlowInstance<FlowCard> | null>(null);
  const pending = !!base && !!draft && changes(base, draft).length > 0;
  const dirty = pending || busy || !!newTitle || schemeDirty;
  useEffect(() => {
    onDirty(dirty);
  }, [dirty, onDirty]);
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
      ++epoch.current;
      onDirty(false);
    };
  }, [onDirty]);
  const edit = useCallback((fn: (b: Board) => Board) => {
    const value = current.current.draft;
    if (!value) return;
    const next = fn(value);
    current.current.draft = next;
    setDraft(next);
  }, []);
  function selectBranch(next: Branch) {
    const state = next.state.board;
    current.current = { base: state, draft: state };
    setBase(state);
    setDraft(state);
    setBranch(next);
    setBoardId(state.id);
    setSelection(undefined);
    setError("");
    setPaused(false);
    setRemote(false);
  }
  async function openBranch(next?: Branch) {
    if (!alive.current) return;
    if (!next) {
      await load(boardId);
      return;
    }
    ++epoch.current;
    selectBranch(next);
    requestAnimationFrame(
      () => void canvas.current?.fitView({ padding: 0.2, maxZoom: 1 }),
    );
  }
  async function listBoards() {
    const value = await api<{ boards: { id: string; title: string }[] }>(
      "boards.list",
      { projectId, limit: 100 },
    );
    if (alive.current) setItems(value.boards);
    return value.boards;
  }
  async function readRefs(append = false) {
    if (refsBusy) return;
    setRefsBusy(true);
    try {
      const r = await api<{ refs: Reference[]; total: number }>(
        "evidence.list",
        {
          projectId,
          offset: append ? refs.length : 0,
        },
      );
      if (alive.current) {
        setRefs((old) =>
          append
            ? [
                ...old,
                ...r.refs.filter(
                  (item) => !old.some((existing) => existing.id === item.id),
                ),
              ]
            : r.refs,
        );
        setRefTotal(r.total);
        setRefsLoaded(true);
        setRefFailed(false);
        setRefStale(false);
      }
    } catch (e) {
      if (alive.current) setRefFailed(true);
      throw e;
    } finally {
      if (alive.current) setRefsBusy(false);
    }
  }

  async function readHistory(id: string, offset = 0) {
    const r = await api<{ operations: Operation[]; total: number }>(
      "boards.operations.list",
      { boardId: id, offset },
    );
    if (alive.current && current.current.base?.id === id) {
      setHistory(r.operations);
      setHistoryTotal(r.total);
      setHistoryOffset(offset);
    }
  }
  async function load(id: string) {
    const token = ++epoch.current;
    setLoading(true);
    setError("");
    try {
      const r = await api<{ board: Board }>("boards.get", { boardId: id });
      if (!alive.current || token !== epoch.current) return;
      current.current = { base: r.board, draft: r.board };
      setBase(r.board);
      setDraft(r.board);
      setBoardId(id);
      setBranch(undefined);
      setSelection(undefined);
      setPaused(false);
      setRemote(false);
      await readHistory(id);
      requestAnimationFrame(
        () => void canvas.current?.fitView({ padding: 0.2, maxZoom: 1 }),
      );
    } catch (e) {
      if (alive.current && token === epoch.current) setError(message(e));
    } finally {
      if (alive.current && token === epoch.current) setLoading(false);
    }
  }
  useEffect(() => {
    if (!open) return;
    let disposed = false;
    void (async () => {
      setLoading(true);
      try {
        const list = await listBoards();
        await readRefs();
        if (!disposed && !current.current.base && list[0])
          await load(list[0].id);
      } catch (e) {
        if (!disposed) setError(message(e));
      } finally {
        if (!disposed) setLoading(false);
      }
    })();
    return () => {
      disposed = true;
    };
  }, [open]);
  useEffect(() => {
    let disposed = false;
    const unlisten = listen("library-changed", () => {
      if (!disposed && !lock.current && current.current.base) {
        setRemote(true);
        setRefStale(true);
      }
    });
    return () => {
      disposed = true;
      void unlisten.then((fn) => fn());
    };
  }, []);
  async function save() {
    const state = current.current;
    if (
      !state.base ||
      !state.draft ||
      lock.current ||
      blocked ||
      loading ||
      branchReadOnly ||
      schemeDirty
    )
      return;
    const batch = changes(state.base, state.draft);
    if (!batch.length) return;
    lock.current = true;
    setBusy(true);
    setError("");
    const token = epoch.current;
    try {
      const board = {
        boardId: state.base.id,
        expectedVersion: state.base.version,
        changes: batch,
      };
      const refsToCapture = new Set(
        Object.keys(branch?.state.records.references ?? {}),
      );
      for (const node of Object.values(state.draft.nodes)) {
        if (node.content.kind === "reference")
          refsToCapture.add(node.content.referenceId);
      }
      const savedBranch =
        branch &&
        (await branches.edit(branch, {
          board,
          references: [...refsToCapture],
        }));
      const saved = savedBranch
        ? savedBranch.state.board
        : (await api<{ board: Board }>("boards.apply", board)).board;
      if (!alive.current || token !== epoch.current) return;
      const live = current.current.draft!;
      const merged = reconcile(saved, state.draft, live);
      current.current = { base: saved, draft: merged };
      setBase(saved);
      setDraft(merged);
      setPaused(false);
      setRemote(false);
      if (savedBranch) setBranch(savedBranch);
      else {
        setItems((old) =>
          old.map((item) =>
            item.id === saved.id ? { id: item.id, title: saved.title } : item,
          ),
        );
        await readHistory(saved.id);
      }
    } catch (e) {
      if (alive.current && token === epoch.current) {
        setError(message(e));
        setPaused(true);
      }
    } finally {
      lock.current = false;
      if (alive.current) setBusy(false);
    }
  }
  useEffect(() => {
    if (
      !pending ||
      paused ||
      dragging ||
      busy ||
      blocked ||
      loading ||
      branchReadOnly ||
      schemeDirty
    )
      return;
    const timer = window.setTimeout(() => void save(), 500);
    return () => window.clearTimeout(timer);
  }, [
    draft,
    base,
    pending,
    paused,
    dragging,
    busy,
    blocked,
    loading,
    branchReadOnly,
    schemeDirty,
  ]);
  async function guardedRead(id: string, branchId?: string) {
    if (lock.current || schemeDirty) return;
    if (
      pending &&
      !(await ask(
        msg("放弃未保存的修改？"),
        msg("重新读取研究板会替换当前草稿，请先保留需要的文字。"),
        msg("放弃修改"),
      ))
    )
      return;
    try {
      setLoading(true);
      await readRefs();
      if (branchId) await openBranch(await branches.get(branchId));
      else await load(id);
    } catch (e) {
      if (alive.current) setError(message(e));
    } finally {
      if (alive.current) setLoading(false);
    }
  }
  async function create() {
    if (!newTitle.trim() || lock.current || blocked || pending) return;
    lock.current = true;
    setBusy(true);
    setError("");
    try {
      const r = await api<{ board: Board }>("boards.create", {
        projectId,
        title: newTitle,
      });
      if (!alive.current) return;
      setNewTitle("");
      await listBoards();
      await load(r.board.id);
    } catch (e) {
      if (alive.current) setError(message(e));
    } finally {
      lock.current = false;
      if (alive.current) setBusy(false);
    }
  }
  const projectedNodes = useMemo<FlowCard[]>(
    () =>
      draft
        ? orderedCards(draft).map((n) => {
            const referenceId =
              n.content.kind === "reference"
                ? n.content.referenceId
                : undefined;
            const info = referenceId
              ? describeBranchReference(
                  referenceId,
                  refs,
                  refLoad,
                  branch?.state.records.references[referenceId],
                )
              : undefined;
            return {
              id: n.id,
              type: "card",
              zIndex: n.content.kind === "group" ? -1 : 0,
              parentId: n.parentId ?? undefined,
              position: { x: n.x, y: n.y },
              style: { width: n.width, height: n.height },
              selected: selection?.type === "node" && selection.id === n.id,
              data: {
                kind: ui(info?.kind ?? kindNames[n.content.kind]),
                title: ui(kindNames[n.content.kind]),
                body:
                  n.content.kind === "text"
                    ? n.content.text
                    : n.content.kind === "group"
                      ? n.content.title
                      : info?.summary.slice(0, 180) || ui("已保存引用"),
                status: info ? ui(info.status) : undefined,
                group: n.content.kind === "group",
              },
            };
          })
        : [],
    [
      draft?.nodes,
      refs,
      refsLoaded,
      refTotal,
      refFailed,
      refStale,
      branch?.state.records.references,
      selection?.type === "node" ? selection.id : undefined,
    ],
  );
  const visualCache = useMemo(() => ({ nodes: [] as FlowCard[] }), []);
  const nodes = reuseVisualCards(visualCache.nodes, projectedNodes);
  visualCache.nodes = nodes;
  const edges = useMemo(
    () =>
      draft
        ? Object.values(draft.edges).map((e) => ({
            ...e,
            label:
              e.label ||
              ui(relations.find((r) => r.value === e.relation)!.label),
            selected: selection?.type === "edge" && selection.id === e.id,
            type: "smoothstep",
          }))
        : [],
    [draft?.edges, selection?.type === "edge" ? selection.id : undefined],
  );
  function addCard(reference?: string, group = false) {
    const id = branch
      ? `${branch.id}/${branch.version}/${crypto.randomUUID()}`
      : crypto.randomUUID();
    const count = Object.keys(current.current.draft?.nodes ?? {}).length;
    edit((b) => ({
      ...b,
      nodes: {
        ...b.nodes,
        [id]: {
          id,
          version: 1,
          x: (count % 3) * 290,
          y: Math.floor(count / 3) * 210,
          width: group ? 640 : 240,
          height: group ? 420 : 160,
          parentId: null,
          content: group
            ? { kind: "group", title: ui("新分组") }
            : reference
              ? { kind: "reference", referenceId: reference }
              : { kind: "text", text: "" },
        },
      },
    }));
    setSelection({ type: "node", id });
  }
  function connect(source: string, target: string) {
    if (!source || !target || source === target) return;
    const id = branch
      ? `${branch.id}/${branch.version}/${crypto.randomUUID()}`
      : crypto.randomUUID();
    edit((b) => ({
      ...b,
      edges: {
        ...b.edges,
        [id]: {
          id,
          version: 1,
          source,
          target,
          relation: "related",
          label: "",
        },
      },
    }));
    setSelection({ type: "edge", id });
  }
  const card =
    selection?.type === "node" ? draft?.nodes[selection.id] : undefined;
  const edge =
    selection?.type === "edge" ? draft?.edges[selection.id] : undefined;
  function changeCard(patch: Partial<Card>) {
    if (card)
      edit((b) => ({
        ...b,
        nodes: { ...b.nodes, [card.id]: { ...b.nodes[card.id], ...patch } },
      }));
  }
  async function removeSelection() {
    if (
      !selection ||
      !(await ask(
        card?.content.kind === "group"
          ? msg("解散分组？")
          : msg("移除研究板内容？"),
        card?.content.kind === "group"
          ? msg("保留组内卡片及其连线，只移除分组边框。")
          : msg("只移除板上的卡片或连线，不删除原资料和保存引用。"),
        msg("移除"),
      ))
    )
      return;
    edit((b) => {
      if (
        selection.type === "node" &&
        b.nodes[selection.id]?.content.kind === "group"
      )
        return dissolveGroup(b, selection.id);
      const nodes = { ...b.nodes },
        edges = { ...b.edges };
      if (selection.type === "node") {
        delete nodes[selection.id];
        for (const [id, e] of Object.entries(edges))
          if (e.source === selection.id || e.target === selection.id)
            delete edges[id];
      } else delete edges[selection.id];
      return { ...b, nodes, edges };
    });
    setSelection(undefined);
  }
  async function undo(operation: Operation) {
    if (
      !base ||
      pending ||
      lock.current ||
      !(await ask(
        msg("撤回这次研究板编辑？"),
        msg("将恢复编辑前的内容，后续修改或版本变化时会拒绝撤回。"),
        msg("撤回编辑"),
      ))
    )
      return;
    lock.current = true;
    setBusy(true);
    setError("");
    try {
      const r = await api<{ board: Board }>("boards.operations.undo", {
        boardId: base.id,
        id: operation.id,
        expectedVersion: base.version,
      });
      if (!alive.current) return;
      current.current = { base: r.board, draft: r.board };
      setBase(r.board);
      setDraft(r.board);
      setSelection(undefined);
      await readHistory(r.board.id);
    } catch (e) {
      if (alive.current) setError(message(e));
    } finally {
      lock.current = false;
      if (alive.current) setBusy(false);
    }
  }
  const navigating = busy || blocked || loading || schemeDirty;
  const disabled = navigating || branchReadOnly;
  return (
    <section className="research-board" aria-label={ui("研究板")}>
      <button
        ref={boardButton}
        className="button"
        aria-expanded={open}
        disabled={schemeDirty}
        onClick={() => setOpen((v) => !v)}
      >
        {ui("研究板 · 实验")}
      </button>
      {open && (
        <div className="board-workspace">
          <p className="project-muted">
            {ui(
              "并置文字与保存引用，整理它们之间的关系。拖动结束和文字停顿后自动保存。",
            )}
          </p>
          <div className="board-toolbar">
            <label>
              {ui("选择研究板")}
              <select
                value={boardId}
                disabled={navigating}
                onChange={(e) => void guardedRead(e.target.value)}
              >
                <option value="" disabled>
                  {ui("选择研究板")}
                </option>
                {items.map((b) => (
                  <option key={b.id} value={b.id}>
                    {b.title}
                  </option>
                ))}
              </select>
            </label>
            <form
              onSubmit={(e) => {
                e.preventDefault();
                void create();
              }}
            >
              <label>
                {ui("新研究板名称")}
                <input
                  value={newTitle}
                  maxLength={120}
                  disabled={navigating}
                  onChange={(e) => setNewTitle(e.target.value)}
                />
              </label>
              <button
                className="button"
                disabled={navigating || pending || !newTitle.trim()}
              >
                {ui("创建研究板")}
              </button>
            </form>
          </div>
          {loading && <p role="status">{ui("正在读取研究板…")}</p>}
          {error && (
            <div className="board-error" role="alert">
              <p>{error}</p>
              <p>
                {ui(
                  "草稿已保留。可重试保存；若其他窗口已更新，请先保留草稿文字，再重新读取。",
                )}
              </p>
            </div>
          )}
          {draft && (
            <>
              {base && (
                <BranchWorkspace
                  key={base.id}
                  {...{ project, branch, members, refs, refLoad, ask }}
                  board={base}
                  compareRequest={openRequest?.compare ? openRequest : undefined}
                  blocked={busy || blocked || loading || pending || dragging}
                  onOpen={openBranch}
                  onApply={selectBranch}
                  onDirty={setSchemeDirty}
                />
              )}
              <div className="board-toolbar">
                <label className="board-name">
                  {ui(branch ? "分支研究板名称" : "研究板名称")}
                  <input
                    value={draft.title}
                    maxLength={120}
                    disabled={disabled}
                    onChange={(e) =>
                      edit((b) => ({ ...b, title: e.target.value }))
                    }
                  />
                </label>
                <span role="status" aria-live="polite">
                  {busy
                    ? ui("正在保存…")
                    : paused
                      ? ui("保存已暂停")
                      : pending
                        ? ui("有未保存修改")
                        : ui("已保存到本机")}
                </span>
                <button
                  className="button"
                  disabled={disabled || !pending}
                  onClick={() => {
                    setPaused(false);
                    void save();
                  }}
                >
                  {ui("保存草稿")}
                </button>
                <button
                  className="button"
                  disabled={navigating}
                  onClick={() => void guardedRead(draft.id, branch?.id)}
                >
                  {ui("重新读取研究板")}
                </button>
                {!branch && (
                  <button
                    className="button"
                    disabled={
                      disabled || pending || dragging || paused || !base
                    }
                    onClick={() => {
                      if (base)
                        setExportBoard({ id: base.id, version: base.version });
                    }}
                  >
                    {ui("导出研究板")}
                  </button>
                )}
              </div>
              {remote && (
                <p role="status" className="project-muted">
                  {ui("资料库有更新，重新读取可查看最新研究板。")}
                </p>
              )}
              <div className="board-toolbar">
                <button
                  className="button"
                  disabled={disabled}
                  onClick={() => addCard()}
                >
                  {ui("添加文字卡片")}
                </button>
                <button
                  className="button"
                  disabled={disabled}
                  onClick={() => addCard(undefined, true)}
                >
                  {ui("添加分组")}
                </button>
                <label>
                  {ui("已有引用")}
                  <select
                    value={refId}
                    disabled={disabled}
                    onChange={(e) => setRefId(e.target.value)}
                  >
                    <option value="">{ui("选择保存引用")}</option>
                    {refs
                      .filter((r) => r.validity === "current")
                      .map((r, i) => (
                        <option value={r.id} key={r.id}>
                          {r.note || tf("引用 {0}", i + 1)}
                        </option>
                      ))}
                  </select>
                </label>
                <button
                  className="button"
                  disabled={
                    disabled ||
                    refsBusy ||
                    refFailed ||
                    refStale ||
                    !refs.some(
                      (r) =>
                        r.id === refId && r.validity === "current" && r.fileId,
                    )
                  }
                  onClick={() => addCard(refId)}
                >
                  {ui("添加引用卡片")}
                </button>
                {refs.length < refTotal && (
                  <button
                    className="button"
                    disabled={disabled || refsBusy}
                    onClick={() =>
                      void readRefs(true).catch((e) => setError(message(e)))
                    }
                  >
                    {ui("加载更多引用")}
                  </button>
                )}
              </div>
              <div className="board-layout">
                <div className="board-canvas" aria-label={ui("研究板画布")}>
                  <ReactFlow<FlowCard>
                    nodes={nodes}
                    edges={edges}
                    nodeTypes={nodeTypes}
                    onInit={(value) => {
                      canvas.current = value;
                    }}
                    fitView
                    fitViewOptions={{ maxZoom: 1 }}
                    minZoom={0.2}
                    maxZoom={2}
                    nodeDragThreshold={0}
                    elevateNodesOnSelect={false}
                    deleteKeyCode={null}
                    ariaLabelConfig={{
                      "controls.zoomIn.ariaLabel": ui("放大画布"),
                      "controls.zoomOut.ariaLabel": ui("缩小画布"),
                      "controls.fitView.ariaLabel": ui("适应画布"),
                    }}
                    nodesDraggable={!disabled}
                    nodesConnectable={!disabled}
                    elementsSelectable={!navigating}
                    onNodesChange={(batch) => {
                      if (blocked || loading) return;
                      const picked = batch.find(
                        (c) => c.type === "select" && c.selected,
                      );
                      if (picked?.type === "select")
                        setSelection({ type: "node", id: picked.id });
                      const positions = batch.filter(
                        (c) => c.type === "position" && c.position,
                      );
                      if (!positions.length) return;
                      edit((board) => {
                        const nodes = { ...board.nodes };
                        for (const change of positions)
                          if (
                            change.type === "position" &&
                            change.position &&
                            nodes[change.id]
                          ) {
                            nodes[change.id] = {
                              ...nodes[change.id],
                              x: change.position.x,
                              y: change.position.y,
                            };
                          }
                        return { ...board, nodes };
                      });
                    }}
                    onNodeDragStart={(_event, node) => {
                      setSelection({ type: "node", id: node.id });
                      setDragging(true);
                    }}
                    onNodeDragStop={() => {
                      setDragging(false);
                      void save();
                    }}
                    onNodeClick={(_e, n) =>
                      setSelection({ type: "node", id: n.id })
                    }
                    onEdgeClick={(_e, e) =>
                      setSelection({ type: "edge", id: e.id })
                    }
                    onPaneClick={() => setSelection(undefined)}
                    onConnect={(c) => {
                      if (!disabled && c.source && c.target)
                        connect(c.source, c.target);
                    }}
                  >
                    <Background gap={24} />
                    <Controls showInteractive={false} />
                  </ReactFlow>
                  {!nodes.length && (
                    <div className="board-empty">
                      <strong>{ui("从一张卡片开始")}</strong>
                      <p>
                        {ui("添加文字卡片，或把项目中已保存的引用放到这里。")}
                      </p>
                    </div>
                  )}
                </div>
                <aside
                  className="board-inspector"
                  aria-label={ui("研究板编辑")}
                >
                  {card ? (
                    <>
                      <h4>{ui(kindNames[card.content.kind])}</h4>
                      {card.content.kind === "text" && (
                        <label>
                          {ui("卡片文字")}
                          <textarea
                            rows={6}
                            value={card.content.text}
                            disabled={disabled}
                            onChange={(e) =>
                              changeCard({
                                content: { kind: "text", text: e.target.value },
                              })
                            }
                          />
                        </label>
                      )}
                      {card.content.kind === "group" && (
                        <label>
                          {ui("分组名称")}
                          <input
                            value={card.content.title}
                            disabled={disabled}
                            onChange={(e) =>
                              changeCard({
                                content: {
                                  kind: "group",
                                  title: e.target.value,
                                },
                              })
                            }
                          />
                        </label>
                      )}
                      {card.content.kind === "reference" &&
                        (() => {
                          const info = describeBranchReference(
                            card.content.referenceId,
                            refs,
                            refLoad,
                            branch?.state.records.references[
                              card.content.referenceId
                            ],
                          );
                          const r = info.reference;
                          return (
                            <>
                              <p role="status">{ui(info.status)}</p>
                              {info.summary && (
                                <blockquote className="board-reference-quote">
                                  {info.summary}
                                </blockquote>
                              )}
                              {r?.note && r.body.kind === "text" && (
                                <p>{r.note}</p>
                              )}
                              {r?.body.kind === "image" && (
                                <p>
                                  {tf(
                                    "区域位置：左 {0}%，上 {1}%，宽 {2}%，高 {3}%",
                                    ...[
                                      r.body.rect.x,
                                      r.body.rect.y,
                                      r.body.rect.width,
                                      r.body.rect.height,
                                    ].map((n) => Math.round(n * 100)),
                                  )}
                                </p>
                              )}
                              {r?.body.kind === "image" && (
                                <ReferenceImage
                                  key={JSON.stringify([
                                    card.id,
                                    r.id,
                                    r.body.source,
                                    r.body.rect,
                                  ])}
                                  reference={r}
                                  enabled={
                                    info.canOpen &&
                                    !blocked &&
                                    !loading &&
                                    !refsBusy
                                  }
                                />
                              )}
                              {info.revision && (
                                <p className="board-reference-revision">
                                  {ui("来源修订")}：{info.revision}
                                </p>
                              )}
                              <button
                                className="button"
                                disabled={!info.canOpen || blocked || loading}
                                onClick={() => {
                                  if (info.canOpen && r?.fileId)
                                    onRead(
                                      r.fileId,
                                      r.body.kind === "text"
                                        ? r.body.anchor
                                        : undefined,
                                    );
                                }}
                              >
                                {ui("打开原资料")}
                              </button>
                              <button
                                className="button"
                                disabled={refsBusy || loading}
                                onClick={() =>
                                  void readRefs().catch((e) =>
                                    setError(message(e)),
                                  )
                                }
                              >
                                {ui("刷新引用状态")}
                              </button>
                            </>
                          );
                        })()}
                      <label>
                        {ui("所属分组")}
                        <select
                          value={card.parentId ?? ""}
                          disabled={disabled}
                          onChange={(e) =>
                            edit((b) =>
                              reparentCard(b, card.id, e.target.value || null),
                            )
                          }
                        >
                          <option value="">{ui("画布顶层")}</option>
                          {draft &&
                            groupTargets(draft, card.id).map((g) => (
                              <option key={g.id} value={g.id}>
                                {g.content.kind === "group"
                                  ? g.content.title
                                  : g.id}
                              </option>
                            ))}
                        </select>
                      </label>
                      {card.parentId && (
                        <p>
                          {ui("坐标相对所属分组；移动分组时卡片随之移动。")}
                        </p>
                      )}
                      {card.content.kind === "group" && (
                        <p>{ui("移除此分组会保留组内卡片及其连线。")}</p>
                      )}
                      <div className="board-position">
                        {(["x", "y"] as const).map((axis) => (
                          <label key={axis}>
                            {axis === "x" ? ui("横坐标") : ui("纵坐标")}
                            <input
                              type="number"
                              value={card[axis]}
                              disabled={disabled}
                              min={-1000000}
                              max={1000000}
                              onChange={(e) => {
                                if (
                                  e.target.value &&
                                  Number.isFinite(e.target.valueAsNumber)
                                )
                                  changeCard({
                                    [axis]: e.target.valueAsNumber,
                                  });
                              }}
                            />
                          </label>
                        ))}
                      </div>
                    </>
                  ) : edge ? (
                    <>
                      <h4>{ui("编辑连线")}</h4>
                      <label>
                        {ui("关系类型")}
                        <select
                          value={edge.relation}
                          disabled={disabled}
                          onChange={(e) =>
                            edit((b) => ({
                              ...b,
                              edges: {
                                ...b.edges,
                                [edge.id]: {
                                  ...b.edges[edge.id],
                                  relation: e.target.value as Link["relation"],
                                },
                              },
                            }))
                          }
                        >
                          {relations.map((r) => (
                            <option value={r.value} key={r.value}>
                              {ui(r.label)}
                            </option>
                          ))}
                        </select>
                      </label>
                      <label>
                        {ui("连线说明")}
                        <textarea
                          rows={4}
                          value={edge.label}
                          disabled={disabled}
                          onChange={(e) =>
                            edit((b) => ({
                              ...b,
                              edges: {
                                ...b.edges,
                                [edge.id]: {
                                  ...b.edges[edge.id],
                                  label: e.target.value,
                                },
                              },
                            }))
                          }
                        />
                      </label>
                    </>
                  ) : (
                    <>
                      <h4>{ui("选择卡片或连线")}</h4>
                      <p>
                        {ui(
                          "拖动卡片排列，拖动两侧连接点建立关系；也可以用下方列表连接。",
                        )}
                      </p>
                    </>
                  )}
                  {selection && (
                    <button
                      className="button"
                      disabled={disabled}
                      onClick={() => void removeSelection()}
                    >
                      {ui(
                        card?.content.kind === "group"
                          ? "解散分组"
                          : "移除选中内容",
                      )}
                    </button>
                  )}
                  <form
                    className="board-link-form"
                    onSubmit={(e) => {
                      e.preventDefault();
                      connect(from, to);
                    }}
                  >
                    <h4>{ui("连接两张卡片")}</h4>
                    {(
                      [
                        [from, setFrom, "起点卡片"],
                        [to, setTo, "终点卡片"],
                      ] as const
                    ).map(([value, set, label]) => (
                      <label key={label}>
                        {ui(label)}
                        <select
                          value={value}
                          disabled={disabled}
                          onChange={(e) => set(e.target.value)}
                        >
                          <option value="">{ui("选择卡片")}</option>
                          {Object.values(draft.nodes).map((n, i) => (
                            <option key={n.id} value={n.id}>
                              {n.content.kind === "text" && n.content.text
                                ? n.content.text.slice(0, 20)
                                : tf("卡片 {0}", i + 1)}
                            </option>
                          ))}
                        </select>
                      </label>
                    ))}
                    <button
                      className="button"
                      disabled={
                        disabled ||
                        !draft.nodes[from] ||
                        !draft.nodes[to] ||
                        from === to
                      }
                    >
                      {ui("建立连线")}
                    </button>
                  </form>
                </aside>
              </div>
              {!branch && (
                <details className="board-history">
                  <summary>{ui("研究板操作记录")}</summary>
                  <p className="project-muted">
                    {ui("仅当前版本的最新编辑可撤回；创建与补偿记录不可撤回。")}
                  </p>
                  {history.map((o) => (
                    <div key={o.id}>
                      <span>
                        {o.kind === "create"
                          ? ui("创建研究板")
                          : o.kind === "undo"
                            ? ui("撤回编辑")
                            : ui("编辑研究板")}
                      </span>
                      <time>{new Date(o.createdAt).toLocaleString()}</time>
                      <button
                        className="button"
                        disabled={disabled || pending || !o.canUndo}
                        onClick={() => void undo(o)}
                      >
                        {ui("撤回这次编辑")}
                      </button>
                    </div>
                  ))}
                  <nav>
                    <button
                      className="button"
                      disabled={disabled || historyOffset === 0}
                      onClick={() =>
                        void readHistory(
                          draft.id,
                          Math.max(0, historyOffset - 50),
                        ).catch((e) => setError(message(e)))
                      }
                    >
                      {ui("上一页")}
                    </button>
                    <button
                      className="button"
                      disabled={disabled || historyOffset + 50 >= historyTotal}
                      onClick={() =>
                        void readHistory(draft.id, historyOffset + 50).catch(
                          (e) => setError(message(e)),
                        )
                      }
                    >
                      {ui("下一页")}
                    </button>
                  </nav>
                </details>
              )}
            </>
          )}
          {!loading && !items.length && (
            <p className="project-muted">
              {ui("为这个项目创建一个研究板，再添加卡片。")}
            </p>
          )}
        </div>
      )}
      {exportBoard && (
        <BoardExportDialog
          key={`${exportBoard.id}:${exportBoard.version}`}
          boardId={exportBoard.id}
          version={exportBoard.version}
          onClose={() => setExportBoard(undefined)}
        />
      )}
    </section>
  );
}
