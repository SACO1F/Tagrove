import { useState } from "react";
import { GitCompareArrows } from "lucide-react";
import { GlideSelect } from "../GlideSelect";
import { t as ui, tf } from "../i18n";
import {
  branches,
  type Branch,
  type BranchObject,
  type BranchState,
  type BranchSummary,
  type Comparison,
  type MergePreview,
} from "./branchApi";

export type Run = (work: () => Promise<void>) => void;

const typeNames = {
  boardTitle: "研究板名称",
  material: "资料",
  node: "卡片",
  edge: "连线",
  reference: "引用",
  decision: "取舍",
};
const deltaNames = { added: "新增", removed: "移除", modified: "修改" };
const fieldNames: Record<string, string> = {
  existence: "存在状态",
  title: "名称",
  intent: "用途",
  judgment: "参考或采用",
  content: "内容",
  x: "横坐标",
  y: "纵坐标",
  width: "宽度",
  height: "高度",
  parent: "所属分组",
  source: "起点",
  target: "终点",
  relation: "关系",
  label: "标签",
  capturedReference: "历史引用",
  explanation: "说明",
  reason: "理由",
  links: "关联证据",
};

export function objectKey(object: BranchObject) {
  return "id" in object ? `${object.kind}:${object.id}` : object.kind;
}

function description(
  object: BranchObject,
  state: BranchState,
  names: Record<string, { name: string }>,
): string | undefined {
  switch (object.kind) {
    case "boardTitle":
      return state.board.title;
    case "reference":
      return (
        state.records.references[object.id]?.summary ||
        (state.records.references[object.id] ? ui("已保存引用") : undefined)
      );
    case "decision": {
      const d = state.records.decisions[object.id];
      return d ? `${d.explanation}\n${d.reason}` : undefined;
    }
    case "material": {
      const m = state.records.materials[object.id];
      return m
        ? [
            names[object.id]?.name,
            ui(m.judgment === "adopted" ? "已采用" : "参考"),
            m.intent,
          ]
            .filter(Boolean)
            .join(" · ")
        : undefined;
    }
    case "node": {
      const n = state.board.nodes[object.id];
      if (!n) return undefined;
      const title =
        n.content.kind === "text"
          ? n.content.text
          : n.content.kind === "group"
            ? n.content.title
            : state.records.references[n.content.referenceId]?.summary;
      const group = n.parentId
        ? state.board.nodes[n.parentId]?.content
        : undefined;
      return [
        title || ui("卡片"),
        tf(
          "位置 {0}, {1}，尺寸 {2} × {3}",
          ...[n.x, n.y, n.width, n.height].map(Math.round),
        ),
        group?.kind === "group" ? group.title : undefined,
      ]
        .filter(Boolean)
        .join("\n");
    }
    case "edge": {
      const edge = state.board.edges[object.id];
      if (!edge) return undefined;
      const endpoint = (id: string) =>
        description({ kind: "node", id }, state, names)?.split("\n")[0] ??
        ui("卡片");
      return [
        edge.label,
        ui(
          edge.relation === "supports"
            ? "支持"
            : edge.relation === "contrasts"
              ? "对照"
              : "相关",
        ),
        tf("{0} 到 {1}", endpoint(edge.source), endpoint(edge.target)),
      ]
        .filter(Boolean)
        .join(" · ");
    }
  }
}

export function BranchMerge({
  branch,
  items,
  disabled,
  readOnly,
  run,
  onApply,
}: {
  branch: Branch;
  items: BranchSummary[];
  disabled: boolean;
  readOnly: boolean;
  run: Run;
  onApply: (branch: Branch) => void;
}) {
  const [sourceId, setSource] = useState("");
  const [comparison, setComparison] = useState<Comparison>();
  const [take, setTake] = useState<Record<string, BranchObject>>({});
  const [ungroup, setUngroup] = useState<string[]>([]);
  const [preview, setPreview] = useState<MergePreview>();
  const [missing, setMissing] = useState<MergePreview["missing"]>([]);
  const source = items.find((item) => item.id === sourceId);
  const selection = { takeSource: Object.values(take), ungroup };
  const canMerge = !readOnly && source?.status === "active";
  const stale = !!comparison && comparison.targetVersion !== branch.version;

  function reset() {
    setComparison(undefined);
    setTake({});
    setUngroup([]);
    setMissing([]);
    setPreview(undefined);
  }
  function label(object: BranchObject) {
    if (!comparison) return ui(typeNames[object.kind]);
    const title =
      description(object, comparison.source, branch.files) ??
      description(object, comparison.target, branch.files) ??
      description(object, comparison.basis, branch.files);
    return title
      ? `${ui(typeNames[object.kind])} · ${title.split("\n")[0]}`
      : ui(typeNames[object.kind]);
  }
  return (
    <div className="scheme-page">
      <div className="scheme-row">
        <GlideSelect
          ariaLabel={ui("选择源方案")}
          value={sourceId}
          disabled={disabled}
          options={[
            { value: "", label: ui("选择源方案") },
            ...items
              .filter((item) => item.id !== branch.id)
              .map((item) => ({ value: item.id, label: item.name })),
          ]}
          onChange={(id) => {
            setSource(id);
            reset();
          }}
        />
        <button
          className="button"
          disabled={disabled || !source}
          onClick={() =>
            run(async () => {
              reset();
              setComparison(await branches.compare(sourceId, branch.id));
            })
          }
        >
          <GitCompareArrows size={15} />
          {ui("比较方案")}
        </button>
      </div>
      {stale && (
        <p className="board-error" role="status">
          {ui("方案已更新，请重新比较。")}
        </p>
      )}
      {comparison && !stale && (
        <>
          {!comparison.differences.length && (
            <p className="project-muted">
              {ui("两个方案相对于共同基准没有变化。")}
            </p>
          )}
          {comparison.differences.length > 0 && (
            <ul className="scheme-list scheme-differences">
              {comparison.differences.map((diff) => {
                const key = objectKey(diff.object);
                const canTake = canMerge && !!diff.source && !diff.sameResult;
                return (
                  <li key={key}>
                    <div className="scheme-row">
                      {canTake ? (
                        <label className="scheme-check">
                          <input
                            type="checkbox"
                            disabled={disabled}
                            checked={key in take}
                            onChange={(event) => {
                              const checked = event.target.checked;
                              setTake((old) => {
                                const next = { ...old };
                                if (checked) next[key] = diff.object;
                                else delete next[key];
                                return next;
                              });
                              setUngroup([]);
                              setPreview(undefined);
                              setMissing([]);
                            }}
                          />
                          {label(diff.object)}
                        </label>
                      ) : (
                        <strong>{label(diff.object)}</strong>
                      )}
                      {diff.sameResult && (
                        <span className="project-muted">{ui("双方一致")}</span>
                      )}
                      {!!diff.conflicts.length && (
                        <span className="scheme-conflict">
                          {tf(
                            "冲突：{0}",
                            diff.conflicts
                              .map((field) => ui(fieldNames[field] || field))
                              .join(", "),
                          )}
                        </span>
                      )}
                    </div>
                    <dl className="scheme-values">
                      <div>
                        <dt>{ui("共同基准")}</dt>
                        <dd>
                          {description(
                            diff.object,
                            comparison.basis,
                            branch.files,
                          ) ?? ui("无此项")}
                        </dd>
                      </div>
                      <div>
                        <dt>
                          {ui("源方案")}
                          {diff.source &&
                            ` · ${ui(deltaNames[diff.source.kind])}`}
                        </dt>
                        <dd>
                          {description(
                            diff.object,
                            comparison.source,
                            branch.files,
                          ) ?? ui("无此项")}
                        </dd>
                      </div>
                      <div>
                        <dt>
                          {ui("目标方案")}
                          {diff.target &&
                            ` · ${ui(deltaNames[diff.target.kind])}`}
                        </dt>
                        <dd>
                          {description(
                            diff.object,
                            comparison.target,
                            branch.files,
                          ) ?? ui("无此项")}
                        </dd>
                      </div>
                    </dl>
                  </li>
                );
              })}
            </ul>
          )}
          {!!missing.length && (
            <ul className="scheme-list board-error" aria-label={ui("缺失依赖")}>
              {missing.map(({ object, required }) => {
                const movingId =
                  object.kind === "node" &&
                  required.kind === "node" &&
                  comparison.target.board.nodes[object.id]?.parentId ===
                    required.id &&
                  !comparison.source.board.nodes[required.id] &&
                  !(objectKey(object) in take)
                    ? object.id
                    : undefined;
                return (
                  <li key={`${objectKey(object)}/${objectKey(required)}`}>
                    {tf("{0} 需要 {1}", label(object), label(required))}
                    {movingId && (
                      <label className="scheme-check">
                        <input
                          type="checkbox"
                          disabled={disabled}
                          checked={ungroup.includes(movingId)}
                          onChange={(event) => {
                            setUngroup(
                              event.target.checked
                                ? [...ungroup, movingId]
                                : ungroup.filter((id) => id !== movingId),
                            );
                            setPreview(undefined);
                          }}
                        />
                        {ui("将此卡片移到顶层")}
                      </label>
                    )}
                  </li>
                );
              })}
            </ul>
          )}
          {canMerge && (
            <div className="scheme-row">
              <button
                className="button"
                disabled={disabled || !selection.takeSource.length}
                onClick={() =>
                  run(async () => {
                    setPreview(undefined);
                    const next = await branches.preview(
                      sourceId,
                      branch.id,
                      selection,
                    );
                    if (
                      next.confirmation &&
                      (next.confirmation.sourceVersion !==
                        comparison.sourceVersion ||
                        next.confirmation.targetVersion !==
                          comparison.targetVersion)
                    ) {
                      reset();
                      throw new Error(ui("方案已更新，请重新比较。"));
                    }
                    setPreview(next);
                    setMissing(next.missing);
                  })
                }
              >
                {ui("预览合并")}
              </button>
              <button
                className="button primary"
                disabled={disabled || !preview?.confirmation}
                onClick={() =>
                  run(async () => {
                    if (!preview?.confirmation) return;
                    const confirmation = preview.confirmation;
                    setPreview(undefined);
                    const result = await branches.merge(
                      sourceId,
                      branch.id,
                      selection,
                      confirmation,
                    );
                    reset();
                    onApply(result);
                  })
                }
              >
                {ui("合并所选变化")}
              </button>
            </div>
          )}
          {preview?.after && (
            <section aria-label={ui("合并后的变化")}>
              <h4>{ui("合并后的变化")}</h4>
              <ul className="scheme-list">
                {preview.objects.map((object) => (
                  <li key={objectKey(object)}>
                    <strong>{label(object)}</strong>
                    <p>
                      {description(object, preview.after!, branch.files) ??
                        ui("将移除此项")}
                    </p>
                  </li>
                ))}
              </ul>
            </section>
          )}
        </>
      )}
    </div>
  );
}
