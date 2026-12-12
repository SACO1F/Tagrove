import { useSettingsPolling } from "./SettingsPage";
import { ViewHistoryNotice, type ViewHistory } from "./ViewingHistory";
import { SettingsSection } from "./SettingsSection";
import { currentLanguage } from "./i18n";
import { t as ui, tf } from "./i18n";
import { useEffect, useState, useRef } from "react";
import { Search, Sparkles, SlidersHorizontal } from "lucide-react";
import { api, message, size, type Query } from "./api";
import type { QueryPlan } from "./search/queryPlan";
import { Modal } from "./components";
import "./semantic.css";
import { GlideSelect } from "./GlideSelect";
import SquishSwitch from "./SquishSwitch";
type Config = {
  enabled: boolean;
  endpoint: string;
  model: string;
  modelRevision?: string;
  encoderVersion?: string;
  maxRequests: number;
  minSimilarity: number;
  batchSize: number;
  maxInputCharacters: number;
  maxTaskCharacters: number;
  maxTaskChunks: number;
};
type Status = {
  config: Config;
  hasKey: boolean;
  files: number;
  ready: number;
  bytes: number;
  diskBytes: number;
  eligible: number;
  coverage?: {
    completeRecords: number;
    lastRun: {
      requests: number;
      characters: number;
      bytes: number;
      inputs: number;
      checkpoints: number;
      state: string;
    } | null;
  };
  task: {
    state: string;
    requested: number;
    completed: number;
    failed: number;
    error: string;
  };
};
type Plan = {
  fingerprint: string;
  endpoint: string;
  model: string;
  requests: number;
  reuse: number;
  total: number;
  pending: number;
  cached: number;
  files: { id: string; name: string; characters: number; samples: number }[];
  coverage: {
    partial: boolean;
    projectedChunks: number;
    budgetReasons: string[];
    projectionDeferredFiles: number;
    selectionWindowLimited: boolean;
  };
  budget: {
    batchSize: number;
    sendCharacters: number;
    sendBytes: number;
    usedPayloadBytes: number;
    additionalPayloadBytesUpperBound: number;
    peakPayloadBytesUpperBound: number;
    dimensionIsKnown: boolean;
  };
  uniquePendingSamples: number;
};
const initial: Config = {
  enabled: false,
  endpoint: "",
  model: "",
  maxRequests: 100,
  minSimilarity: 0.35,
  batchSize: 3,
  maxInputCharacters: 800,
  maxTaskCharacters: 240000,
  maxTaskChunks: 10000,
};
export function embeddingServiceKind(endpoint: string): "local" | "cloud" {
  try {
    return ["localhost", "127.0.0.1", "[::1]", "::1"].includes(
      new URL(endpoint.trim()).hostname.toLowerCase(),
    )
      ? "local"
      : "cloud";
  } catch {
    return "local";
  }
}
function PlanBudget({ plan }: { plan: Plan }) {
  const reasons: Record<string, string> = {
    requests: "请求次数",
    characters: "发送字符",
    chunks: "片段数量",
    cacheBytes: "缓存容量",
  };
  return (
    <div className="semantic-budget" aria-label={ui("片段覆盖与预算")}>
      <p>
        {tf(
          "本轮最多发送 {0} 段，当前投影共 {1} 段。",
          plan.uniquePendingSamples,
          plan.coverage.projectedChunks,
        )}
      </p>
      <dl>
        <div>
          <dt>{ui("发送字符 / 字节")}</dt>
          <dd>
            {plan.budget.sendCharacters.toLocaleString()} /{" "}
            {size(plan.budget.sendBytes)}
          </dd>
        </div>
        <div>
          <dt>{ui("每批最多片段")}</dt>
          <dd>{plan.budget.batchSize}</dd>
        </div>
        <div>
          <dt>{ui("已有缓存 / 新增上界")}</dt>
          <dd>
            {size(plan.budget.usedPayloadBytes)} /{" "}
            {size(plan.budget.additionalPayloadBytesUpperBound)}
          </dd>
        </div>
        <div>
          <dt>{ui("新旧共存载荷上界")}</dt>
          <dd>{size(plan.budget.peakPayloadBytesUpperBound)} / 32 MiB</dd>
        </div>
      </dl>
      <></>
      {!plan.budget.dimensionIsKnown && (
        <></>
      )}
      {plan.coverage.partial && (
        <p className="semantic-warning" role="status">
          {ui("本轮仅处理部分片段。已完成批次会保留，下次预览可继续。")}
          {plan.coverage.budgetReasons.length > 0 &&
            ` ${ui("受限于：")}${plan.coverage.budgetReasons.map((r) => ui(reasons[r] || r)).join(" / ")}`}
          {(plan.coverage.projectionDeferredFiles > 0 ||
            plan.coverage.selectionWindowLimited) &&
            ` ${ui("预览范围达到上限，请分批选择文件。")}`}
        </p>
      )}
    </div>
  );
}
export function SemanticSettings() {
  const settingsActivity = useSettingsPolling();
  const [serviceKind, setServiceKind] = useState<"local" | "cloud">("local");
  const [confirmModelChange, setConfirmModelChange] = useState(false);
  const [advancedOpen, setAdvancedOpen] = useState(false);
  const testToken = useRef(0);
  const [connection, setConnection] = useState<{
    endpoint: string;
    model: string;
    dimension: number;
    durationMs: number;
  }>();

  const [status, setStatus] = useState<Status>();
  const [config, setConfig] = useState(initial);
  const [key, setKey] = useState("");
  const [clearKey, setClearKey] = useState(false);
  const [consent, setConsent] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [plan, setPlan] = useState<Plan>();
  const [confirmClear, setConfirmClear] = useState(false);
  const [loaded, setLoaded] = useState(false);
  useEffect(() => {
    let active = true,
      pending = false;
    const poll = async () => {
      if (!settingsActivity.current) return;
      if (pending) return;
      pending = true;
      try {
        const s = await api<Status>("semantic.status");
        if (active) {
          setStatus(s);
          if (!loaded) {
            setConfig(s.config);
            setServiceKind(embeddingServiceKind(s.config.endpoint));
            setLoaded(true);
          }
        }
      } catch (e) {
        if (active) setError(message(e));
      } finally {
        pending = false;
      }
    };
    void poll();
    const timer = setInterval(() => void poll(), 2500);
    return () => {
      active = false;
      clearInterval(timer);
    };
  }, [loaded]);
  async function act(action: string, payload: unknown = {}) {
    setBusy(true);
    setError("");
    try {
      await api(action, payload);
      setStatus(await api<Status>("semantic.status"));
      setPlan(undefined);
    } catch (e) {
      setError(message(e));
    } finally {
      setBusy(false);
    }
  }
  useEffect(() => {
    testToken.current++;
    setConnection(undefined);
  }, [config, key, clearKey]);
  const destinationChanged =
    !!status &&
    (config.endpoint.trim() !== status.config.endpoint.trim() ||
      config.model.trim() !== status.config.model.trim() ||
      config.modelRevision !== status.config.modelRevision);
  const serviceMismatch = (() => {
    try {
      new URL(config.endpoint);
      return embeddingServiceKind(config.endpoint) !== serviceKind;
    } catch {
      return false;
    }
  })();
  const needsModelConfirmation = destinationChanged && (status?.ready ?? 0) > 0;
  useEffect(() => {
    setConsent(false);
    setPlan(undefined);
    setConfirmModelChange(false);
  }, [config.endpoint, config.model, config.modelRevision, serviceKind]);
  const dirty =
    !!status && JSON.stringify(config) !== JSON.stringify(status.config);
  const running = status?.task.state === "running";
  const endpointHint = (() => {
    try {
      const url = new URL(config.endpoint.trim());
      if (url.hostname === "api.deepseek.com")
        return ui(
          "DeepSeek 官方当前未提供 Embeddings 接口。deepseek-flash 可用于 AI 标注；语义检索请改用向量服务和向量模型。",
        );
      const base = config.endpoint.trim().replace(/\/+$/, "");
      const target = base.endsWith("/embeddings")
        ? base
        : `${base}${url.pathname === "/" ? "/v1" : ""}/embeddings`;
      return tf(
        "实际请求地址：{0}。请使用向量模型，对话模型不能用于此处。",
        target,
      );
    } catch {
      return ui(
        "支持 OpenAI 兼容的 Embeddings 接口；可填写服务根地址、/v1 地址或完整 /embeddings 地址。",
      );
    }
  })();
  return (
    <SettingsSection
      className="semantic-settings"
      title={
        <>
          <Sparkles size={16} />
          {ui("语义检索 · 可选")}
        </>
      }
    >
      <div className="setting-row">
        <div>
          <strong>{ui("语义搜索")}</strong>
          <p>{ui("启用后请预览范围并建立向量索引；当前模型有可用向量后，搜索栏才会显示语义搜索开关。")}</p>
        </div>
        <SquishSwitch
          label={ui("启用")}
          checked={config.enabled}
          disabled={busy || !loaded}
          onChange={(enabled) => {
            setConfig({ ...config, enabled });
            setPlan(undefined);
          }}
        />
      </div>
      <div
        className="semantic-service-choice"
        role="group"
        aria-label={ui("向量服务位置")}
      >
        <button
          className="button"
          aria-pressed={serviceKind === "local"}
          disabled={busy || !loaded}
          onClick={() => {
            setServiceKind("local");
            if (
              embeddingServiceKind(config.endpoint) !== "local" ||
              !config.endpoint
            )
              setConfig({
                ...config,
                endpoint: "http://localhost:11434/v1",
                model: "",
              });
            setKey("");
          }}
        >
          {ui("本机模型服务")}
        </button>
        <button
          className="button"
          aria-pressed={serviceKind === "cloud"}
          disabled={busy || !loaded}
          onClick={() => {
            setServiceKind("cloud");
            if (embeddingServiceKind(config.endpoint) !== "cloud") {
              setConfig({ ...config, endpoint: "", model: "" });
            }
            setKey("");
          }}
        >
          {ui("远程／云端服务")}
        </button>
      </div>
      <p>
        {serviceKind === "local"
          ? ui("请求发往本机回环地址；请先启动本地向量服务并安装模型。")
          : ui(
              "正文片段和查询将发送到所填远程服务；请使用 HTTPS，并核对服务费用与数据范围。",
            )}
      </p>
      {serviceMismatch && (
        <p className="semantic-error" role="alert">
          {ui("服务地址与所选位置不一致，请修改地址或切换服务位置。")}
        </p>
      )}
      {destinationChanged && (
        <></>
      )}
      {needsModelConfirmation && (
        <label className="semantic-check">
          <input
            type="checkbox"
            checked={confirmModelChange}
            onChange={(e) => setConfirmModelChange(e.target.checked)}
          />
          {ui("我已了解新模型需要重新检查索引覆盖")}
        </label>
      )}
      <p className="semantic-endpoint-hint">{endpointHint}</p>
      <div className="semantic-fields">
        <label>
          {ui("Embeddings 服务地址")}
          <input
            value={config.endpoint}
            placeholder={
              serviceKind === "local"
                ? "http://localhost:11434/v1"
                : "https://your-provider.example/v1"
            }
            onChange={(e) => {
              setConfig({ ...config, endpoint: e.target.value });
              setPlan(undefined);
            }}
          />
        </label>
        <label>
          {ui("向量模型名称")}
          <input
            value={config.model}
            placeholder={ui("填写服务中已安装的模型名称")}
            onChange={(e) => {
              setConfig({ ...config, model: e.target.value });
              setPlan(undefined);
            }}
          />
        </label>
        <label>
          {ui("API 密钥")}
          <input
            type="password"
            autoComplete="off"
            value={key}
            placeholder={
              status?.hasKey && config.endpoint === status.config.endpoint
                ? ui("已保存；留空保留")
                : serviceKind === "local"
                  ? ui("本地服务可留空")
                  : ui("填写远程服务密钥")
            }
            onChange={(e) => setKey(e.target.value)}
          />
        </label>
        <details
          className="semantic-advanced"
          onToggle={(e) => setAdvancedOpen(e.currentTarget.open)}
        >
          <summary>{ui("高级预算与模型版本")}</summary>
          {advancedOpen && (
            <div className="semantic-fields">
              <label>
                {ui("模型版本标识")}
                <input
                  value={config.modelRevision ?? "provider-default"}
                  onChange={(e) =>
                    setConfig({ ...config, modelRevision: e.target.value })
                  }
                />
              </label>
              <label>
                {ui("单次建索引请求上限")}
                <input
                  type="number"
                  min={1}
                  max={200}
                  value={config.maxRequests}
                  onChange={(e) => {
                    setConfig({
                      ...config,
                      maxRequests: Number(e.target.value),
                    });
                    setPlan(undefined);
                  }}
                />
              </label>
              {(
                [
                  ["batchSize", "每批最多片段", 1, 16],
                  ["maxInputCharacters", "每段字符上限", 200, 1000],
                  ["maxTaskCharacters", "每轮发送字符预算", 1, 10000000],
                  ["maxTaskChunks", "每轮新片段预算", 1, 20000],
                ] as const
              ).map(([key, label, min, max]) => (
                <label key={key}>
                  {ui(label)}
                  <input
                    type="number"
                    min={min}
                    max={max}
                    value={config[key]}
                    onChange={(e) => {
                      setConfig({ ...config, [key]: Number(e.target.value) });
                      setPlan(undefined);
                    }}
                  />
                </label>
              ))}
              <label>
                {ui("相关度阈值（0～0.95）")}
                <input
                  type="number"
                  min={0}
                  max={0.95}
                  step={0.05}
                  value={Number(config.minSimilarity.toFixed(2))}
                  onChange={(e) =>
                    setConfig({
                      ...config,
                      minSimilarity: Number(e.target.value),
                    })
                  }
                />
              </label>
            </div>
          )}
        </details>
      </div>
      <label className="semantic-check">
        <input
          type="checkbox"
          checked={clearKey}
          onChange={(e) => setClearKey(e.target.checked)}
        />
        {ui("清除已保存的语义密钥")}
      </label>
      {config.enabled && (
        <label className="semantic-check semantic-consent">
          <input
            type="checkbox"
            checked={consent}
            onChange={(e) => setConsent(e.target.checked)}
          />
          {ui(
            "我确认向此服务发送预览中列出的正文片段和搜索文字；不自动发送文件名、路径或标签。服务可能收费。",
          )}
        </label>
      )}
      <div className="semantic-actions">
        <button
          className="button"
          disabled={busy || !status}
          onClick={() => {
            if (!status) return;
            setConfig(status.config);
            setServiceKind(embeddingServiceKind(status.config.endpoint));
            setKey("");
            setClearKey(false);
            setPlan(undefined);
            setConsent(false);
          }}
        >
          {ui("恢复已保存配置")}
        </button>
        <button
          className="button primary"
          disabled={
            busy ||
            !status ||
            serviceMismatch ||
            (needsModelConfirmation && !confirmModelChange) ||
            (config.enabled && !consent)
          }
          onClick={() =>
            void act("semantic.settings.save", {
              config,
              apiKey: key,
              clearKey,
              consent,
            }).then(() => {
              setKey("");
              setClearKey(false);
            })
          }
        >
          {ui("保存语义设置")}
        </button>
        <button
          className="button"
          disabled={
            busy ||
            dirty ||
            !!key ||
            clearKey ||
            running ||
            !status?.config.enabled
          }
          onClick={async () => {
            setBusy(true);
            setError("");
            try {
              setPlan(await api<Plan>("semantic.plan"));
            } catch (e) {
              setError(message(e));
            } finally {
              setBusy(false);
            }
          }}
        >
          {ui("预览发送范围")}
        </button>
        <button
          className="button"
          disabled={
            busy ||
            serviceMismatch ||
            dirty ||
            !!key ||
            clearKey ||
            running ||
            !status?.config.enabled
          }
          onClick={async () => {
            const token = ++testToken.current;
            setBusy(true);
            setError("");
            setConnection(undefined);
            try {
              const result = await api<{
                endpoint: string;
                model: string;
                dimension: number;
                durationMs: number;
              }>("semantic.test");
              if (token === testToken.current) setConnection(result);
            } catch (e) {
              if (token === testToken.current) setError(message(e));
            } finally {
              setBusy(false);
            }
          }}
        >
          {ui("测试连接")}
        </button>
        <button
          className="button"
          disabled={busy || !running}
          onClick={() => void act("semantic.cancel")}
        >
          {ui("取消建立")}
        </button>
        <button
          className="button"
          disabled={busy || !status?.files}
          onClick={() => setConfirmClear(true)}
        >
          {ui("清理语义缓存")}
        </button>
      </div>
      {status && (
        <p className="semantic-summary" role="status">
          {ui("正文可用")}
          {status.eligible} {ui("个 · 语义可用")}
          {status.ready} {ui("个 / 缓存")} {status.files} {ui("个 · 内容")}
          {size(status.bytes)} {ui("/ 32 MiB · 磁盘")} {size(status.diskBytes)}
          <br />
          {ui("任务：")}
          {(
            {
              idle: ui("未开始"),
              running: ui("建立中"),
              completed: ui("本轮完成"),
              partial: ui("部分完成，待续建"),
              failed: ui("失败"),
              interrupted: ui("已中断"),
              cancelled: ui("已取消"),
            } as Record<string, string>
          )[status.task.state] ?? status.task.state}{" "}
          {ui("· 请求")}
          {status.task.requested} {ui("· 完成")}
          {status.task.completed} {ui("· 失败")} {status.task.failed}
          {status.coverage && (
            <>
              <br />
              {tf(
                "当前修订的片段覆盖已完成：{0} 个文件。",
                status.coverage.completeRecords,
              )}
              {status.coverage.lastRun && (
                <>
                  <br />
                  {tf(
                    "本轮记录：{0} 次请求尝试，{1} 段，{2} 字符，{3} 个已保存批次。",
                    status.coverage.lastRun.requests,
                    status.coverage.lastRun.inputs,
                    status.coverage.lastRun.characters,
                    status.coverage.lastRun.checkpoints,
                  )}
                </>
              )}
            </>
          )}
          {status.task.error && (
            <>
              <br />
              {message(status.task.error)}
            </>
          )}
        </p>
      )}
      <></>
      <></>
      {connection && (
        <p className="semantic-hint" role="status">
          {ui("连接成功 ·")}
          {connection.dimension} {ui("维 ·")}
          {connection.durationMs} ms
          <br />
          {connection.endpoint} · {connection.model}
        </p>
      )}
      {plan && (
        <div
          className="semantic-plan"
          role="region"
          aria-label={ui("发送范围预览")}
        >
          <strong>
            {ui("本轮请求上界")}
            {plan.requests} {ui("次请求 · 尚待处理")}
            {plan.pending} {ui("个 · 已缓存")} {plan.cached}{" "}
            {ui("个 · 本机复用")}
            {plan.reuse} {ui("个")}
          </strong>
          <p>
            {plan.endpoint} · {plan.model}
          </p>
          <PlanBudget plan={plan} />
          <ul>
            {plan.files.map((f) => (
              <li key={f.id}>
                {f.name}
                <small>
                  {f.samples} {ui("段 /")}
                  {f.characters} {ui("字符")}
                </small>
              </li>
            ))}
          </ul>
          <button
            className="button primary"
            disabled={busy || !plan.total || dirty}
            onClick={() =>
              void act("semantic.build", { fingerprint: plan.fingerprint })
            }
          >
            {ui(plan.requests ? "确认发送并建立" : "确认本机复用")}
          </button>
        </div>
      )}
      {confirmClear && (
        <div className="semantic-warning">
          {ui("清理派生向量和样本；原文件、标签和正文索引保留。")}
          <div className="semantic-actions">
            <button
              className="button danger"
              disabled={busy}
              onClick={() => {
                setConfirmClear(false);
                void act("semantic.clear");
              }}
            >
              {ui("确认清理")}
            </button>
            <button className="button" onClick={() => setConfirmClear(false)}>
              {ui("保留缓存")}
            </button>
          </div>
        </div>
      )}
      {error && (
        <p className="semantic-error" role="alert">
          {error}
        </p>
      )}
    </SettingsSection>
  );
}
export type FilterPreview = {
  viewHistory?: ViewHistory | null;
  query: Query | null;
  plan: QueryPlan;
  rules: string[];
  warnings: string[];
  anchor: number;
  mode?: "replace" | "merge";
  baseRules?: string[];
  fingerprint: string | null;
};
export function SemanticSearch({
  mode = "semantic",
  embedded = false,
  initialText,
  query,
  onApply,
  onClose,
  onConfigure,
}: {
  mode?: "semantic" | "filters";
  embedded?: boolean;
  initialText?: string;
  query: Query;
  onApply: (q: Query) => void;
  onClose: () => void;
  onConfigure: () => void;
}) {
  const tab = mode === "filters" ? 1 : 0;
  const [text, setText] = useState(initialText ?? query.text);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [preview, setPreview] = useState<FilterPreview>();
  const previewEpoch = useRef(0);
  const queryInput = useRef<HTMLTextAreaElement>(null);
  const [timezone, setTimezone] = useState(
    () => Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC",
  );
  const [dateBasis, setDateBasis] = useState("auto");
  const [filterMode, setFilterMode] = useState("replace");
  function invalidatePreview() {
    previewEpoch.current++;
    setPreview(undefined);
    setError("");
  }
  function previewRequest(anchor?: number) {
    return {
      text,
      parser: "dates",
      timezone,
      ...(dateBasis === "auto" ? {} : { dateBasis }),
      mode: filterMode,
      ...(filterMode === "merge" ? { baseQuery: query } : {}),
      ...(anchor === undefined ? {} : { anchor }),
    };
  }
  const [status, setStatus] = useState<Status>();
  useEffect(() => {
    if (tab === 1) return;
    void api<Status>("semantic.status")
      .then(setStatus)
      .catch((e) => setError(message(e)));
  }, []);
  useEffect(
    () => () => {
      previewEpoch.current++;
    },
    [],
  );
  async function cancelSearch() {
    queryInput.current?.focus();
    previewEpoch.current++;
    setBusy(false);
    try {
      await api("search.cancel");
      setError(ui("已取消智能补充，保留当前本地结果；已发送请求仍可能计费。"));
    } catch (e) {
      setError(message(e));
    }
  }
  async function search() {
    const epoch = previewEpoch.current;
    setBusy(true);
    setError("");
    try {
      if (tab === 0) {
        const nextQuery: Query = {
          ...query,
          text: text.trim(),
          searchMode: "unified",
          semanticSession: "",
          offset: 0,
          sort: "relevance",
        };
        // Start the local query immediately, while the explicit supplement runs.
        onApply(nextQuery);
        const r = await api<{ query: Query; searchWarning?: string }>(
          "search.execute",
          {
            query: nextQuery,
            retrieval: "supplement",
          },
        );
        if (previewEpoch.current !== epoch) return;
        onApply(r.query);
        if (r.searchWarning) setError(r.searchWarning);
        else onClose();
      } else {
        setPreview(undefined);
        const request = previewRequest();
        const next = await api<FilterPreview>("filters.preview", request);
        if (previewEpoch.current !== epoch) return;
        if (!next.query) {
          setPreview(next);
          return;
        }
        const executed = await api<{ query: Query }>("search.execute", {
          preview: { ...request, anchor: next.anchor },
          expectedFingerprint: next.fingerprint,
          retrieval: "local",
        });
        if (previewEpoch.current !== epoch) return;
        onApply(executed.query);
        onClose();
      }
    } catch (e) {
      if (previewEpoch.current === epoch) setError(message(e));
    } finally {
      if (previewEpoch.current === epoch) setBusy(false);
    }
  }
  useEffect(() => {
    if (tab === 1 && embedded && text.trim()) void search();
  }, []);
  const content = (
      <div className="modal-content semantic-dialog-body">
        <div id="semantic-search-panel" className="semantic-panel">
          <p>
            {tab === 0
              ? ui("保留本地搜索结果，补充含义相关的文件；相似度仅供参考。")
              : ui("本机解析并应用筛选，无需模型")}
          </p>
          <p className="semantic-hint">
            {tf(
              "范围：{0}；包含标签 {1} 个，排除标签 {2} 个。",
              ui(
                (
                  {
                    all: "全部资料",
                    inbox: "待整理",
                    starred: "我的收藏",
                    recent: "最近加入",
                    unavailable: "需要关注",
                  } as Record<string, string>
                )[query.scope] ?? "当前范围",
              ),
              query.include.length,
              query.exclude.length,
            )}
          </p>
          {tab === 0 && (
            <></>
          )}
          {tab === 0 && status && (
            <p className="semantic-hint">
              {tf(
                "当前模型：{0}；正文可用 {1} 个，当前模型语义可用 {2} 个。",
                status.config.model || ui("尚未配置"),
                status.eligible,
                status.ready,
              )}
              {status.config.enabled && status.ready === 0
                ? ui(
                    "尚无当前模型的可用向量，请先建立索引；这不代表资料中没有答案。",
                  )
                : ""}
            </p>
          )}
          <label className="semantic-query-label">
            {tab === 0 ? ui("想寻找什么内容？") : ui("描述筛选条件")}
            <textarea
              ref={queryInput}
              className="search-focus"
              aria-label={tab === 0 ? ui("语义搜索描述") : ui("描述筛选条件")}
              maxLength={256}
              value={text}
              placeholder={
                tab === 0
                  ? ui("例如：怎样准备 Agent 岗位面试")
                  : ui("例如：最近7天的 PDF，包含「参考素材」，排除「已完成」")
              }
              onChange={(e) => {
                setText(e.target.value);
                previewEpoch.current++;
                setPreview(undefined);
                setError("");
              }}
            />
          </label>
          {tab === 1 && (
            <div className="semantic-fields semantic-date-fields">
              <label>
                {ui("日期依据")}
                <GlideSelect
                  value={dateBasis}
                  onChange={(v) => {
                    setDateBasis(v);
                    invalidatePreview();
                  }}
                  ariaLabel={ui("日期依据")}
                  disabled={busy}
                  options={[
                    {
                      value: "auto",
                      label: ui("自动识别，未说明时按修改时间"),
                    },
                    { value: "modified", label: ui("修改时间") },
                    { value: "added", label: ui("加入时间") },
                    { value: "viewed", label: ui("查看时间") },
                  ]}
                />
              </label>
              <label>
                {ui("应用方式")}
                <GlideSelect
                  value={filterMode}
                  onChange={(v) => {
                    setFilterMode(v);
                    invalidatePreview();
                  }}
                  ariaLabel={ui("应用方式")}
                  disabled={busy}
                  options={[
                    { value: "replace", label: ui("替换当前筛选") },
                    { value: "merge", label: ui("与当前筛选取交集") },
                  ]}
                />
              </label>
              <label>
                {ui("日期时区")}
                <input
                  aria-label={ui("日期时区")}
                  value={timezone}
                  maxLength={80}
                  disabled={busy}
                  onChange={(e) => {
                    setTimezone(e.target.value);
                    invalidatePreview();
                  }}
                />
              </label>
            </div>
          )}
          {tab === 0 && (
            <p className="semantic-hint">
              {status?.config.enabled
                ? tf(
                    "发送一次查询至 {0}，模型 {1}；翻页复用结果，10 分钟有效。筛选或资料变化后需重新发送。",
                    status.config.endpoint,
                    status.config.model,
                  )
                : ui(
                    "语义检索尚未启用。请到搜索与索引配置向量服务，预览范围并手动建立索引。",
                  )}
            </p>
          )}
          <div className="semantic-actions">
            <button
              className="button primary"
              disabled={
                busy ||
                !text.trim() ||
                (tab === 0 && (!status?.config.enabled || status.ready === 0))
              }
              onClick={() => void search()}
            >
              <Search size={15} />
              {busy
                ? ui("处理中…")
                : tab === 0
                  ? ui("发送语义查询")
                  : ui("自然语言筛选")}
            </button>
            {busy && tab === 0 && (
              <button className="button" onClick={() => void cancelSearch()}>
                {ui("取消语义查询")}
              </button>
            )}
            {tab === 0 && (
              <button className="button" disabled={busy} onClick={onConfigure}>
                {ui("语义设置")}
              </button>
            )}
          </div>
          {preview && (
            <div className="semantic-plan">
              <strong>{ui("请先解决以下条件")}</strong>
              {preview.mode === "merge" && !!preview.baseRules?.length && (
                <details>
                  <summary>{ui("查看合并前的条件")}</summary>
                  <ul>
                    {preview.baseRules.map((rule, i) => (
                      <li key={i}>{rule}</li>
                    ))}
                  </ul>
                </details>
              )}
              {preview.viewHistory && (
                <ViewHistoryNotice history={preview.viewHistory} />
              )}
              <ul>
                {preview.rules.map((r) => (
                  <li key={r}>
                    {r.replace(/^查看时间：/, `${ui("查看时间")}: `)}
                  </li>
                ))}
              </ul>
              {preview.plan.remainderStatus === "unavailable" && (
                <p className="semantic-hint" role="status">
                  {ui("其他内容尚未解析，不会作为正文或语义查询。")}
                </p>
              )}
              {preview.plan.interpretation === "spanRules" && (
                <p className="semantic-hint" role="status">
                  {preview.plan.unresolved.length
                    ? ui("存在未解决条件，修改描述后才能应用。")
                    : preview.plan.semanticText
                      ? tf("用于本地查找的内容：{0}", preview.plan.semanticText)
                      : ui("没有剩余查找内容，仅应用已识别的筛选条件。")}
                </p>
              )}
              {preview.plan.unresolved.map((item, index) => (
                <p className="semantic-error" role="alert" key={index}>
                  {tf(
                    "尚未执行：{0}。{1}",
                    item.text,
                    unresolvedReason(item.reason),
                  )}
                </p>
              ))}
              {preview.warnings.map((w) => (
                <p className="semantic-hint" key={w}>
                  {w}
                </p>
              ))}
            </div>
          )}
          {error && (
            <p className="semantic-error" role="alert">
              {error}
            </p>
          )}
        </div>
      </div>
  );

  return embedded ? content : (
    <Modal
      title={tab === 0 ? ui("语义搜索") : ui("自然语言筛选")}
      onClose={onClose}
      dismissDisabled={busy}
      className="semantic-dialog"
    >
      {content}
    </Modal>
  );
}

function unresolvedReason(reason: string): string {
  switch (reason) {
    case "date_basis_conflict":
      return ui("描述与所选日期依据冲突，请明确使用修改时间或加入时间。");
    case "calendar_boundary_unavailable":
      return ui("该日历边界在所选时区不存在或有歧义，请调整范围或时区。");
    case "merge_kind_conflict":
      return ui("文件类型没有交集，请修改描述或选择替换筛选。");
    case "merge_scope_conflict":
      return ui("范围无法同时满足，请修改描述或选择替换筛选。");
    case "merge_date_empty":
      return ui("时间范围没有交集，请修改日期或选择替换筛选。");
    case "merge_date_basis_conflict":
      return ui("当前入口不能同时叠加不同日期依据，请选择同一依据或替换筛选。");
    case "merge_tag_logic":
      return ui("当前任一标签与新增条件不能无损合并，请先调整标签匹配方式。");
    case "merge_tag_missing":
      return ui("当前筛选包含已失效标签，请刷新后重新预览。");
    case "merge_text_conflict":
      return ui("当前查找内容与新内容不同，请先清空当前查找或选择替换。");
    case "merge_semantic_session":
      return ui("智能补充会话不能直接合并，请先退出会话或选择替换筛选。");
    case "merge_filter_unsupported":
      return ui("当前筛选含有本入口不支持的条件，请调整后重新预览。");
    case "unknown_tag":
      return ui("标签不存在，请选择已有标签或修改描述。");
    case "ambiguous_tag":
      return ui("标签名称有歧义，请使用完整且唯一的名称。");
    case "unclosed_quote":
      return ui("标签引号未闭合，请补全引号。");
    case "tag_conflict":
      return ui("同一标签不能同时包含和排除，请修改描述。");
    case "tag_logic_unsupported":
      return ui("标签的或者关系尚未接入，请使用工作台的匹配方式。");
    case "scope_conflict":
      return ui("范围条件冲突，请只保留一个范围。");
    case "date_conflict":
      return ui("存在多个时间范围，请先只保留一个。");
    case "date_range_unsupported":
      return ui("滚动时间范围只支持最近 1～3650 天。");
    case "calendar_date_requires_timezone":
      return ui("日历日期需要时区解释，当前请使用最近几天的修改时间。");
    case "experience_or_added_unsupported":
      return ui(
        "此经历或时间表达尚不能执行；看过和使用记录不能按修改时间代替。",
      );
    case "negation_unsupported":
      return ui("此否定条件尚不能执行；标签排除请写排除「标签名」。");
    default:
      return ui("描述尚不能执行，请修改后重新预览。");
  }
}

export function ImportSemanticPrompt({
  ids,
  onClose,
  onConfigure,
  onStarted,
}: {
  ids: string[];
  onClose: () => void;
  onConfigure: () => void;
  onStarted: () => void;
}) {
  const [status, setStatus] = useState<Status>();
  const [mode, setMode] = useState("update");
  const [indexed, setIndexed] = useState(false);
  const [plan, setPlan] = useState<Plan>();
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    let active = true,
      pending = false;
    const refresh = async () => {
      if (pending) return;
      pending = true;
      try {
        const s = await api<Status>("semantic.status");
        const index = await api<{ enabled: boolean }>("index.status");
        if (!active) return;
        setStatus(s);
        setIndexed(index.enabled);
        if (s.config.enabled && index.enabled) {
          const p = await api<Plan>("semantic.plan", { ids, mode });
          if (active) {
            setPlan(p);
            setError("");
          }
        }
      } catch (e) {
        if (active) setError(message(e));
      } finally {
        pending = false;
      }
    };
    void refresh();
    const timer = setInterval(() => void refresh(), 1500);
    return () => {
      active = false;
      clearInterval(timer);
    };
  }, [ids, mode]);
  return (
    <Modal
      title={ui("生成语义索引")}
      onClose={onClose}
      dismissDisabled={busy}
      className="semantic-dialog"
    >
      <div className="modal-content semantic-dialog-body">
        <p>
          {ui("只处理已选的")}
          {ids.length}{" "}
          {ui(
            "个文件（单次最多选择 2,000 个）。图片等没有可用正文的文件会跳过；未完成正文索引的文件需等待处理。",
          )}
        </p>
        <GlideSelect
          value={mode}
          ariaLabel={ui("语义处理方式")}
          onChange={(value) => {
            setPlan(undefined);
            setMode(value);
          }}
          disabled={busy || status?.task.state === "running"}
          options={[
            { value: "update", label: ui("补齐缺失并更新变化") },
            { value: "missing", label: ui("仅补齐缺失") },
            { value: "rebuild", label: ui("重新生成所选文件") },
          ]}
        />
        {!indexed && (
          <div>
            <></>
            <button
              className="button"
              disabled={busy}
              onClick={async () => {
                setBusy(true);
                try {
                  await api("index.control", { action: "enable" });
                  setIndexed(true);
                } catch (e) {
                  setError(message(e));
                } finally {
                  setBusy(false);
                }
              }}
            >
              {ui("启用正文索引")}
            </button>
          </div>
        )}
        {status && !status.config.enabled && (
          <div>
            <></>
            <button className="button" onClick={onConfigure}>
              {ui("配置向量服务")}
            </button>
          </div>
        )}
        {status?.task.state === "running" && (
          <></>
        )}
        {plan && (
          <div
            className="semantic-plan"
            role="region"
            aria-label={ui("新文件发送范围")}
          >
            <strong>
              {ui("本轮请求上界")}
              {plan.requests} {ui("次请求 · 已缓存")}
              {plan.cached} {ui("个 · 待处理")} {plan.pending}{" "}
              {ui("个 · 本机复用")}
              {plan.reuse} {ui("个")}
            </strong>
            <p>
              {plan.endpoint} · {plan.model}
            </p>
            <PlanBudget plan={plan} />
            <ul>
              {plan.files.map((f) => (
                <li key={f.id}>
                  {f.name}
                  <small>
                    {f.samples} {ui("段 /")}
                    {f.characters} {ui("字符")}
                  </small>
                </li>
              ))}
            </ul>
            {!plan.total && (
              <></>
            )}
          </div>
        )}
        <></>
        <div className="semantic-actions">
          <button
            className="button primary"
            disabled={busy || !plan?.total || status?.task.state === "running"}
            onClick={async () => {
              if (!plan) return;
              setBusy(true);
              try {
                await api("semantic.build", {
                  ids,
                  mode,
                  fingerprint: plan.fingerprint,
                });
                onStarted();
              } catch (e) {
                setError(message(e));
              } finally {
                setBusy(false);
              }
            }}
          >
            {ui("确认范围并生成")}
          </button>
          <button className="button" disabled={busy} onClick={onConfigure}>
            {ui("语义设置")}
          </button>
          <button className="button" disabled={busy} onClick={onClose}>
            {ui("暂不生成")}
          </button>
        </div>
        {error && (
          <p className="semantic-error" role="alert">
            {error}
          </p>
        )}
      </div>
    </Modal>
  );
}

type QueueItem = {
  id: string;
  name: string;
  batch: string;
  created: number;
  state: string;
  error: string;
};
const queueStates: Record<string, string> = {
  partial: "部分完成，待续建",
  pending: "待生成",
  cached: "已缓存",
  indexing: "等待正文索引",
  unsupported: "不支持正文",
  index_failed: "正文索引失败",
  empty: "无可用正文",
  model_changed: "模型已变化",
  changed: "正文已变化",
  running: "生成中",
  waiting: "等待生成",
  failed: "生成失败",
  interrupted: "已中断",
  cancelled: "已取消",
  unavailable: "原文件不可用",
};
export function SemanticTaskSection({
  onSelect,
}: {
  onSelect: (ids: string[]) => void;
}) {
  const [items, setItems] = useState<QueueItem[]>([]),
    [status, setStatus] = useState<Status>();
  const [selected, setSelected] = useState<string[]>([]),
    [batch, setBatch] = useState("all"),
    [page, setPage] = useState(0),
    [error, setError] = useState("");
  useEffect(() => {
    let active = true,
      pending = false;
    const poll = async () => {
      if (pending) return;
      pending = true;
      try {
        const [q, s] = await Promise.all([
          api<{ items: QueueItem[] }>("semantic.queue"),
          api<Status>("semantic.status"),
        ]);
        if (active) {
          setItems(q.items);
          setStatus(s);
        }
      } catch (e) {
        if (active) setError(message(e));
      } finally {
        pending = false;
      }
    };
    void poll();
    const timer = setInterval(() => void poll(), 2000);
    return () => {
      active = false;
      clearInterval(timer);
    };
  }, []);
  const batches = [...new Set(items.map((x) => x.batch))];
  const visible = items.filter((x) => batch === "all" || x.batch === batch),
    rows = visible.slice(page * 40, (page + 1) * 40);
  const retry = items
    .filter((x) =>
      ["failed", "interrupted", "cancelled", "partial"].includes(x.state),
    )
    .map((x) => x.id)
    .slice(0, 2000);
  const running = status?.task.state === "running";
  return (
    <section className="semantic-queue">
      <h3>{ui("语义索引与待处理文件")}</h3>
      <p className="semantic-summary">
        {ui("已缓存")}
        {status?.ready || 0} {ui("个 ·")}{" "}
        {running
          ? ui("正在生成")
          : queueStates[status?.task.state || ""] ||
            {
              completed: ui("任务完成"),
              idle: ui("未运行"),
              failed: ui("任务失败"),
            }[status?.task.state || ""] ||
            ui("未运行")}{" "}
        {ui("· 本次完成")}
        {status?.task.completed || 0} {ui("个 / 已发送")}{" "}
        {status?.task.requested || 0} {ui("次请求")}
      </p>
      {status?.task.error && (
        <p className="semantic-error" role="alert">
          {message(status.task.error)}
        </p>
      )}
      <div className="semantic-actions">
        <button
          className="button primary"
          disabled={!selected.length || running}
          onClick={() => onSelect(selected)}
        >
          {ui("预览所选范围（")}
          {selected.length}）
        </button>
        <button
          className="button"
          disabled={!retry.length || running}
          onClick={() => onSelect(retry)}
        >
          {ui("预览失败与中断项（")}
          {retry.length}）
        </button>
        {running && (
          <button
            className="button"
            onClick={() =>
              void api("semantic.cancel").catch((e) => setError(message(e)))
            }
          >
            {ui("取消生成")}
          </button>
        )}
      </div>
      <></>
      {!!batches.length && (
        <GlideSelect
          value={batch}
          ariaLabel={ui("待处理批次")}
          onChange={(v) => {
            setBatch(v);
            setPage(0);
          }}
          options={[
            { value: "all", label: ui("全部批次") },
            ...batches.map((value, i) => ({
              value,
              label: tf(
                "{0} · 批次 {1}",
                new Date(
                  (items.find((x) => x.batch === value)?.created || 0) * 1000,
                ).toLocaleString(currentLanguage()),
                batches.length - i,
              ),
            })),
          ]}
        />
      )}
      {!rows.length && (
        <></>
      )}
      <div className="semantic-queue-list">
        {rows.map((x) => (
          <label className="semantic-queue-row" key={x.id}>
            <input
              type="checkbox"
              checked={selected.includes(x.id)}
              disabled={
                [
                  "unsupported",
                  "indexing",
                  "index_failed",
                  "empty",
                  "unavailable",
                  "waiting",
                  "running",
                ].includes(x.state) ||
                (!selected.includes(x.id) && selected.length >= 2000)
              }
              onChange={(e) =>
                setSelected((old) =>
                  e.target.checked
                    ? [...old, x.id]
                    : old.filter((id) => id !== x.id),
                )
              }
            />
            <span className="semantic-queue-name" data-tooltip={x.name}>
              {x.name}
              {x.error && <small>{message(x.error)}</small>}
            </span>
            <small>{ui(queueStates[x.state] || x.state)}</small>
          </label>
        ))}
      </div>
      {visible.length > 40 && (
        <div className="semantic-actions">
          <button
            className="button"
            disabled={!page}
            onClick={() => setPage(page - 1)}
          >
            {ui("上一页")}
          </button>
          <span>
            {page + 1} / {Math.ceil(visible.length / 40)}
          </span>
          <button
            className="button"
            disabled={(page + 1) * 40 >= visible.length}
            onClick={() => setPage(page + 1)}
          >
            {ui("下一页")}
          </button>
        </div>
      )}
      {!!selected.length && (
        <button className="button quiet" onClick={() => setSelected([])}>
          {ui("清除选择")}
        </button>
      )}
      {error && (
        <p className="semantic-error" role="alert">
          {error}
        </p>
      )}
    </section>
  );
}
