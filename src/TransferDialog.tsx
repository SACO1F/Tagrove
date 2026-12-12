import { t as ui, tf } from "./i18n";
import { useEffect, useRef, useState } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { Download, Upload, FolderOpen, RefreshCw } from "lucide-react";
import { api, message, size, Tag, type TransferStatus } from "./api";
import { Modal } from "./components";
import { GlideSelect } from "./GlideSelect";
import { TaskGlyph } from "./TaskStatus";
import { TransferProgress } from "./TaskPanel";

type Preview = {
  fingerprint: string;
  fileCount: number;
  bytes: number;
  tagCount?: number;
  aliasCount?: number;
  aliasConflicts?: string[];
  projectCount?: number;
  projectMemberCount?: number;
  evidenceRefCount?: number;
  omittedMemberCount?: number;
  excerptOnlyCount?: number;
  originConflicts?: unknown[];
  selectedBranchCount?: number;
  ancestorBranchCount?: number;
  missingBranchMaterialCount?: number;
  unavailableBranchReferenceCount?: number;
  branches?: { id: string; name: string; selected: boolean }[];
  boardTitle?: string;
  boardCardCount?: number;
  boardMissingReferenceCount?: number;
  boardOriginals?: { id: string; name: string }[];
  version?: string;
  missing?: string[];
  files: {
    name: string;
    tagCount: number;
    hasNote: boolean;
    favorite: boolean;
  }[];
};
type Result = { path: string; fileCount: number; notice?: string };
export type BoardSelection = {
  boardId: string;
  expectedVersion: number;
  nodeIds: string[];
};
export function TransferDialog({
  mode,
  ids,
  tags,
  branchScope,
  boardSelection,
  onClose,
  onImported,
}: {
  mode: "export" | "import";
  ids: string[];
  tags: Tag[];
  branchScope?: { id: string; files: { id: string; name: string }[] };
  boardSelection?: BoardSelection;
  onClose: () => void;
  onImported: () => void;
}) {
  const [tagId, setTagId] = useState("");
  const [selectedOriginals, setSelectedOriginals] = useState<string[]>([]);
  const [boardOriginals, setBoardOriginals] = useState<
    NonNullable<Preview["boardOriginals"]>
  >([]);
  const [path, setPath] = useState("");
  const [destination, setDestination] = useState("");
  const [preview, setPreview] = useState<Preview>();
  const [result, setResult] = useState<Result>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [phase, setPhase] = useState(ui("准备"));
  const [processed, setProcessed] = useState(0);
  const [cancelling, setCancelling] = useState(false);
  const [cancelAvailable, setCancelAvailable] = useState(false);
  const [status, setStatus] = useState<TransferStatus>();
  const resultFocus = useRef<HTMLDivElement>(null);
  const lock = useRef(false);
  const request = useRef(0);
  const isExport = mode === "export";
  const branchId = branchScope?.id;
  const scoped = !!(branchId || boardSelection);
  const exportIds = scoped ? selectedOriginals : ids;
  const originals = branchScope?.files ?? boardOriginals;
  useEffect(() => {
    if (result)
      resultFocus.current
        ?.closest('[role="dialog"]')
        ?.querySelector<HTMLButtonElement>(".modal-header button")
        ?.focus();
  }, [result]);
  useEffect(() => {
    if (!isExport) return;
    const token = ++request.current;
    setPreview(undefined);
    setError("");
    api<Preview>("package.plan", {
      ids: exportIds,
      tagId,
      ...(branchId ? { branchIds: [branchId] } : {}),
      ...(boardSelection ? { boardSelection } : {}),
    })
      .then((value) => {
        if (token !== request.current) return;
        setPreview(value);
        if (value.boardOriginals)
          setBoardOriginals((old) =>
            old.length ? old : (value.boardOriginals ?? []),
          );
      })
      .catch((e) => {
        if (token === request.current) setError(message(e));
      });
    return () => {
      request.current++;
    };
  }, [isExport, exportIds, tagId, branchId, boardSelection]);
  useEffect(() => {
    if (!busy) return;
    let active = true;
    const timer = setInterval(() => {
      void api<TransferStatus>("package.status")
        .then((s) => {
          if (active) {
            setPhase(s.phase);
            setStatus(s);
            setProcessed(s.bytes);
            setCancelAvailable(s.busy);
          }
        })
        .catch(() => {});
    }, 400);
    return () => {
      active = false;
      clearInterval(timer);
    };
  }, [busy]);
  async function choosePath() {
    try {
      const chosen = isExport
        ? await save({
            title: ui("保存资料包"),
            defaultPath: "拾签资料.sqtagpack",
            filters: [{ name: ui("拾签资料包"), extensions: ["sqtagpack"] }],
          })
        : await open({
            title: ui("选择资料包"),
            multiple: false,
            filters: [{ name: ui("拾签资料包"), extensions: ["sqtagpack"] }],
          });
      if (typeof chosen === "string") {
        setPath(chosen);
        if (!isExport) setPreview(undefined);
        setError("");
      }
    } catch (e) {
      setError(message(e));
    }
  }
  async function chooseDestination() {
    try {
      const chosen = await open({
        directory: true,
        multiple: false,
        title: ui("选择接收文件的位置"),
      });
      if (typeof chosen === "string") setDestination(chosen);
    } catch (e) {
      setError(message(e));
    }
  }
  async function inspect() {
    if (lock.current || !path.trim()) return;
    lock.current = true;
    setBusy(true);
    setCancelAvailable(false);
    setError("");
    setCancelling(false);
    setPhase(ui("校验"));
    setStatus(undefined);
    setProcessed(0);
    try {
      setPreview(await api<Preview>("package.inspect", { path }));
    } catch (e) {
      setPreview(undefined);
      setError(message(e));
    } finally {
      lock.current = false;
      setBusy(false);
    }
  }
  async function start() {
    if (lock.current || !preview) return;
    lock.current = true;
    setBusy(true);
    setCancelAvailable(false);
    setError("");
    setCancelling(false);
    setPhase(ui("准备"));
    setStatus(undefined);
    setProcessed(0);
    try {
      const completed = await api<Result>(
        isExport ? "package.export" : "package.import",
        {
          ids: exportIds,
          tagId,
          path,
          destination,
          fingerprint: preview.fingerprint,
          ...(branchId ? { branchIds: [branchId] } : {}),
          ...(boardSelection ? { boardSelection } : {}),
        },
      );
      setResult(completed);
      if (!isExport) onImported();
    } catch (e) {
      setError(message(e));
    } finally {
      lock.current = false;
      setBusy(false);
    }
  }
  const missing = preview?.missing || [];
  return (
    <Modal
      title={isExport ? ui("导出资料包") : ui("导入资料包")}
      dismissDisabled={busy}
      onClose={onClose}
    >
      <div className="modal-content transfer-panel">
        {!result ? (
          <>
            <p className="muted">
              {boardSelection
                ? ui("交接选定卡片与引用。可选择随包附带的原件。")
                : branchId
                  ? ui("选择随方案交接的原件。未选原件仍保留关联记录。")
                  : isExport
                    ? ui("原文件、标注和相关项目引用一起交接。")
                    : ui("按原文件夹归类复制，并加入当前资料库。")}
            </p>
            {isExport && !scoped && (
              <label className="transfer-field">
                <span>{ui("交接范围")}</span>
                <GlideSelect
                  ariaLabel={ui("资料包范围")}
                  value={tagId}
                  disabled={busy || ids.length > 0}
                  onChange={setTagId}
                  options={[
                    {
                      value: "",
                      label: ids.length
                        ? tf("所选 {0} 个文件", ids.length)
                        : ui("全部文件"),
                    },
                    ...(!ids.length
                      ? tags.map((t) => ({
                          value: t.id,
                          label: `${t.name} · ${t.count}`,
                        }))
                      : []),
                  ]}
                />
              </label>
            )}
            {scoped && (
              <details>
                <summary>
                  {tf("随附原件（已选 {0} 项）", selectedOriginals.length)}
                </summary>
                <div className="scheme-picks">
                  {!originals.length && (branchScope || preview) && (
                    <></>
                  )}
                  {originals.map((file) => (
                    <label className="scheme-check" key={file.id}>
                      <input
                        type="checkbox"
                        disabled={busy}
                        checked={selectedOriginals.includes(file.id)}
                        onChange={(event) => {
                          setPreview(undefined);
                          setSelectedOriginals(
                            event.target.checked
                              ? [...selectedOriginals, file.id]
                              : selectedOriginals.filter(
                                  (id) => id !== file.id,
                                ),
                          );
                        }}
                      />
                      {file.name}
                    </label>
                  ))}
                </div>
              </details>
            )}
            <label className="transfer-field">
              <span>{isExport ? ui("资料包保存位置") : ui("资料包文件")}</span>
              <div className="export-destination">
                <input
                  aria-label={ui("资料包路径")}
                  value={path}
                  disabled={busy}
                  placeholder={ui("选择或粘贴 .sqtagpack 路径")}
                  onChange={(e) => {
                    setPath(e.target.value);
                    if (!isExport) setPreview(undefined);
                  }}
                />
                <button
                  className="button"
                  aria-label={ui("选择资料包")}
                  onClick={() => void choosePath()}
                  disabled={busy}
                >
                  <FolderOpen size={16} />
                </button>
              </div>
            </label>
            {!isExport && (
              <>
                <button
                  className="button"
                  onClick={() => void inspect()}
                  disabled={busy || !path.trim()}
                >
                  <RefreshCw size={14} />
                  {ui("校验并预览")}
                </button>
                {preview?.fileCount !== 0 && (
                  <label className="transfer-field">
                    <span>{ui("文件接收位置")}</span>
                    <div className="export-destination">
                      <input
                        aria-label={ui("资料包接收目录")}
                        value={destination}
                        disabled={busy}
                        placeholder={ui("选择或粘贴文件夹路径")}
                        onChange={(e) => setDestination(e.target.value)}
                      />
                      <button
                        className="button"
                        aria-label={ui("选择资料包接收目录")}
                        onClick={() => void chooseDestination()}
                        disabled={busy}
                      >
                        <FolderOpen size={16} />
                      </button>
                    </div>
                  </label>
                )}
              </>
            )}
            {preview && (
              <div className="transfer-preview">
                {preview.aliasConflicts?.map((c) => (
                  <p className="tag-form-error" role="alert" key={c}>
                    {c}
                  </p>
                ))}
                {!!preview.projectCount && (
                  <p>
                    {tf(
                      "包含 {0} 个项目、{1} 条成员用途和 {2} 条引用。",
                      preview.projectCount,
                      preview.projectMemberCount || 0,
                      preview.evidenceRefCount || 0,
                    )}
                  </p>
                )}
                {!!preview.boardCardCount && (
                  <p>
                    {tf(
                      "研究板「{0}」· {1} 张卡片",
                      preview.boardTitle,
                      preview.boardCardCount,
                    )}
                  </p>
                )}
                {!!preview.boardMissingReferenceCount && (
                  <p className="muted">
                    {tf(
                      "{0} 条引用已缺失或移除，交接时保留占位。",
                      preview.boardMissingReferenceCount,
                    )}
                  </p>
                )}
                {!!preview.selectedBranchCount && (
                  <div>
                    <p>
                      {tf(
                        "包含 {0} 个选中方案和 {1} 个所需祖先。",
                        preview.selectedBranchCount,
                        preview.ancestorBranchCount || 0,
                      )}
                    </p>
                    <ul>
                      {preview.branches?.map((item) => (
                        <li key={item.id}>
                          <span>{item.name}</span>
                          <small>
                            {ui(item.selected ? "选中方案" : "派生基准")}
                          </small>
                        </li>
                      ))}
                    </ul>
                    {!!(
                      preview.missingBranchMaterialCount ||
                      preview.unavailableBranchReferenceCount
                    ) && (
                      <p className="muted">
                        {tf(
                          "{0} 项资料未附原件，{1} 条引用仅保留历史记录。",
                          preview.missingBranchMaterialCount || 0,
                          preview.unavailableBranchReferenceCount || 0,
                        )}
                      </p>
                    )}
                  </div>
                )}
                {!!(preview.omittedMemberCount || preview.excerptOnlyCount) && (
                  <p className="muted">
                    {tf(
                      "部分交接：{0} 条成员未包含，{1} 条引用仅保留摘录或区域信息。",
                      preview.omittedMemberCount || 0,
                      preview.excerptOnlyCount || 0,
                    )}
                  </p>
                )}
                {!!preview.originConflicts?.length && (
                  <p className="tag-form-error" role="alert">
                    {ui(
                      "当前库已有同源资料或项目；请在独立资料库接收，当前版本不自动合并。",
                    )}
                  </p>
                )}
                <div className="transfer-counts">
                  <strong>
                    {preview.fileCount} {ui("个文件")}
                  </strong>
                  <span>{size(preview.bytes)}</span>
                  {!!preview.aliasCount && (
                    <span>
                      {preview.aliasCount} {ui("个别名")}
                    </span>
                  )}
                  {preview.tagCount !== undefined && (
                    <span>
                      {preview.tagCount} {ui("个标签")}
                    </span>
                  )}
                </div>
                {preview.files.length > 0 && (
                  <details>
                    <summary>
                      {ui("查看文件清单")}
                      {preview.fileCount > 100 ? ui("（前 100 项）") : ""}
                    </summary>
                    <ul>
                      {preview.files.map((f, i) => (
                        <li key={i}>
                          <span>{f.name}</span>
                          <small>
                            {f.tagCount} {ui("标签")}
                            {f.hasNote ? ui(" · 备注") : ""}
                            {f.favorite ? ui(" · 收藏") : ""}
                          </small>
                        </li>
                      ))}
                    </ul>
                  </details>
                )}
              </div>
            )}
            {missing.length > 0 && (
              <div role="alert" className="tag-form-error">
                <p>
                  {missing.length}{" "}
                  {ui("个原文件缺失或变化，请刷新或重新关联后导出。")}
                </p>
                <details>
                  <summary>{ui("查看文件")}</summary>
                  {missing.map((name, i) => (
                    <p key={i}>{name}</p>
                  ))}
                </details>
              </div>
            )}
            <p className="subtle">
              {isExport
                ? ui(
                    "原文件保留，不包含 AI 配置。单包最多 10,000 个文件 / 8 GB。",
                  )
                : ui(
                    "同名标签复用；已有文件、备注与收藏保留。待确认 AI 标签继续待确认，导入不会触发 AI 识别。同一资料包只能导入一次。",
                  )}
            </p>
            {busy ? (
              <div className="transfer-working" role="status">
                {status ? (
                  <TransferProgress status={status} />
                ) : (
                  <>
                    <TaskGlyph status="working" />
                    <span>
                      {ui(phase)} {ui("· 已处理")}
                      {size(processed)}
                    </span>
                  </>
                )}
                <button
                  className="button quiet"
                  disabled={cancelling || !cancelAvailable}
                  onClick={() => {
                    setCancelling(true);
                    void api("package.cancel").catch((e) =>
                      setError(message(e)),
                    );
                  }}
                >
                  {cancelling ? ui("正在取消…") : ui("取消任务")}
                </button>
                <button className="button" onClick={onClose}>
                  {ui("后台运行")}
                </button>
              </div>
            ) : (
              <button
                className="button primary"
                onClick={() => void start()}
                disabled={
                  !preview ||
                  missing.length > 0 ||
                  !!preview?.aliasConflicts?.length ||
                  !!preview?.originConflicts?.length ||
                  !path.trim() ||
                  (!isExport && preview.fileCount > 0 && !destination.trim())
                }
              >
                {isExport ? <Download size={16} /> : <Upload size={16} />}{" "}
                {isExport ? ui("导出资料包") : ui("确认导入")}
              </button>
            )}
          </>
        ) : (
          <div ref={resultFocus} role="status" className="export-result">
            <strong>
              {preview?.boardCardCount
                ? ui(isExport ? "研究板资料包已导出" : "研究板已导入")
                : preview?.selectedBranchCount && result.fileCount === 0
                  ? ui(isExport ? "方案资料包已导出" : "方案已导入")
                  : `${ui(isExport ? "已导出" : "已导入")} ${result.fileCount} ${ui("个文件")}`}
            </strong>
            {(isExport || result.fileCount > 0) && (
              <p className="export-path">{result.path}</p>
            )}
            {result.notice && <p>{result.notice}</p>}
            {!isExport && result.fileCount > 0 && (
              <button
                className="button"
                onClick={() =>
                  void api("export.reveal", { path: result.path }).catch((e) =>
                    setError(message(e)),
                  )
                }
              >
                <FolderOpen size={16} />
                {ui("打开资料文件夹")}
              </button>
            )}
          </div>
        )}
        {error && (
          <p role="alert" className="tag-form-error">
            {error}
          </p>
        )}
      </div>
    </Modal>
  );
}
