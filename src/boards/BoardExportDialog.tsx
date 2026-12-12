import { useEffect, useId, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { save } from "@tauri-apps/plugin-dialog";
import { api, message } from "../api";
import { Modal } from "../components";
import { TransferDialog, type BoardSelection } from "../TransferDialog";
import { t as ui, tf } from "../i18n";
import type { Board, Card } from "./model";

type Availability =
  "current" | "sourceMissing" | "needsReview" | "unverifiable";
type Source =
  | { status: "referenceMissing" }
  | {
      status: "saved";
      availability: Availability;
      sourceName: string | null;
      note: string;
      excerpt: { kind: "image" } | { kind: "text"; quote: string };
    };
type Preview = { board: Board; manifest: { sources: Record<string, Source> } };
type PreviewRequest = {
  boardId: string;
  expectedVersion: number;
  scope?: { kind: "cards"; nodeIds: string[] };
  publication: { author?: string; license?: string };
};
type PreviewState =
  | { request: PreviewRequest; preview: Preview }
  | { request: PreviewRequest; error: string };
type ExportResult = {
  path: string;
  imageCount: number;
  omittedImageReferenceIds: string[];
};

const unavailableCopy: Record<
  Exclude<Availability, "current">,
  () => string
> = {
  sourceMissing: () => ui("原件缺失"),
  needsReview: () => ui("来源待核对"),
  unverifiable: () => ui("暂时无法验证"),
};

function cardSummary(card: Card, sources: Record<string, Source>): string {
  const { content } = card;
  let summary = "";
  switch (content.kind) {
    case "group":
      summary = content.title;
      break;
    case "text":
      summary = content.text;
      break;
    case "reference": {
      const source = sources[content.referenceId];
      if (source?.status === "saved")
        summary =
          source.note.trim() ||
          (source.excerpt.kind === "text"
            ? source.excerpt.quote
            : (source.sourceName ?? ""));
      break;
    }
  }
  const characters = Array.from(summary.trim().replace(/\s+/g, " "));
  return characters.length > 96
    ? characters.slice(0, 96).join("") + "…"
    : characters.join("");
}

const cardKind = {
  group: () => ui("分组"),
  text: () => ui("文字卡片"),
  reference: () => ui("引用卡片"),
};

export function BoardExportDialog({
  boardId,
  version,
  onClose,
}: {
  boardId: string;
  version: number;
  onClose: () => void;
}) {
  const [catalog, setCatalog] = useState<Preview>();
  const [scope, setScope] = useState<"all" | "cards">("all");
  const [cardIds, setCardIds] = useState<string[]>([]);
  const [checkedImages, setCheckedImages] = useState<string[]>([]);
  const [previewState, setPreviewState] = useState<PreviewState>();
  const [retry, setRetry] = useState(0);
  const [author, setAuthor] = useState("");
  const [license, setLicense] = useState("");
  const [result, setResult] = useState<ExportResult>();
  const [handoff, setHandoff] = useState<BoardSelection>();
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const active = useRef(false);
  const lock = useRef(false);
  const closeResult = useRef<HTMLButtonElement>(null);
  const scopeName = useId();
  const lengthErrorId = useId();

  const request = useMemo<PreviewRequest | undefined>(() => {
    const base = { boardId, expectedVersion: version, publication: {} };
    if (scope === "all") return base;
    if (cardIds.length)
      return { ...base, scope: { kind: "cards", nodeIds: cardIds } };
  }, [boardId, version, scope, cardIds]);
  const current =
    request && previewState?.request === request ? previewState : undefined;
  const preview = current && "preview" in current ? current.preview : undefined;
  const previewError = current && "error" in current ? current.error : "";
  const cards = useMemo(
    () =>
      catalog
        ? Object.values(catalog.board.nodes).map((card) => ({
            ...card,
            summary: cardSummary(card, catalog.manifest.sources),
          }))
        : [],
    [catalog],
  );
  const authorTooLong = Array.from(author).length > 120;
  const licenseTooLong = Array.from(license).length > 2000;

  useEffect(() => {
    active.current = true;
    return () => {
      active.current = false;
    };
  }, []);

  useEffect(() => {
    if (result) closeResult.current?.focus();
  }, [result]);

  useEffect(() => {
    if (!request) return;
    let disposed = false;
    void api<Preview>("boards.exportPreview", request)
      .then((value) => {
        if (disposed) return;
        if (!request.scope) setCatalog(value);
        setPreviewState({ request, preview: value });
        setCheckedImages((ids) =>
          ids.filter((id) => {
            const source = value.manifest.sources[id];
            return (
              source?.status === "saved" &&
              source.availability === "current" &&
              source.excerpt.kind === "image"
            );
          }),
        );
      })
      .catch((error) => {
        if (!disposed) setPreviewState({ request, error: message(error) });
      });
    return () => {
      disposed = true;
    };
  }, [request, retry]);

  function updateCards(next: string[]) {
    setError("");
    setCardIds(next);
    const references = new Set(
      next
        .map((id) => catalog?.board.nodes[id]?.content)
        .flatMap((content) =>
          content?.kind === "reference" ? [content.referenceId] : [],
        ),
    );
    setCheckedImages((ids) => ids.filter((id) => references.has(id)));
  }

  const sources = Object.entries(preview?.manifest.sources ?? {});
  const unresolved = sources.filter(
    ([, source]) =>
      source.status === "referenceMissing" || source.availability !== "current",
  ).length;
  const images = sources.flatMap(([id, source]) =>
    source.status === "saved" && source.excerpt.kind === "image"
      ? [{ id, ...source }]
      : [],
  );
  const canSave =
    request && preview && !busy && !authorTooLong && !licenseTooLong;

  async function exportZip() {
    if (!canSave || lock.current || result) return;
    const board = {
      ...request,
      publication: { author: author.trim(), license: license.trim() },
    };
    const imageReferenceIds = images
      .filter(
        ({ id, availability }) =>
          availability === "current" && checkedImages.includes(id),
      )
      .map(({ id }) => id);
    lock.current = true;
    setBusy(true);
    setError("");
    try {
      const path = await save({
        title: ui("保存研究板导出包"),
        defaultPath: "research-board.zip",
        filters: [{ name: ui("ZIP 压缩包"), extensions: ["zip"] }],
      });
      if (!path || !active.current) return;
      const value = await api<ExportResult>("boards.export", {
        board,
        path,
        imageReferenceIds,
      });
      if (active.current) setResult(value);
    } catch (error) {
      if (active.current) setError(message(error));
    } finally {
      lock.current = false;
      if (active.current) setBusy(false);
    }
  }

  if (handoff)
    return createPortal(
      <TransferDialog
        mode="export"
        ids={[]}
        tags={[]}
        boardSelection={handoff}
        onClose={() => setHandoff(undefined)}
        onImported={() => {}}
      />,
      document.body,
    );

  return createPortal(
    <Modal
      title={ui("导出研究板")}
      onClose={onClose}
      dismissDisabled={busy}
      className="board-export-dialog"
    >
      <div className="modal-content board-export" aria-busy={busy}>
        {result ? (
          <div role="status">
            <p>{tf("已保存 ZIP，包含 {0} 张原图。", result.imageCount)}</p>
            {result.omittedImageReferenceIds.length > 0 && (
              <p>
                {tf(
                  "{0} 张原图因来源不可用而省略。",
                  result.omittedImageReferenceIds.length,
                )}
              </p>
            )}
            <p className="board-export-path">{result.path}</p>
            <p>{ui("解压后打开 index.html，即可离线阅读。")}</p>
          </div>
        ) : (
          <>
            <p>{ui("ZIP 包含离线阅读页、Markdown 和来源清单。")}</p>
            <fieldset className="board-export-section">
              <legend>{ui("导出范围")}</legend>
              <div className="board-export-scope">
                <label>
                  <input
                    name={scopeName}
                    type="radio"
                    checked={scope === "all"}
                    disabled={busy}
                    onChange={() => {
                      setError("");
                      setScope("all");
                    }}
                  />
                  {ui("整张研究板")}
                </label>
                <label>
                  <input
                    name={scopeName}
                    type="radio"
                    checked={scope === "cards"}
                    disabled={busy || !cards.length}
                    onChange={() => {
                      updateCards(cardIds);
                      setScope("cards");
                    }}
                  />
                  {ui("自选卡片")}
                </label>
              </div>
              {scope === "cards" && (
                <>
                  <div className="board-export-selection">
                    <span role="status">
                      {tf(
                        "已选 {0} / {1} 张卡片",
                        cardIds.length,
                        cards.length,
                      )}
                    </span>
                    <button
                      className="button"
                      type="button"
                      disabled={busy || cardIds.length === cards.length}
                      onClick={() => updateCards(cards.map((card) => card.id))}
                    >
                      {ui("全选")}
                    </button>
                    <button
                      className="button"
                      type="button"
                      disabled={busy || !cardIds.length}
                      onClick={() => updateCards([])}
                    >
                      {ui("清空选择")}
                    </button>
                  </div>
                  <div
                    className="board-export-options"
                    role="group"
                    aria-label={ui("要导出的卡片")}
                  >
                    {cards.map((card, index) => {
                      return (
                        <label key={card.id}>
                          <input
                            type="checkbox"
                            disabled={busy}
                            checked={cardIds.includes(card.id)}
                            onChange={(event) =>
                              updateCards(
                                event.currentTarget.checked
                                  ? [...cardIds, card.id]
                                  : cardIds.filter((id) => id !== card.id),
                              )
                            }
                          />
                          <span>
                            <strong>
                              {tf(
                                "卡片 {0} · {1}",
                                index + 1,
                                cardKind[card.content.kind](),
                              )}
                            </strong>
                            {card.summary && <span>{card.summary}</span>}
                          </span>
                        </label>
                      );
                    })}
                  </div>
                </>
              )}
            </fieldset>
            {request && !current && (
              <p role="status">{ui("正在核对导出来源…")}</p>
            )}
            {previewError && (
              <div className="board-export-preview-error">
                <p role="alert" className="board-error">
                  {previewError}
                </p>
                <button
                  className="button"
                  type="button"
                  onClick={() => {
                    setPreviewState(undefined);
                    setRetry((value) => value + 1);
                  }}
                >
                  {ui("重试预览")}
                </button>
              </div>
            )}
            {unresolved > 0 && (
              <p>
                {tf(
                  "{0} 条引用的来源缺失或需要核对，导出中会标明状态。",
                  unresolved,
                )}
              </p>
            )}
            {preview && (
              <fieldset className="board-export-section">
                <legend>{ui("随包附带的原图")}</legend>
                {images.length > 0 ? (
                  <div className="board-export-options">
                    {images.map(({ id, availability, sourceName, note }) => (
                      <label key={id}>
                        <input
                          type="checkbox"
                          disabled={busy || availability !== "current"}
                          checked={
                            availability === "current" &&
                            checkedImages.includes(id)
                          }
                          onChange={(event) => {
                            const checked = event.currentTarget.checked;
                            setCheckedImages((ids) =>
                              checked
                                ? [...ids, id]
                                : ids.filter((saved) => saved !== id),
                            );
                          }}
                        />
                        <span>
                          <strong>{sourceName || ui("未找到原件")}</strong>
                          {note && <span>{note}</span>}
                          {availability !== "current" && (
                            <span>{unavailableCopy[availability]()}</span>
                          )}
                        </span>
                      </label>
                    ))}
                  </div>
                ) : (
                  <p>{ui("当前范围没有图像引用。")}</p>
                )}
              </fieldset>
            )}
            <fieldset className="board-export-section board-export-fields">
              <legend>{ui("阅读页信息（可选）")}</legend>
              <label>
                {ui("署名")}
                <input
                  value={author}
                  disabled={busy}
                  onChange={(event) => setAuthor(event.currentTarget.value)}
                  aria-invalid={authorTooLong}
                  aria-describedby={authorTooLong ? lengthErrorId : undefined}
                />
              </label>
              <label>
                {ui("许可说明")}
                <textarea
                  rows={2}
                  value={license}
                  disabled={busy}
                  onChange={(event) => setLicense(event.currentTarget.value)}
                  aria-invalid={licenseTooLong}
                  aria-describedby={licenseTooLong ? lengthErrorId : undefined}
                />
              </label>
              {(authorTooLong || licenseTooLong) && (
                <p id={lengthErrorId} className="board-error" role="alert">
                  {ui("署名最多 120 字符，许可说明最多 2,000 字符。")}
                </p>
              )}
            </fieldset>
          </>
        )}
        {error && (
          <p className="board-error" role="alert">
            {error}
          </p>
        )}
      </div>
      <footer className="board-export-actions">
        <button
          className="button"
          type="button"
          onClick={onClose}
          disabled={busy}
          ref={result ? closeResult : undefined}
        >
          {result ? ui("关闭") : ui("取消")}
        </button>
        {!result && (
          <>
            <button
              className="button"
              type="button"
              disabled={
                busy || !preview || !Object.keys(preview.board.nodes).length
              }
              onClick={() => {
                if (preview)
                  setHandoff({
                    boardId,
                    expectedVersion: version,
                    nodeIds: Object.keys(preview.board.nodes),
                  });
              }}
            >
              {ui("交接为资料包…")}
            </button>
            <button
              className="button primary"
              type="button"
              disabled={!canSave}
              onClick={() => void exportZip()}
            >
              {busy ? ui("正在导出…") : ui("保存 ZIP…")}
            </button>
          </>
        )}
      </footer>
    </Modal>,
    document.body,
  );
}
