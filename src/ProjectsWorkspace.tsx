import { readProjectView, writeProjectView } from "./projectViewState";
import { FloatingProjectPanel, type FloatingProjectPanelHandle } from "./FloatingProjectPanel";
import { createPortal } from "react-dom";
import { ProjectGraph } from "./ProjectGraph";



import type { ContentAnchor } from "./search/anchors";
import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  FolderKanban,
  RefreshCw,
  Archive,
  Pencil,
} from "lucide-react";
import {
  api,
  message,
} from "./api";
import { t as ui, tf, msg, type UiCopy } from "./i18n";
import { GlideSelect } from "./GlideSelect";
import {
  projectApi,
  type Project,
  type ProjectMemberDetail,
} from "./projects";
import "./projects.css";

export function ProjectsWorkspace({
  active,
  libraryId = "default",
  createRequest = 0,
  onRead,
  onInspect,
  showPhysicsControls = false,
  edgeStyle,
  singleFocus = false,
  onClearFileDetails,
  ask,
  onDraftChange,
}: {
  active: boolean;
  libraryId?: string;
  createRequest?: number;
  onRead: (id: string, anchor?: ContentAnchor) => void;
  onInspect?: (id: string) => void;
  showPhysicsControls?: boolean;
  edgeStyle?: "curve" | "straight";
  singleFocus?: boolean;
  onClearFileDetails?: () => void;
  ask: (title: UiCopy, text: UiCopy, label?: UiCopy) => Promise<boolean>;
  onDraftChange: (dirty: boolean) => void;
}) {
  const layoutBounds = useRef<HTMLDivElement>(null);
  const [projects, setProjects] = useState<Project[]>([]);
  const workspaceView = "graph";
  const graphPanel = useRef<FloatingProjectPanelHandle>(null);
  const lastProjectKey = `shiqian-project-view:v1:${libraryId}:last`;
  const [sidebarHost, setSidebarHost] = useState<HTMLDivElement | null>(null);
  const [graphSidebar, setGraphSidebar] = useState<HTMLDivElement | null>(null);
  const [pid, setPid] = useState(() => { const saved = readProjectView<unknown>(lastProjectKey, ""); return typeof saved === "string" ? saved : ""; });
  useEffect(() => { if (pid && projects.some(p => p.id === pid)) writeProjectView(lastProjectKey, pid); }, [pid, projects, lastProjectKey]);
  const [detail, setDetail] = useState<{
    project: Project;
    members: ProjectMemberDetail[];
    total: number;
  }>();
  const [offset, setOffset] = useState(0);
  const [creating, setCreating] = useState(false);
  const [name, setName] = useState("");
  const [goal, setGoal] = useState("");
  const [editing, setEditing] = useState("");
  const [draft, setDraft] = useState({
    name: "",
    goal: "",
    intent: "",
    state: "reference",
  });
  const [busy, setBusy] = useState(false);
  const lock = useRef(false);
  const [loading, setLoading] = useState(false);
  const [listLoading, setListLoading] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState<UiCopy>("");
  const [changed, setChanged] = useState(false);
  const listEpoch = useRef(0),
    detailEpoch = useRef(0);
  const initialized = useRef(false);
  const dirty = !!editing || (creating && !!(name || goal));
  useEffect(() => {
    onDraftChange(dirty);
  }, [dirty, onDraftChange]);
  const p = detail?.project;
  const canWrite = !!p && !busy && !loading && !editing;
  async function loadList() {
    const epoch = ++listEpoch.current;
    setListLoading(true);
    try {
      const all: Project[] = [];
      let total = 0;
      do {
        const result = await projectApi.list({
          offset: all.length,
          limit: 100,
        });
        if (epoch !== listEpoch.current) return;
        total = result.total;
        all.push(...result.projects);
        if (!result.projects.length) break;
      } while (all.length < total);
      setProjects(all);
      if (!creating && !all.some(p => p.id === pid)) setPid(all[0]?.id ?? "");
    } catch (e) {
      if (epoch === listEpoch.current) setError(message(e));
    } finally {
      if (epoch === listEpoch.current) setListLoading(false);
    }
  }
  async function loadDetail(id = pid, page = offset) {
    if (!id) return;
    const epoch = ++detailEpoch.current;
    setLoading(true);
    try {
      const result = await projectApi.get({ id, offset: page, limit: 50 });
      if (epoch === detailEpoch.current) {
        setDetail(result);
        setChanged(false);
      }
    } catch (e) {
      if (epoch === detailEpoch.current) {
        setDetail(undefined);
        setError(message(e));
      }
    } finally {
      if (epoch === detailEpoch.current) setLoading(false);
    }
  }
  useEffect(() => {
    if (active && !initialized.current) {
      initialized.current = true;
      void loadList();
    }
  }, [active]);
  useEffect(() => {
    setDetail(undefined);
    setError("");
    if (pid) void loadDetail(pid, offset);
    else ++detailEpoch.current;
  }, [pid, offset]);
  useEffect(() => {
    let disposed = false;
    const unlisten = listen("library-changed", () => {
      if (!disposed) setChanged(true);
    });
    return () => {
      disposed = true;
      void unlisten.then((f) => f());
    };
  }, []);
  useEffect(
    () => () => {
      ++listEpoch.current;
      ++detailEpoch.current;
    },
    [],
  );
  async function work(action: () => Promise<void>) {
    if (lock.current) return;
    lock.current = true;
    setBusy(true);
    setError("");
    setNotice("");
    try {
      await action();
    } catch (e) {
      setError(message(e));
    } finally {
      setBusy(false);
      lock.current = false;
    }
  }
  const handledCreate = useRef(0);
  useEffect(() => {
    if (!active || busy || createRequest <= handledCreate.current) return;
    handledCreate.current = createRequest;
    void work(async () => {
      if (
        dirty &&
        !(await ask(
          msg("放弃未保存的修改？"),
          msg("切换项目会放弃当前编辑框中的草稿。"),
          msg("放弃修改"),
        ))
      )
        return;
      setEditing("");
      setCreating(true);
      setName("");
      setGoal("");
    });
  }, [active, createRequest, busy]);
  async function choose(id: string) {
    if (
      dirty &&
      !(await ask(
        msg("放弃未保存的修改？"),
        msg("切换项目会放弃当前编辑框中的草稿。"),
        msg("放弃修改"),
      ))
    )
      return;
    onClearFileDetails?.();
    setEditing("");
    setCreating(false);
    setOffset(0);

    setPid(id);
    setNotice("");
    setError("");
  }
  async function refresh() {
    if (
      dirty &&
      !(await ask(
        msg("放弃未保存的修改？"),
        msg("重新加载会用已保存内容替换当前草稿。"),
        msg("放弃修改"),
      ))
    )
      return;
    setEditing("");
    setCreating(false);
    setError("");
    await Promise.all([loadList(), loadDetail()]);
  }
  return (
    <section
      className="projects-workspace"
      aria-label={ui("项目工作区")}
      onKeyDown={(e) => {
        if (
          (e.ctrlKey || e.metaKey) &&
          ["a", "z"].includes(e.key.toLowerCase())
        )
          e.stopPropagation();
      }}
    >
      <div ref={layoutBounds} className={`projects-layout ${workspaceView === "graph" && !creating ? "is-floating-graph" : ""}`}>
        <FloatingProjectPanel heightStorageKey="shiqian-project-graph-panel-height" panelControl={graphPanel} bounds={layoutBounds} floating={workspaceView === "graph" && !creating} projectName={p?.name} projectState={p?.state}>
          <div className="project-switcher">
            <GlideSelect
              ariaLabel={ui("项目列表")}
              value={pid}
              disabled={busy || listLoading || !projects.length}
              onChange={(value) => void choose(value)}
              options={(["active", "archived"] as const).flatMap((state) =>
                projects
                  .filter((project) => project.state === state)
                  .map((project) => ({
                    value: project.id,
                    label: project.name,
                    group: ui(state === "active" ? "进行中" : "已归档"),
                  })),
              )}
            />
            <button
              className="button project-action-button"
              aria-label={ui("刷新项目")}
              data-tooltip={ui("刷新项目")}
              disabled={busy || !p}
              onClick={() => void refresh()}
            >
              <RefreshCw size={15} />
            </button>
          </div>
          <div className="project-sidebar-summary" ref={setSidebarHost} />
          <div
            className="project-sidebar-graph"
            hidden={creating || workspaceView !== "graph"}
            ref={setGraphSidebar}
          />
        </FloatingProjectPanel>
        <div
          className={`project-detail ${!creating && p && workspaceView === "graph" ? "is-graph" : ""}`}
          aria-busy={loading || busy}
        >
          {sidebarHost &&
            createPortal(
              <>
                {error && (
                  <div className="project-alert" role="alert">
                    <p>{error}</p>
                    <button
                      className="button"
                      disabled={busy}
                      onClick={() => void refresh()}
                    >
                      <RefreshCw size={14} />
                      {ui("重新加载项目")}
                    </button>
                  </div>
                )}
                {notice && (
                  <p className="project-notice" role="status">
                    {ui(notice)}
                  </p>
                )}
              </>,
              sidebarHost,
            )}
          {creating ? (
            <form
              className="project-editor project-create"
              onSubmit={(e) => {
                e.preventDefault();
                void work(async () => {
                  const result = await projectApi.create({ name, goal });
                  setCreating(false);
                  setPid(result.project.id);
                  setOffset(0);
                  await loadList();
                  setNotice(
                    msg("项目已创建，可从所选资料、集合或标签添加成员。"),
                  );
                });
              }}
            >
              <h2>{ui("新建项目")}</h2>
              <label>
                {ui("项目名称")}
                <input
                  aria-label={ui("项目名称")}
                  autoFocus
                  required
                  maxLength={240}
                  value={name}
                  onChange={(e) => setName(e.target.value)}
                  disabled={busy}
                />
              </label>
              
              <></>
              <div className="project-actions">
                <button
                  type="submit"
                  className="button primary"
                  disabled={busy || !name.trim()}
                >
                  {ui("创建项目")}
                </button>
                <button
                  type="button"
                  className="button"
                  disabled={busy}
                  onClick={() => setCreating(false)}
                >
                  {ui("取消")}
                </button>
              </div>
            </form>
          ) : p ? (
            <>
              {sidebarHost &&
                createPortal(
                  <>
                    <header className="project-title">
                      <div>
                        <h2>{p.name}</h2>
                        <span className="project-state">
                          {p.state === "active" ? ui("进行中") : ui("已归档")}
                        </span>
                      </div>
                      <div className="project-actions">
                        <button
                          className="button project-action-button"
                          disabled={!canWrite}
                          aria-label={ui("编辑项目")}
                          data-tooltip={ui("编辑项目")}
                          onClick={() => {
                            setDraft({
                              name: p.name,
                              goal: p.goal,
                              intent: "",
                              state: p.state,
                            });
                            setEditing("project");
                          }}
                        >
                          <Pencil size={15} />
                        </button>
                        <button
                          className="button project-action-button"
                          disabled={!canWrite}
                          aria-label={ui(
                            p.state === "active" ? "归档项目" : "恢复项目",
                          )}
                          data-tooltip={ui(
                            p.state === "active" ? "归档项目" : "恢复项目",
                          )}
                          onClick={() =>
                            void work(async () => {
                              await projectApi.update({
                                id: p.id,
                                expectedVersion: p.version,
                                name: p.name,
                                goal: p.goal,
                                state:
                                  p.state === "active" ? "archived" : "active",
                              });
                              await Promise.all([loadDetail(), loadList()]);
                            })
                          }
                        >
                          <Archive size={15} />
                        </button>
                      </div>
                    </header>
                    {changed && !loading && (
                      <p className="project-muted" role="status">
                        {ui("资料库已更新；刷新可查看最新项目内容。")}
                      </p>
                    )}
                    {editing === "project" ? (
                      <form
                        className="project-editor"
                        onSubmit={(e) => {
                          e.preventDefault();
                          void work(async () => {
                            await projectApi.update({
                              id: p.id,
                              expectedVersion: p.version,
                              name: draft.name,
                              goal: draft.goal,
                              state: p.state,
                            });
                            setEditing("");
                            await Promise.all([loadDetail(), loadList()]);
                            setNotice(msg("项目已保存"));
                          });
                        }}
                      >
                        <label>
                          {ui("项目名称")}
                          <input
                            aria-label={ui("项目名称")}
                            required
                            value={draft.name}
                            disabled={busy}
                            onChange={(e) =>
                              setDraft({ ...draft, name: e.target.value })
                            }
                          />
                        </label>
                        
                        <div className="project-actions">
                          <button
                            className="button primary"
                            disabled={busy || !draft.name.trim()}
                          >
                            {ui("保存项目")}
                          </button>
                          <button
                            className="button"
                            type="button"
                            disabled={busy}
                            onClick={() => setEditing("")}
                          >
                            {ui("取消")}
                          </button>
                        </div>
                      </form>
                    ) : null}
                  </>,
                  sidebarHost,
                )}
              <div
                className="project-graph-stage"
                hidden={workspaceView !== "graph"}
              >
                <ProjectGraph
                  key={p.id}
                  memoryNamespace={libraryId}
                  project={p}
                  sidebarTarget={graphSidebar}
                  panelControl={graphPanel}
                  showPhysicsControls={showPhysicsControls}
                  edgeStyle={edgeStyle}
                  singleFocus={singleFocus}
                  refreshVersion={p.version}
                  onRead={onRead}
                  onInspect={onInspect}
                />
              </div>
            </>
          ) : loading ? (
            <p role="status">{ui("正在加载项目…")}</p>
          ) : !error ? (
            <div className="project-empty">
              <FolderKanban size={32} />
              <h2>{ui("让资料围绕一个目标")}</h2>
              <></>
            </div>
          ) : null}
        </div>
      </div>
    </section>
  );
}
