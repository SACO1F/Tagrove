import { useEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { api, message, type Query, type LocalFile } from "./api";
import { t as ui, tf } from "./i18n";
import "./visual-search.css";
import { ScanSearch } from "lucide-react";
import { GlideSelect } from "./GlideSelect";
import { projectApi, type Project } from "./projects";
import { listen } from "@tauri-apps/api/event";
type Page = {
  files: LocalFile[];
  total: number;
  hasMore: boolean;
  sessionId: string;
  fallbackReason?: string;
  visualCandidates: number;
  preference?: {
    applied: boolean;
    fallbackReason?: string;
    fallback?: { kind: string; reason?: string };
    explanation?: {
      kind: string;
      positive_sources?: number;
      negative_sources?: number;
      unavailable_targets?: number;
      omitted?: number;
      targets?: {
        targetId: string;
        name?: string;
        sourceId: string;
        decision: string;
        version: number;
      }[];
    };
  };
};
type ReuseStatus = {
  runner?: { available: boolean; installed: boolean };
  queryService?: { enabled?: boolean; paused?: boolean; error?: string };
};
type Task = {
  busy: boolean;
  state: string;
  total: number;
  completed: number;
  written: number;
  cached: number;
  failed: number;
  remaining: number;
  error: string;
};
export function VisualSearch({
  query,
  onPreview,
}: {
  query: Query;
  onPreview: (f: LocalFile) => void;
}) {
  const [expanded, setExpanded] = useState(false),
    [description, setDescription] = useState(""),
    [path, setPath] = useState("");
  const [runnerPath, setRunnerPath] = useState("");
  const [reuse, setReuse] = useState<ReuseStatus>({});
  const [preferenceEnabled, setPreferenceEnabled] = useState(false);
  const [preferenceScope, setPreferenceScope] = useState("library");
  const [scene, setScene] = useState("");
  const [dimension, setDimension] = useState("overall");
  const [projects, setProjects] = useState<Project[]>([]);
  const [projectError, setProjectError] = useState("");
  const [projectRefresh, setProjectRefresh] = useState(0);
  const [installed, setInstalled] = useState(false),
    [verified, setVerified] = useState(false),
    [recovered, setRecovered] = useState(false),
    [task, setTask] = useState<Task>(),
    [coverage, setCoverage] = useState<{
      eligible: number;
      ready: number;
      pending: number;
    }>();
  const [busy, setBusy] = useState(""),
    [error, setError] = useState(""),
    [result, setResult] = useState<Page>();
  const lock = useRef(false),
    alive = useRef(true);
  const request = {
    query: {
      ...query,
      text: description,
      offset: 0,
      limit: 20,
      semanticSession: "",
      searchMode: "unified",
      ...(preferenceEnabled ? { sort: "relevance" } : {}),
    },
    retrieval: "local",
    ranking: "rrf",
    ...(preferenceEnabled
      ? {
          preference: {
            enabled: true,
            mode: "continue",
            scope: preferenceScope === "library" ? "library" : "project",
            ...(preferenceScope !== "library"
              ? { projectId: preferenceScope.slice(8) }
              : {}),
            scene: scene.trim(),
            dimension,
          },
        }
      : {}),
  };
  const key = JSON.stringify(request),
    current = useRef(key);
  current.current = key;
  const scopeRequest = {
    query: request.query,
    retrieval: request.retrieval,
    ranking: request.ranking,
  };
  const validPreference =
    !preferenceEnabled ||
    (!!scene.trim() &&
      (preferenceScope === "library" ||
        projects.some((p) => "project:" + p.id === preferenceScope)));
  useEffect(() => {
    if (!expanded) return;
    let active = true;
    setProjectError("");
    void (async () => {
      const items: Project[] = [];
      for (let offset = 0; ; offset += 100) {
        const page = await projectApi.list({
          state: "active",
          offset,
          limit: 100,
        });
        if (!active) return;
        items.push(...page.projects);
        if (
          offset + page.projects.length >= page.total ||
          !page.projects.length
        )
          break;
      }
      if (active) setProjects(items);
    })().catch((e) => {
      if (active) setProjectError(message(e));
    });
    return () => {
      active = false;
    };
  }, [expanded, projectRefresh]);
  useEffect(() => {
    const subscription = listen("library-changed", () => {
      setResult(undefined);
      setProjects([]);
      setProjectRefresh((value) => value + 1);
      void api("visual.query.cancel").catch(() => {});
    }).catch(() => () => {});
    return () => {
      void subscription.then((unlisten) => unlisten()).catch(() => {});
    };
  }, []);
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
      void api("visual.query.cancel").catch(() => {});
    };
  }, []);
  useEffect(() => {
    setResult(undefined);
    setError("");
    setCoverage(undefined);
    void api("visual.query.cancel").catch(() => {});
  }, [key]);
  useEffect(() => {
    if (!expanded) return;
    let active = true,
      polling = false;
    const poll = async () => {
      if (polling) return;
      polling = true;
      try {
        const [status, job, cache] = await Promise.all([
          api<ReuseStatus & { installed: boolean }>("visual.status"),
          api<Task>("visual.task.status"),
          api<{ recovered: boolean }>("visual.cache.status"),
        ]);
        if (active) {
          setInstalled(status.installed);
          setReuse(status);
          setTask(job);
          setRecovered(cache.recovered);
        }
      } catch (e) {
        if (active) setError(message(e));
      } finally {
        polling = false;
      }
    };
    void poll();
    const timer = setInterval(() => void poll(), 1500);
    return () => {
      active = false;
      clearInterval(timer);
    };
  }, [expanded]);
  async function run(
    action: string,
    payload: unknown = {},
    apply?: (v: any) => void,
  ) {
    if (lock.current) return;
    lock.current = true;
    setBusy(action);
    setError("");
    const started = key;
    try {
      const v = await api<any>(action, payload);
      if (alive.current && current.current === started) apply?.(v);
    } catch (e) {
      if (alive.current && current.current === started) setError(message(e));
    } finally {
      lock.current = false;
      if (alive.current) setBusy("");
    }
  }
  async function choose() {
    try {
      const p = await open({
        multiple: false,
        filters: [{ name: ui("视觉模型实验包"), extensions: ["sqclippack"] }],
      });
      if (typeof p === "string") setPath(p);
    } catch (e) {
      setError(message(e));
    }
  }
  async function chooseRunner() {
    try {
      const selected = await open({
        multiple: false,
        filters: [{ name: ui("文字查询加速包"), extensions: ["sqrunnerpack"] }],
      });
      if (typeof selected === "string") setRunnerPath(selected);
    } catch (e) {
      setError(message(e));
    }
  }
  function refreshReuse() {
    setResult(undefined);
    void api<ReuseStatus>("visual.status")
      .then(setReuse)
      .catch((e) => setError(message(e)));
  }
  async function more() {
    if (!result) return;
    const previous = result;
    await run(
      "visual.query.page",
      {
        sessionId: previous.sessionId,
        request,
        offset: previous.files.length,
        limit: 20,
      },
      (v) =>
        setResult({
          ...v,
          files: [
            ...previous.files,
            ...v.files.filter(
              (f: LocalFile) => !previous.files.some((x) => x.id === f.id),
            ),
          ],
        }),
    );
  }
  return (
    <details
      className="visual-search"
      onToggle={(e) => setExpanded(e.currentTarget.open)}
    >
      <summary aria-label={ui("画面查找 · 实验")} data-tooltip={ui("画面查找 · 实验")}><ScanSearch size={15}/><span>{ui("画面查找 · 实验")}</span></summary>
      <></>
      {recovered && (
        <p role="status">
          {ui(
            "视觉缓存损坏后已重建，损坏目录已保留。请核验当前范围覆盖，并为待索引图片重新建立索引。",
          )}
        </p>
      )}
      <details>
        <summary>{ui("视觉能力与索引")}</summary>
        <p>
          {installed
            ? ui("视觉能力已安装")
            : ui("尚未安装视觉能力，查询将保留本地结果")}
          {verified ? ui(" · 上次完整校验通过") : ""}
        </p>
        <div className="visual-actions">
          <button
            className="button"
            onClick={() => void choose()}
            disabled={!!busy}
          >
            {ui("选择视觉能力包")}
          </button>
          <button
            className="button"
            disabled={!path || !!busy || task?.busy}
            onClick={() =>
              void run("visual.install", { path }, () => {
                setInstalled(true);
                setVerified(true);
              })
            }
          >
            {ui("安装视觉能力")}
          </button>
          <button
            className="button quiet"
            disabled={!installed || !!busy || task?.busy}
            onClick={() =>
              void run("visual.verify", {}, () => setVerified(true))
            }
          >
            {ui("校验视觉能力")}
          </button>
        </div>
        <label>
          {ui("视觉能力包路径")}
          <input
            className="visual-pack-path"
            value={path}
            onChange={(e) => setPath(e.target.value)}
          />
        </label>
        <></>
        <fieldset className="visual-session-settings">
          <legend>{ui("连续文字查询加速 · 试验")}</legend>
          <p role="status">
            {reuse.queryService?.enabled
              ? ui("已启用，本次运行可复用文字模型")
              : reuse.runner?.installed
                ? ui("加速包已安装，尚未启用")
                : ui("尚未安装文字查询加速包")}
          </p>
          <></>
          {reuse.queryService?.paused && (
            <p role="alert">
              {ui("查询已暂停，请重试启用或关闭加速以恢复。")}
              {reuse.queryService.error
                ? ` ${message(reuse.queryService.error)}`
                : ""}
            </p>
          )}
          <label>
            {ui("文字查询加速包路径")}
            <input
              className="visual-pack-path"
              value={runnerPath}
              onChange={(e) => setRunnerPath(e.target.value)}
              disabled={!!busy}
            />
          </label>
          <div className="visual-actions">
            <button
              className="button"
              disabled={!!busy || !reuse.runner?.available}
              onClick={() => void chooseRunner()}
            >
              {ui("选择加速包")}
            </button>
            <button
              className="button"
              disabled={
                !!busy || !runnerPath || !reuse.runner?.available || task?.busy
              }
              onClick={() =>
                void run(
                  "visual.runner.install",
                  { path: runnerPath },
                  refreshReuse,
                )
              }
            >
              {ui("安装加速包")}
            </button>
            <button
              className="button"
              disabled={
                !!busy ||
                !installed ||
                !reuse.runner?.installed ||
                !reuse.runner?.available ||
                task?.busy ||
                reuse.queryService?.enabled
              }
              onClick={() =>
                void run("visual.query.session.enable", {}, refreshReuse)
              }
            >
              {busy === "visual.query.session.enable"
                ? ui("正在校验并启用…")
                : ui("启用加速")}
            </button>
            <button
              className="button quiet"
              disabled={
                !!busy ||
                (!reuse.queryService?.enabled && !reuse.queryService?.paused)
              }
              onClick={() =>
                void run("visual.query.session.disable", {}, refreshReuse)
              }
            >
              {ui("关闭加速并恢复普通查询")}
            </button>
          </div>
          {reuse.runner && !reuse.runner.available && (
            <></>
          )}
        </fieldset>
        <div className="visual-actions">
          <button
            className="button"
            disabled={!!busy}
            onClick={() =>
              void run("visual.coverage", scopeRequest, setCoverage)
            }
          >
            {ui("核验当前范围覆盖")}
          </button>
          <button
            className="button"
            disabled={!installed || !!busy || task?.busy}
            onClick={() =>
              void run("visual.batch.start", scopeRequest, setTask)
            }
          >
            {ui("索引当前图片范围")}
          </button>
          <button
            className="button quiet"
            disabled={!task?.busy}
            onClick={() =>
              void api<Task>("visual.task.pause")
                .then(setTask)
                .catch((e) => setError(message(e)))
            }
          >
            {ui("暂停")}
          </button>
          <button
            className="button quiet"
            disabled={
              !task ||
              task.busy ||
              ![
                "paused",
                "cancelled",
                "failed",
                "completed_with_errors",
              ].includes(task.state) ||
              !!busy
            }
            onClick={() => void run("visual.task.resume", {}, setTask)}
          >
            {ui("恢复视觉任务")}
          </button>
          <button
            className="button quiet"
            disabled={!task?.busy}
            onClick={() =>
              void api<Task>("visual.task.cancel")
                .then(setTask)
                .catch((e) => setError(message(e)))
            }
          >
            {ui("取消视觉任务")}
          </button>
        </div>
        {coverage && (
          <p role="status">
            {tf(
              "范围 {0} 张 · 可用 {1} · 待编码 {2}",
              coverage.eligible,
              coverage.ready,
              coverage.pending,
            )}
          </p>
        )}
        {task && task.total > 0 && (
          <p role="status">
            {tf(
              "本次完成 {0}/{1} · 新编码 {2} · 复用 {3} · 失败 {4} · 剩余 {5}",
              task.completed,
              task.total,
              task.written,
              task.cached,
              task.failed,
              task.remaining,
            )}
            {task.busy ? ui(" · 正在处理") : ""}
          </p>
        )}
        {task?.error && <p role="alert">{message(task.error)}</p>}
      </details>

      <form
        onSubmit={(e) => {
          e.preventDefault();
          if (validPreference) void run("visual.query", request, setResult);
        }}
        className="visual-actions"
      >
        <input
          className="search-focus"
          aria-label={ui("画面描述")}
          value={description}
          placeholder={ui("例如：白色混凝土建筑外墙")}
          maxLength={256}
          onChange={(e) => setDescription(e.target.value)}
        />
        <button
          className="button primary"
          disabled={
            !!busy || task?.busy || !description.trim() || !validPreference
          }
        >
          {ui("按画面查找")}
        </button>
        {busy === "visual.query" && (
          <button
            type="button"
            className="button quiet"
            onClick={() =>
              void api("visual.query.cancel").catch((e) => setError(message(e)))
            }
          >
            {ui("取消查询")}
          </button>
        )}
      </form>
      {busy && <p role="status">{ui("正在本地处理，请稍候…")}</p>}
      {error && <p role="alert">{error}</p>}
      {result && (
        <>
          {result.preference && (
            <section
              className="visual-preference-explanation"
              aria-label={ui("本次偏好排序")}
            >
              <p role="status">
                {result.preference.applied
                  ? ui("已按所选显式偏好重排")
                  : ui("本次保留普通顺序")}
              </p>
              <p>{preferenceReason(result.preference)}</p>
              {result.preference.explanation?.kind === "source_upper_bound" && (
                <p>
                  {tf(
                    "候选正来源最多 {0} 个 · 窗口外遗漏 {1} 条",
                    result.preference.explanation.positive_sources ?? 0,
                    result.preference.explanation.omitted ?? 0,
                  )}
                </p>
              )}
              {result.preference.explanation?.kind === "resolved" && (
                <p>
                  {tf(
                    "核验正来源 {0} 个 · 负来源 {1} 个 · 不可用 {2} 条 · 窗口外遗漏 {3} 条",
                    result.preference.explanation.positive_sources ?? 0,
                    result.preference.explanation.negative_sources ?? 0,
                    result.preference.explanation.unavailable_targets ?? 0,
                    result.preference.explanation.omitted ?? 0,
                  )}
                </p>
              )}
              {!!result.preference.explanation?.targets?.length && (
                <details>
                  <summary>{ui("查看本次解析的反馈来源")}</summary>
                  <ul className="visual-preference-sources">
                    {result.preference.explanation.targets.map((target) => (
                      <li key={target.targetId}>
                        <button
                          className="button quiet"
                          disabled={!!busy}
                          onClick={() =>
                            void run("files.reveal", { id: target.sourceId })
                          }
                        >
                          {target.name || ui("来源暂不可用")}
                        </button>
                        <span>
                          {target.decision === "liked"
                            ? ui("喜欢")
                            : ui("不适合")}
                        </span>
                      </li>
                    ))}
                  </ul>
                </details>
              )}
            </section>
          )}
          <p role="status">
            {tf(
              "共 {0} 项 · 画面候选 {1}",
              result.total,
              result.visualCandidates,
            )}
            {result.fallbackReason ? ui(" · 当前显示本地降级结果") : ""}
          </p>
          <ul className="visual-results">
            {result.files.map((f) => (
              <li key={f.id}>
                <button className="button quiet" onClick={() => onPreview(f)}>
                  {f.name}
                </button>
                <small>
                  {f.visualMatch
                    ? tf("画面相似度 {0}", f.visualMatch.score.toFixed(3))
                    : ui("本地匹配")}
                </small>
              </li>
            ))}
          </ul>
          {result.files.length === 0 && (
            <></>
          )}
          {result.hasMore && (
            <button
              className="button"
              disabled={!!busy}
              onClick={() => void more()}
            >
              {ui("加载更多画面结果")}
            </button>
          )}
        </>
      )}
    </details>
  );
}
function preferenceReason(value: NonNullable<Page["preference"]>) {
  const reason =
    value.fallbackReason ?? value.fallback?.reason ?? value.fallback?.kind;
  switch (reason) {
    case "budget_expired":
      return ui("偏好计算用时已达上限，已恢复普通顺序。");
    case "insufficient_sources":
      return ui("至少需要三个不同原件的有效正反馈。");
    case "no-visual-results":
      return ui("本次没有可参与偏好排序的画面结果。");
    case "candidate-limit":
      return ui("当前候选超过偏好排序上限，已保留普通顺序。");
    case "scope-unavailable":
      return ui("所选反馈范围已不可用，已保留普通顺序。");
    case "unchanged":
      return ui("偏好核验已完成，结果顺序保持一致。");
    case "invalid_vector":
    case "incompatible_space":
    case "degenerate_centroid":
      return ui("当前有效向量无法应用偏好排序，已保留普通顺序。");
    default:
      return value.applied
        ? ui("候选范围与固定命中保持原有约束。")
        : ui("本次偏好排序未改变结果。");
  }
}
