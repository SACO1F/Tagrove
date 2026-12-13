import { readProjectView, writeProjectView } from "./projectViewState";
import { FloatingProjectPanel, type FloatingProjectPanelHandle } from "./FloatingProjectPanel";
import { Expand, Maximize, Minimize, Minus, PanelLeft, Plus } from "lucide-react";
import { GraphForcePanel } from "./GraphForcePanel";
import { defaultForces } from "./graphPhysics";
import { GraphEdgesMask } from "./GraphEdgesMask";
import {
  graphRouteBoxes,
  routeGraphEdges,
  type GraphEdgeStyle,
} from "./graphRouting";
import { GlideSelect } from "./GlideSelect";
import {
  graphCardHeight,
  hasConfirmedGraphTags,
  outwardPosition,
  fanSlot,
} from "./graphLayout";
import { createPortal } from "react-dom";
import type { ReactNode, RefObject } from "react";
import { useGraphPresence } from "./useGraphPresence";
import {
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import {
  ReactFlow,
  BaseEdge,
  type EdgeProps,
  useReactFlow,
  Background,
  Controls,
  ControlButton,
  useStore,
  Handle,
  Position,
  type NodeProps,
  type Node,
  type Edge,
} from "@xyflow/react";
import "@xyflow/react/dist/style.css";
import { api, message, type LocalFile } from "./api";
import { Preview } from "./preview";
import { projectApi, type Project, type ProjectMemberDetail } from "./projects";
import type { ContentAnchor } from "./search/anchors";
import { t as ui, tf } from "./i18n";
import "./project-graph.css";
import { useGraphPhysics } from "./useGraphPhysics";
import { GraphCamera as FitGraph } from "./GraphCamera";
import { useCardFeedback } from "./useCardFeedback";
type GraphNode = Node<
  {
    label: string;
    fileId?: string;
    expanded?: boolean;
    pending?: boolean;
    picked?: boolean;
    onActivate?: () => void;
    fanProgress?: number;
    edgeBox?: {
      x: number;
      y: number;
      width: number;
      height: number;
      radius: number;
    };
  },
  "project" | "material" | "category"
>;
function NodeHandles() {
  return (
    <>
      <Handle type="target" position={Position.Top} />
      <Handle type="source" position={Position.Bottom} />
    </>
  );
}
function ProjectNode({ data }: NodeProps<GraphNode>) {
  return (
    <div className="graph-project-core">
      <NodeHandles />
      <span>{data.label}</span>
    </div>
  );
}
function MaterialNode({ data }: NodeProps<GraphNode>) {
  const [file, setFile] = useState<LocalFile>();
  useEffect(() => {
    let alive = true;
    void api<LocalFile>("file", { id: data.fileId })
      .then((value) => {
        if (alive) setFile(value);
      })
      .catch(() => {});

    return () => {
      alive = false;
    };
  }, [data.fileId]);
  const feedback = useCardFeedback(data.onActivate);
  const gesture = useRef({ x: 0, y: 0, moved: false });
  const isImage = file
    ? file.kind === "image"
    : /\.(png|jpe?g|gif|webp|bmp|tiff?|avif|ico|svg|heic)$/i.test(data.label);
  return (
    <div
      className="graph-material-motion"
      style={{
        transform: `scale(${0.36 + 0.64 * Number(data.fanProgress ?? 1)})`,
      }}
    >
      <NodeHandles />
      <span
        className="graph-card-drag"
        title={ui("拖动文件节点")}
        aria-hidden="true"
      />
      <button
        ref={feedback.ref}
        type="button"
        aria-label={data.label}
        aria-pressed={data.picked === true}
        className={`graph-material nopan ${isImage ? "graph-material-image" : ""}`}
        onPointerDown={(event) => {
          gesture.current = { x: event.clientX, y: event.clientY, moved: false };
          feedback.press();
        }}
        onPointerMove={event => { if (event.buttons && Math.hypot(event.clientX - gesture.current.x, event.clientY - gesture.current.y) > 5) gesture.current.moved = true; }}
        onKeyDown={(event) => event.stopPropagation()}
        onClick={(event) => {
          event.stopPropagation();
          if (!gesture.current.moved || event.detail === 0) feedback.activate();
        }}
      >
        <span className="graph-card-pulse" aria-hidden="true" />
        <div className="graph-material-art">
          {file ? (
            <Preview file={file} />
          ) : (
            <span>{data.label.split(".").pop()?.toUpperCase()}</span>
          )}
        </div>
        {!isImage && <div className="graph-material-caption">{data.label}</div>}
      </button>
    </div>
  );
}

function GroupNode({ id, data }: NodeProps<GraphNode>) {
  const clickStart = useRef<{ x: number; y: number } | null>(null);
  const body = useRef<HTMLDivElement>(null);
  const { updateNodeData } = useReactFlow();
  useLayoutEffect(() => {
    const element = body.current;
    if (!element) return;
    const measure = () => {
      const width = element.offsetWidth,
        height = element.offsetHeight;
      const edgeBox = {
        x: (190 - width) / 2,
        y: (200 - height) / 2,
        width,
        height,
        radius: Math.min(40, height / 2),
      };
      updateNodeData(id, { edgeBox });
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  }, [id, data.label, updateNodeData]);
  return (
    <div
      className="graph-group-node"
      data-expanded={data.expanded === true}
      data-pending={data.pending === true}
    >
      <NodeHandles />
      <div
        ref={body}
        role="button"
        tabIndex={0}
        aria-expanded={data.expanded === true}
        aria-busy={data.pending === true}
        title={ui(data.expanded ? "点击收起，拖动移动节点" : "点击展开，拖动移动节点")}
        onPointerDown={(event) => { clickStart.current = { x: event.clientX, y: event.clientY }; }}
        onClick={(event) => {
          event.stopPropagation();
          const start = clickStart.current;
          if (!start || Math.hypot(event.clientX-start.x,event.clientY-start.y) <= 5) data.onActivate?.();
        }}
        onKeyDown={(event) => {
          if (event.key === "Enter" || event.key === " ") {
            event.preventDefault();
            event.stopPropagation();
            data.onActivate?.();
          }
        }}
      >
        <span>{data.label}</span>
        <span className="graph-expand-mark" aria-hidden="true">
          +
        </span>
      </div>
    </div>
  );
}
const graphNodeTypes = {
  project: ProjectNode,
  category: GroupNode,
  material: MaterialNode,
};
function RoutedEdge({
  id,
  data,
  style,
  source,
  target,
}: EdgeProps<Edge<{ path: string; maskId?: string }>>) {
  return (
    <g data-route-source={source} data-route-target={target}>
      <BaseEdge
        id={id}
        path={data?.path ?? ""}
        style={{
          ...style,
          mask: data?.maskId ? `url(#${data.maskId})` : undefined,
        }}
        interactionWidth={0}
      />
    </g>
  );
}
const graphEdgeTypes = { routed: RoutedEdge };
function radialPosition(index: number, total: number) {
  let remaining = index,
    ring = 0,
    capacity = 8;
  while (remaining >= capacity) {
    remaining -= capacity;
    ring++;
    capacity = 8 + ring * 6;
  }
  const occupied = Math.min(capacity, total - (index - remaining));
  const angle =
    -Math.PI / 2 + (remaining * 2 * Math.PI) / occupied + ring * 0.16;
  const radius = 400 + ring * 330;
  return {
    x: Math.cos(angle) * radius - 95,
    y: Math.sin(angle) * radius - 100,
  };
}
function GraphControls({
  fit,
  togglePanel,
  toggleAll,
  allExpanded,
  hasGroups,
}: {
  fit: () => void;
  togglePanel: () => void;
  toggleAll: () => void;
  allExpanded: boolean;
  hasGroups: boolean;
}) {
  const { zoomIn, zoomOut } = useReactFlow();
  const atMinimum = useStore((state) => state.transform[2] <= state.minZoom);
  const atMaximum = useStore((state) => state.transform[2] >= state.maxZoom);
  const toggleLabel = ui(allExpanded ? "收起全部节点" : "展开全部节点");
  const ToggleIcon = allExpanded ? Minimize : Expand;

  return (
    <Controls
      className="graph-keyboard-controls"
      aria-label={ui("图谱操作")}
      showZoom={false}
      showFitView={false}
      showInteractive={false}
      position="bottom-left"
      orientation="horizontal"
    >
      <ControlButton aria-label={ui("放大画布")} data-tooltip={ui("放大画布")} data-tooltip-placement="top"
        disabled={atMaximum} onClick={() => void zoomIn()}><Plus size={16} /></ControlButton>
      <ControlButton aria-label={ui("缩小画布")} data-tooltip={ui("缩小画布")} data-tooltip-placement="top"
        disabled={atMinimum} onClick={() => void zoomOut()}><Minus size={16} /></ControlButton>
      <ControlButton aria-label={ui("居中并适应窗口")} aria-keyshortcuts="F" data-tooltip={ui("居中并适应窗口")}
        data-tooltip-shortcut="F" data-tooltip-placement="top" onClick={fit}><Maximize size={15} /></ControlButton>
      <ControlButton aria-label={ui("展开或收起悬浮栏")} aria-keyshortcuts="Tab" data-tooltip={ui("展开或收起悬浮栏")}
        data-tooltip-shortcut="Tab" data-tooltip-placement="top" onClick={togglePanel}><PanelLeft size={15} /></ControlButton>
      <ControlButton aria-label={toggleLabel} aria-keyshortcuts="Alt+E" data-tooltip={toggleLabel}
        data-tooltip-shortcut="Alt+E" data-tooltip-placement="top" disabled={!hasGroups} onClick={toggleAll}><ToggleIcon size={15} /></ControlButton>
    </Controls>
  );
}

export function ProjectGraph({
  project,
  memoryNamespace = "default",
  refreshVersion,
  onRead,
  onInspect,
  libraryFiles,
  entryFileId,
  libraryTotal,
  sidebarTarget,
  panelControl,
  showPhysicsControls = false,
  edgeStyle,
  singleFocus = false,
  onMore,
  hasMore,
  loadingMore,
  prepareExpansion,
}: {
  memoryNamespace?: string;
  prepareExpansion?: (groupId: string) => Promise<void>;
  sidebarTarget?: HTMLElement | null;
  panelControl?: RefObject<FloatingProjectPanelHandle | null>;
  showPhysicsControls?: boolean;
  edgeStyle?: GraphEdgeStyle;
  singleFocus?: boolean;
  onMore?: () => void;
  hasMore?: boolean;
  loadingMore?: boolean;
  libraryFiles?: LocalFile[];
  entryFileId?: string;
  libraryTotal?: number;
  project: Project;
  refreshVersion: number;
  onRead: (id: string, anchor?: ContentAnchor) => void;
  onInspect?: (id: string) => void;
}) {
  const [libraryTools, setLibraryTools] = useState<HTMLDivElement | null>(null);
  const activeEdgeStyle = edgeStyle ?? "curve";
  const libraryBounds = useRef<HTMLDivElement>(null);
  const libraryPanel = useRef<FloatingProjectPanelHandle>(null);
  const [fitRequest, setFitRequest] = useState(0);
  const fit = () => setFitRequest((request) => request + 1);
  const togglePanel = () => (panelControl ?? libraryPanel).current?.toggle();
  const maskId = "graph-lines-" + useId().replace(/[^a-zA-Z0-9_-]/g, "");
  const [members, setMembers] = useState<ProjectMemberDetail[]>([]),
    [total, setTotal] = useState(0),
    [selected, setSelected] = useState(""),
    [search, setSearch] = useState(""),
    [error, setError] = useState(""),
    [loading, setLoading] = useState(true);
  const [readLimit, setReadLimit] = useState(200);
  const [groupLimit, setGroupLimit] = useState(60);
  const [metadata, setMetadata] = useState<LocalFile[]>([]);
  // Capture the handoff once. Later clicks and collapses belong to the graph.
  const [entry] = useState(() => libraryFiles ? entryFileId : undefined);
  const pendingEntry = useRef(entry);
  const viewMemoryKey = `shiqian-project-view:v1:${memoryNamespace}:${project.id}`;
  const [savedView] = useState(() => libraryFiles ? null : readProjectView<{ expanded?: unknown; groupMode?: string; nodeLimit?: number } | null>(viewMemoryKey, null));
  const [nodeLimit, setNodeLimit] = useState(() => typeof savedView?.nodeLimit === "number" && Number.isFinite(savedView.nodeLimit) ? Math.max(60, Math.min(5000, savedView.nodeLimit)) : 60);
  const [groupMode, setGroupMode] = useState("tags");
  const [expanded, setExpanded] = useState<Set<string>>(() => new Set(Array.isArray(savedView?.expanded) ? savedView.expanded.filter((id): id is string => typeof id === "string") : []));
  useEffect(() => { if (!libraryFiles) writeProjectView(viewMemoryKey, { groupMode, expanded: [...expanded], nodeLimit }); }, [viewMemoryKey, groupMode, expanded, nodeLimit, libraryFiles]);
  const projectSnapshot = libraryFiles ? undefined : project;
  useEffect(() => {
    let alive = true;
    setLoading(true);
    setError("");
    void (async () => {
      if (libraryFiles) {
        setMembers(
          libraryFiles.map((file) => ({
            projectId: project.id,
            fileId: file.id,
            name: file.name,
            intent: "",
            state: "reference",
            version: 1,
            addedAt: 0,
            fileVersion: file.version,
            fileStatus: file.status,
            removed: false,
          })),
        );
        setMetadata(libraryFiles);
        setTotal(libraryTotal ?? libraryFiles.length);
        setLoading(false);
        return;
      }
      const all: ProjectMemberDetail[] = [];
      let count = 0;
      do {
        const page = await projectApi.get({
          id: project.id,
          offset: all.length,
          limit: 50,
        });
        if (!alive) return;
        count = page.total;
        all.push(...page.members);
        if (!page.members.length) break;
      } while (all.length < count && all.length < readLimit);
      const files: LocalFile[] = [];
      for (let start = 0; start < all.length; start += 10) {
        if (!alive) return;
        const batch = await Promise.all(
          all
            .slice(start, start + 10)
            .map((member) =>
              api<LocalFile>("file", { id: member.fileId }).catch(
                () => undefined,
              ),
            ),
        );
        files.push(...batch.filter((file): file is LocalFile => !!file));
      }
      if (alive) {
        setMetadata(files);
        setMembers(all);
        setTotal(count);

        setSelected("");
      }
    })()
      .catch((e) => {
        if (alive) setError(message(e));
      })
      .finally(() => {
        if (alive) setLoading(false);
      });
    return () => {
      alive = false;
    };
  }, [
    projectSnapshot,
    project.id,
    refreshVersion,
    libraryFiles,
    libraryTotal,
    readLimit,
  ]);
  const visible = members.filter((m) =>
    m.name.toLocaleLowerCase().includes(search.toLocaleLowerCase()),
  );
  const positions = useRef(new Map<string, { x: number; y: number }>());
  const groups = useMemo(() => {
    const result = new Map<
      string,
      { id: string; name: string; members: ProjectMemberDetail[] }
    >();
    for (const member of visible) {
      const file = metadata.find((file) => file.id === member.fileId);
      const confirmed = hasConfirmedGraphTags(file);
      if (!confirmed && member.fileId !== entry) continue;
      // Locate an unfiled selection without projecting unconfirmed AI tags.
      const categories =
        groupMode === "tags"
          ? confirmed && file?.tags?.length
            ? file.tags.map((tag) => ({ id: tag.id, name: tag.name }))
            : [{ id: "untagged", name: ui("待整理") }]
          : [
              {
                id: file?.parent || "unknown",
                name:
                  file?.parent?.split(/[\\/]/).filter(Boolean).pop() ||
                  ui("未分类"),
              },
            ];
      for (const category of categories) {
        const id = "group:" + groupMode + ":" + category.id;
        if (!result.has(id))
          result.set(id, { id, name: category.name, members: [] });
        result.get(id)!.members.push(member);
      }
    }
    const ordered = [...result.values()];
    // Keep the existing graph budgets even when the file falls past the first page.
    if (entry) {
      const index = ordered.findIndex(group =>
        group.members.some(member => member.fileId === entry),
      );
      if (index >= 0) {
        const group = ordered[index];
        if (index >= groupLimit) ordered.unshift(...ordered.splice(index, 1));
        const at = group.members.findIndex(member => member.fileId === entry);
        if (at >= nodeLimit) group.members.unshift(...group.members.splice(at, 1));
      }
    }
    return ordered;
  }, [members, metadata, search, groupMode, entry, groupLimit, nodeLimit]);
  useLayoutEffect(() => {
    const id = pendingEntry.current;
    if (!id) return;
    const parent = groups.find(group => group.members.some(m => m.fileId === id));
    if (!parent) return;
    pendingEntry.current = undefined;
    setExpanded(previous => new Set(previous).add(parent.id));
    setSelected("file:" + id);
  }, [groups]);
  const [pendingGroups, setPendingGroups] = useState(new Set<string>());
  const expansionTickets = useRef(new Map<string, symbol>());
  useEffect(() => {
    expansionTickets.current.clear();
    setPendingGroups(new Set());
    return () => expansionTickets.current.clear();
  }, [project.id, groupMode, search]);
  async function prepareGroup(id: string) {
    // A second click while loading keeps the original request alive.
    if (expansionTickets.current.has(id)) return false;
    if (!expanded.has(id) && prepareExpansion) {
      setError("");
      const ticket = Symbol(id);
      expansionTickets.current.set(id, ticket);
      setPendingGroups((previous) => new Set([...previous, id]));
      try {
        await prepareExpansion(id);
      } catch (failure) {
        if (expansionTickets.current.get(id) === ticket) {
          setError(message(failure));
          setPendingGroups((previous) => {
            const next = new Set(previous);
            next.delete(id);
            return next;
          });
          expansionTickets.current.delete(id);
        }
        return false;
      } finally {
        if (expansionTickets.current.get(id) === ticket)
          setPendingGroups((previous) => {
            const next = new Set(previous);
            next.delete(id);
            return next;
          });
      }
      if (expansionTickets.current.get(id) !== ticket) return false;
      expansionTickets.current.delete(id);
    }
    return true;
  }
  async function toggleGroup(id: string) {
    setSelected(id);
    if (!(await prepareGroup(id))) return;
    setExpanded((previous) => {
      const next = new Set(previous);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }
  const canExpandAll = groups.some((group, index) =>
    index >= groupLimit || !expanded.has(group.id) || group.members.length > nodeLimit,
  );
  const allExpanded = groups.length > 0 && !canExpandAll;
  const toggleAll = () => {
    if (!groups.length) return;
    if (allExpanded) {
      setExpanded(new Set());
      setSelected("");
      return;
    }
    setGroupLimit((limit) => Math.max(limit, groups.length));
    setNodeLimit((limit) => groups.reduce((maximum, group) => Math.max(maximum, group.members.length), limit));
    if (!prepareExpansion) {
      setExpanded((previous) => new Set([...previous, ...groups.map((group) => group.id)]));
      return;
    }
    for (const group of groups) {
      if (expanded.has(group.id)) continue;
      void prepareGroup(group.id).then((ready) => {
        if (ready) setExpanded((previous) => new Set([...previous, group.id]));
      });
    }
  };
  const shortcuts = useRef({ fit, togglePanel, toggleAll });
  shortcuts.current = { fit, togglePanel, toggleAll };
  useEffect(() => {
    const handleShortcut = (event: KeyboardEvent) => {
      const canvas = libraryBounds.current;
      const target = event.target instanceof Element ? event.target : null;
      if (
        !canvas?.clientWidth || !canvas.clientHeight || !target ||
        event.defaultPrevented || event.isComposing || event.ctrlKey || event.metaKey ||
        target.closest("input, textarea, select, [contenteditable]:not([contenteditable='false']), [role='combobox']") ||
        document.querySelector(".modal-backdrop, .glide-select-menu:not(.is-closing)")
      ) return;
      const key = event.key.toLowerCase();
      const fromCanvas = target === canvas || target === document.body ||
        target.matches(".view-controls [aria-pressed='true'], .file-area.is-graph-view, .project-float-grip, .project-dock-capsule, .project-dock-ear");
      const command = !event.altKey && !event.shiftKey && key === "tab" && fromCanvas
        ? shortcuts.current.togglePanel
        : event.altKey && !event.shiftKey && key === "e"
          ? shortcuts.current.toggleAll
          : !event.altKey && !event.shiftKey && key === "f"
            ? shortcuts.current.fit
            : undefined;
      if (!command) return;
      event.preventDefault();
      if (!event.repeat) command();
    };
    document.addEventListener("keydown", handleShortcut);
    return () => document.removeEventListener("keydown", handleShortcut);
  }, []);
  const owners = useRef(new Map<string, string>());
  const graph = useMemo(() => {
    const nodes: Node[] = [
      {
        id: "project",
        position: { x: -70, y: -70 },
        type: "project",
        data: { label: project.name },
        className: "project-root-node",
      },
    ];
    const edges: Edge[] = [];
    const visibleGroups = groups.slice(0, groupLimit);
    const desired = new Map<string, ProjectMemberDetail>();
    for (const group of visibleGroups)
      if (expanded.has(group.id))
        for (const member of group.members.slice(0, nodeLimit))
          desired.set("file:" + member.fileId, member);
    const nextOwners = new Map<string, string>();
    for (const [id, member] of desired) {
      const old = owners.current.get(id);
      const owner =
        visibleGroups.find(
          (group) =>
            group.id === old &&
            expanded.has(group.id) &&
            group.members.some((item) => item.fileId === member.fileId),
        ) ??
        visibleGroups.find(
          (group) =>
            expanded.has(group.id) &&
            group.members.some((item) => item.fileId === member.fileId),
        );
      if (owner) nextOwners.set(id, owner.id);
    }
    owners.current = nextOwners;
    visibleGroups.forEach((group, index) => {
      const position =
        positions.current.get(group.id) ??
        radialPosition(index, visibleGroups.length);
      nodes.push({
        id: group.id,
        type: "category",
        position,
        data: {
          label: group.name + " · " + group.members.length,
          expanded: expanded.has(group.id),
        },
        className: selected === group.id ? "is-picked" : "",
      });
      edges.push({
        id: "root:" + group.id,
        source: "project",
        target: group.id,
        type: "routed",
      });
      const owned = [...desired.entries()].filter(
        ([id]) => nextOwners.get(id) === group.id,
      );
      const heights = owned.map(([, member]) =>
        graphCardHeight(
          member.name,
          metadata.find((f) => f.id === member.fileId)?.kind,
        ),
      );
      const diameter = Math.hypot(190, Math.max(200, ...heights));
      const order = owned
        .map((_, i) => ({ i, ...fanSlot(i, owned.length, diameter) }))
        .sort((a, b) => a.ring - b.ring || a.order - b.order);
      owned.forEach(([id, member], index) => {
        const core = positions.current.get("project") ?? { x: -70, y: -70 };
        const destination = outwardPosition(
          { x: position.x + 95, y: position.y + 100 },
          { x: core.x + 70, y: core.y + 70 },
          index,
          owned.length,
          diameter,
          heights[index],
        );
        const dx = destination.x - position.x,
          dy = destination.y + heights[index] / 2 - position.y - 100;
        nodes.push({
          id,
          type: "material",
          position: destination,
          data: {
            label: member.name,
            fileId: member.fileId,
            boxHeight: graphCardHeight(
              member.name,
              metadata.find((file) => file.id === member.fileId)?.kind,
            ),
            layoutParentId: group.id,
            fanRank: order.findIndex((slot) => slot.i === index),
            fanRing: fanSlot(index, owned.length, diameter).ring,
            fanMaxPhi: Math.max(0, ...order.map((slot) => Math.abs(slot.phi))),
            fanCount: owned.length,
            layoutDistance: Math.hypot(dx, dy),
            layoutAngle:
              Math.atan2(dy, dx) -
              Math.atan2(
                position.y + 100 - core.y - 70,
                position.x + 95 - core.x - 70,
              ),
          },
          className: selected === id ? "is-picked" : "",
        });
      });
    });
    // 只创建一份文件节点；所有可见分类都补齐关系线。次要关系仅用于显示，不参与受力。
    for (const group of visibleGroups)
      for (const member of group.members) {
        const id = "file:" + member.fileId;
        if (desired.has(id))
          edges.push({
            id: group.id + ":" + id,
            source: group.id,
            target: id,
            type: "routed",
            data: { physics: nextOwners.get(id) === group.id },
          });
      }
    return { nodes, edges };
  }, [
    groups,
    expanded,
    selected,
    project.name,
    nodeLimit,
    groupLimit,
    metadata,
  ]);
  const forces = useRef(defaultForces);
  const {
    flowNodes,
    setFlowNodes,
    onNodesChange,
    flowEdges,
    transitioning,
    layoutTargets,
  } = useGraphPresence(graph, forces.current);
  // Keep hidden category coordinates across temporary filters.
  for (const node of flowNodes) positions.current.set(node.id, node.position);
  const physics = useGraphPhysics(
    flowNodes,
    flowEdges,
    setFlowNodes,
    transitioning,
  );
  useEffect(() => {
    const reset = () => { setSelected(""); physics.setHover(""); };
    const visibility = () => { if (document.hidden) reset(); };
    const element = physics.owner.current;
    const observer = new ResizeObserver(() => {
      if (element && !element.offsetHeight) reset();
    });
    if (element) observer.observe(element);
    window.addEventListener("blur", reset);
    document.addEventListener("visibilitychange", visibility);
    return () => {
      observer.disconnect();
      window.removeEventListener("blur", reset);
      document.removeEventListener("visibilitychange", visibility);
    };
  }, []);
  forces.current = physics.settings;
  const inSidebar = (content: ReactNode) =>
    libraryFiles
      ? libraryTools
        ? createPortal(content, libraryTools)
        : null
      : sidebarTarget
        ? createPortal(content, sidebarTarget)
        : content;
  const routed = useMemo(
    () => routeGraphEdges(flowNodes, flowEdges, activeEdgeStyle),
    [flowNodes, flowEdges, activeEdgeStyle],
  );
  const maskExtent = useMemo(() => graphRouteBoxes(flowNodes), [flowNodes]);
  // 退场文件不能继续挖空分类节点附近的主干线；稳定显示的弱化节点仍参与遮罩。
  const maskBoxes = useMemo(() => {
    const included = new Set(
      flowNodes
        .filter(
          (n) =>
            n.data.presenceExiting !== true &&
            !(
              n.data.presenceEntering === true &&
              Number(n.style?.opacity ?? 1) < 0.7
            ),
        )
        .map((n) => n.id),
    );
    return maskExtent.filter((box) => included.has(box.id));
  }, [flowNodes, maskExtent]);
  const nodeOpacity = new Map(
    flowNodes.map((node) => [node.id, Number(node.style?.opacity ?? 1)]),
  );
  const highlighted = physics.dragging ? "" : physics.hover || selected;
  const neighbors = new Set([highlighted]);
  if (highlighted)
    for (const edge of graph.edges)
      if (edge.source === highlighted || edge.target === highlighted) {
        neighbors.add(edge.source);
        neighbors.add(edge.target);
      }
  const selectedGroup = groups.find((group) => group.id === selected);
  const focusOnly =
    !physics.dragging &&
    singleFocus &&
    !!selectedGroup &&
    (!physics.hover || physics.hover === selected);
  const dimNode = (node: Node) =>
    focusOnly
      ? node.type === "category" &&
        node.id !== selected &&
        !expanded.has(node.id)
        ? 0.55
        : 1
      : highlighted && !neighbors.has(node.id)
        ? 0.45
        : 1;
  const dimEdge = (edge: Edge) =>
    focusOnly
      ? edge.source === "project" &&
        edge.target !== selected &&
        !expanded.has(edge.target)
        ? 0.55
        : 1
      : !highlighted
        ? 0.5
        : edge.source === highlighted || edge.target === highlighted
          ? 0.95
          : 0.1;
  return (
    <section
      ref={physics.owner}
      className={`project-graph ${libraryFiles ? "is-library-graph" : ""} ${sidebarTarget ? "is-full-stage" : ""} ${transitioning ? "is-transitioning" : ""} ${physics.dragging ? "is-dragging" : ""}`}
      aria-label={ui("项目图谱")}
    >
      {inSidebar(
        <>
          <div className="project-graph-toolbar">
            <input
              className="search-focus"
              aria-label={ui(libraryFiles ? "查找资料" : "查找项目资料")}
              placeholder={ui(libraryFiles ? "查找资料" : "查找项目资料")}
              value={search}
              onChange={(e) => setSearch(e.target.value)}
            />
            {libraryFiles && <GlideSelect
              ariaLabel={ui("图谱分组")}
              value={groupMode}
              onChange={(value) => {
                setGroupMode(value);
                setExpanded(new Set());
                setSelected("");
              }}
              options={[
                { value: "tags", label: ui("按标签") },
                { value: "folders", label: ui("按文件夹") },
              ]}
            />}
            <span>{tf("已加载 {0} / {1} 份资料", members.length, total)}</span>
          </div>
          {groups.length > 0 && (
            <nav className="project-tag-index" aria-label={ui(groupMode === "tags" ? "标签索引" : "文件夹")}>
              <h3>{ui(groupMode === "tags" ? "标签索引" : "文件夹")}</h3>
              {groups.map((group, index) => (
                <button key={group.id} className="project-index-item"
                  aria-expanded={expanded.has(group.id)} aria-busy={pendingGroups.has(group.id)}
                  onClick={() => {
                    setGroupLimit((limit) => Math.max(limit, index + 1));
                    void toggleGroup(group.id);
                  }}>
                  <span>{group.name}</span>
                  <small>{group.members.length}</small>
                </button>
              ))}
            </nav>
          )}
          {libraryFiles && hasMore && onMore && (
            <button className="button" disabled={loadingMore} onClick={onMore}>
              {ui("加载更多资料")}
            </button>
          )}
          {!libraryFiles && members.length < total && (
            <button
              className="button"
              onClick={() => setReadLimit((value) => value + 200)}
              disabled={loading}
            >
              {ui("加载更多资料")}
            </button>
          )}
          {groups.length > groupLimit && (
            <button
              className="button"
              onClick={() => setGroupLimit((value) => value + 60)}
            >
              {ui("更多分组")}
            </button>
          )}
          {selectedGroup && selectedGroup.members.length > nodeLimit && (
            <button
              className="button"
              onClick={() => {
                setExpanded(new Set([...expanded, selectedGroup.id]));
                setNodeLimit((value) => value + 60);
              }}
            >
              {ui("加载更多资料")}
            </button>
          )}
          {error && <p role="alert">{error}</p>}
          {loading && <p role="status">{ui("正在加载项目…")}</p>}
        </>,
      )}
      <div className="project-graph-layout">
        <div className="project-graph-canvas" ref={libraryBounds} tabIndex={0}
          aria-label={ui("图谱画布")}>
          {libraryFiles && (
            <FloatingProjectPanel heightStorageKey="shiqian-library-graph-panel-height" panelControl={libraryPanel} bounds={libraryBounds} floating title={ui("图谱")} projectName={project.name}><div className="graph-library-tools" ref={setLibraryTools} /></FloatingProjectPanel>
          )}
          <GraphEdgesMask id={maskId} boxes={maskBoxes} extent={maskExtent} />
          {showPhysicsControls && (
            <GraphForcePanel
              settings={physics.settings}
              tune={physics.tune}
              paused={physics.paused}
              onPause={() => physics.setPaused(!physics.paused)}
              onReset={physics.reset}
            />
          )}

          <ReactFlow
            nodeTypes={graphNodeTypes}
            edgeTypes={graphEdgeTypes}
            elevateEdgesOnSelect={false}
            elevateNodesOnSelect={false}
            nodes={flowNodes.map((node) => ({
              ...node,
              draggable: transitioning ? false : node.draggable,
              data: {
                ...node.data,
                pending: pendingGroups.has(node.id),
                picked: node.id === selected,
                onActivate: () => {
                  if (node.type === "category") {
                    void toggleGroup(node.id);
                    return;
                  }
                  setSelected(node.id);
                  const id = (node.data as Record<string, unknown>).fileId as
                    string | undefined;
                  if (id) (onInspect ?? onRead)(id);
                },
              },
              className: `${node.className ?? ""} ${highlighted && !neighbors.has(node.id) ? "is-unrelated" : ""}`,
              style: {
                ...node.style,
                opacity: Number(node.style?.opacity ?? 1) * dimNode(node),
              },
            }))}
            onNodesChange={onNodesChange}
            edges={flowEdges.map((edge) => ({
              ...edge,
              type: "routed",
              selectable: false,
              zIndex: 0,
              data: {
                ...edge.data,
                path: routed.get(edge.id)?.path ?? "",
                maskId,
              },
              style: {
                ...edge.style,
                stroke: highlighted && (edge.source === highlighted || edge.target === highlighted)
                  ? "var(--accent)" : "var(--graph-edge)",
                strokeWidth:
                  highlighted &&
                  (edge.source === highlighted || edge.target === highlighted)
                    ? 1.8
                    : expanded.has(edge.target) && edge.source === "project"
                      ? 1.8
                      : 1.2,
                opacity:
                  Number(edge.data?.presenceOpacity ?? 1) *
                  Math.min(
                    nodeOpacity.get(edge.source) ?? 1,
                    nodeOpacity.get(edge.target) ?? 1,
                  ) *
                  dimEdge(edge),
              },
            }))}
            minZoom={0.04}
            maxZoom={1.8}
            nodesConnectable={false}
            nodeDragThreshold={5}
            onNodeDragStart={(_, node) => physics.drag(node)}
            onNodeDrag={(_, node) => physics.drag(node)}
            onNodeDragStop={physics.finishDrag}
            onNodeMouseEnter={(_, node) => { if (!physics.dragging) physics.setHover(node.id); }}
            onNodeMouseLeave={() => physics.setHover("")}
            onNodeClick={(event, node) => {
              event.stopPropagation();
              if ((event.target as Element).closest(".graph-card-drag")) return;
              setSelected(node.id);
              if (node.type === "material") {
                const id = (node.data as Record<string, unknown>).fileId as
                  string | undefined;
                if (id) (onInspect ?? onRead)(id);
              }
              if (node.type === "category") void toggleGroup(node.id);
            }}
            onPaneClick={() => {
              setSelected("");
              physics.setHover("");
              libraryBounds.current?.focus({ preventScroll: true });
            }}
            onPaneMouseLeave={() => physics.setHover("")}
            proOptions={{ hideAttribution: true }}
          >
            <FitGraph
              planned={layoutTargets}
              current={flowNodes}
              fitRequest={fitRequest}
            />
            <Background gap={24} size={1.15} color="var(--graph-dot)" />
            <GraphControls fit={fit} togglePanel={togglePanel} toggleAll={toggleAll} allExpanded={allExpanded} hasGroups={groups.length > 0} />
          </ReactFlow>
        </div>
      </div>
    </section>
  );
}
