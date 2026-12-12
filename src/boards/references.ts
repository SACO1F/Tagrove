import type { ContentAnchor } from "../search/anchors";

export type BoardReference = {
  id: string;
  version?: number;
  fileId: string | null;
  note: string;
  validity: string;
  body:
    | { kind: "text"; anchor: ContentAnchor }
    | {
        kind: "image";
        source: { fileId: string; revision: string; identity: string };
        rect: { x: number; y: number; width: number; height: number };
      };
};
export type ReferenceLoad = {
  loaded: boolean;
  complete: boolean;
  failed: boolean;
};

// An absent row on a partially loaded page is not evidence of a deleted source.
export function describeReference(
  id: string,
  refs: BoardReference[],
  load: ReferenceLoad,
) {
  const reference = refs.find((r) => r.id === id);
  if (!reference)
    return {
      reference,
      summary: "",
      revision: "",
      canOpen: false,
      kind: "引用卡片",
      status: load.failed
        ? "引用读取失败"
        : !load.loaded || !load.complete
          ? "引用尚未加载"
          : "引用已移除或不可用",
    };
  const status = load.failed
    ? "引用状态未刷新"
    : reference.validity === "needs_review"
      ? "待核对"
      : reference.validity !== "current" || !reference.fileId
        ? "暂时无法核验"
        : "当前有效";
  return {
    reference,
    kind: reference.body.kind === "text" ? "原文摘录" : "图像区域",
    summary:
      reference.body.kind === "text"
        ? reference.body.anchor.quote
        : reference.note,
    revision:
      reference.body.kind === "text"
        ? reference.body.anchor.source.revision
        : reference.body.source.revision,
    status,
    canOpen:
      !load.failed && !!reference.fileId && reference.validity === "current",
  };
}

export function describeBranchReference(
  id: string,
  refs: BoardReference[],
  load: ReferenceLoad,
  captured?: { summary: string; version: number },
) {
  const info = describeReference(id, refs, load);
  if (!captured) return info;
  const replaced =
    info.reference?.version != null &&
    info.reference.version !== captured.version;
  return {
    ...info,
    summary: captured.summary || info.summary,
    reference: replaced ? undefined : info.reference,
    revision: replaced ? "" : info.revision,
    canOpen: !replaced && info.canOpen,
    status: replaced ? "引用版本已更新" : info.status,
  };
}
