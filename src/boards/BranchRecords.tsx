import { useState } from "react";
import { GlideSelect } from "../GlideSelect";
import { t as ui, tf, msg, type UiCopy } from "../i18n";
import type { ProjectMemberDetail } from "../projects";
import {
  branches,
  type Branch,
  type Decision,
  type EvidenceLink,
  type Material,
} from "./branchApi";
import {
  describeReference,
  type BoardReference,
  type ReferenceLoad,
} from "./references";
import type { Run } from "./BranchMerge";

type Props = {
  branch: Branch;
  members: ProjectMemberDetail[];
  refs: BoardReference[];
  refLoad: ReferenceLoad;
  disabled: boolean;
  readOnly: boolean;
  run: Run;
  onApply: (branch: Branch) => void;
  onDraft: (dirty: boolean) => void;
  ask: (title: UiCopy, text: UiCopy, label?: UiCopy) => Promise<boolean>;
};
const blankDecision: Omit<Decision, "version"> = {
  explanation: "",
  reason: "",
  links: [],
};

export function BranchRecords({
  branch,
  members,
  refs,
  refLoad,
  disabled,
  readOnly,
  run,
  onApply,
  onDraft,
  ask,
}: Props) {
  const { materials, references, decisions } = branch.state.records;
  const [memberId, setMemberId] = useState("");
  const [material, setMaterial] = useState<{ id: string; value: Material }>();
  const [draft, setDraft] = useState<{
    id?: string;
    version?: number;
    value: typeof blankDecision;
  }>();
  const [linkValue, setLinkValue] = useState("");
  const membersToAdd = members.filter(
    (member) => !member.removed && !materials[member.fileId],
  );
  const recordBusy = !!material || !!draft;
  const locked = disabled || readOnly;

  function editMaterial(id: string, value: Material) {
    setMaterial({ id, value });
    onDraft(true);
  }
  function editDecision(id?: string, record?: Decision) {
    setDraft({
      id,
      version: record?.version,
      value: record
        ? {
            explanation: record.explanation,
            reason: record.reason,
            links: record.links,
          }
        : blankDecision,
    });
    setLinkValue("");
    onDraft(true);
  }
  function closeDraft() {
    setDraft(undefined);
    setMaterial(undefined);
    onDraft(false);
  }
  function labelLink(link: EvidenceLink) {
    if (link.kind === "material")
      return (
        branch.files[link.id]?.name ??
        members.find((member) => member.fileId === link.id)?.name ??
        ui("原件不可用")
      );
    const live = describeReference(link.id, refs, refLoad);
    const version = references[link.id]?.version;
    const status =
      version && live.reference && live.reference.version !== version
        ? "引用版本已更新"
        : live.status;
    const title =
      references[link.id]?.summary || live.summary || ui("已保存引用");
    return `${title} · ${ui(status)}`;
  }
  const links: EvidenceLink[] = [
    ...Object.keys(materials).map((id): EvidenceLink => ({
      kind: "material",
      id,
    })),
    ...Array.from(
      new Set([
        ...Object.keys(references),
        ...refs
          .filter((ref) => ref.validity === "current")
          .map((ref) => ref.id),
      ]),
    ).map((id): EvidenceLink => ({ kind: "reference", id })),
  ];
  const linkKey = ({ kind, id }: EvidenceLink) => `${kind}:${id}`;
  const availableLinks = links.filter(
    (link) =>
      !draft?.value.links.some(
        (existing) => linkKey(existing) === linkKey(link),
      ),
  );

  return (
    <div className="scheme-page">
      <section>
        <h4>{ui("分支资料")}</h4>
        {!Object.keys(materials).length && (
          <p className="project-muted">
            {ui("可从项目成员添加资料并记录用途。")}
          </p>
        )}
        <ul className="scheme-list">
          {Object.entries(materials).map(([id, value]) => (
            <li key={id}>
              <div className="scheme-row">
                <strong>{branch.files[id]?.name ?? ui("原件不可用")}</strong>
                <span className="project-muted">
                  {ui(value.judgment === "adopted" ? "已采用" : "参考")}
                  {branch.files[id] &&
                    !branch.files[id].available &&
                    ` · ${ui("原件不可用")}`}
                </span>
                {!readOnly && (
                  <button
                    className="button"
                    disabled={disabled || recordBusy}
                    onClick={() => editMaterial(id, value)}
                  >
                    {ui("编辑用途")}
                  </button>
                )}
              </div>
              {!!value.intent && <p>{value.intent}</p>}
            </li>
          ))}
        </ul>
        {!readOnly && !recordBusy && (
          <div className="scheme-row">
            <GlideSelect
              ariaLabel={ui("选择项目资料")}
              value={memberId}
              disabled={disabled}
              options={[
                { value: "", label: ui("选择项目资料") },
                ...membersToAdd.map((member) => ({
                  value: member.fileId,
                  label: member.name,
                })),
              ]}
              onChange={setMemberId}
            />
            <button
              className="button"
              disabled={
                disabled ||
                !membersToAdd.some((member) => member.fileId === memberId)
              }
              onClick={() => {
                const member = membersToAdd.find(
                  (item) => item.fileId === memberId,
                );
                if (member)
                  editMaterial(member.fileId, {
                    intent: member.intent,
                    judgment:
                      member.state === "adopted" ? "adopted" : "reference",
                  });
              }}
            >
              {ui("添加到分支")}
            </button>
          </div>
        )}
        {material && (
          <form
            className="scheme-form"
            onSubmit={(event) => {
              event.preventDefault();
              run(async () => {
                onApply(
                  await branches.edit(branch, {
                    materials: { ...materials, [material.id]: material.value },
                  }),
                );
                setMemberId("");
                closeDraft();
              });
            }}
          >
            <label>
              {ui("资料用途")}
              <textarea
                rows={2}
                value={material.value.intent}
                disabled={locked}
                onChange={(event) =>
                  setMaterial({
                    ...material,
                    value: { ...material.value, intent: event.target.value },
                  })
                }
              />
            </label>
            <GlideSelect
              ariaLabel={ui("参考或采用")}
              value={material.value.judgment}
              disabled={locked}
              options={[
                { value: "reference", label: ui("参考") },
                { value: "adopted", label: ui("已采用") },
              ]}
              onChange={(value) =>
                setMaterial({
                  ...material,
                  value: {
                    ...material.value,
                    judgment: value as Material["judgment"],
                  },
                })
              }
            />
            <div className="scheme-row">
              <button className="button primary" disabled={locked}>
                {ui("保存资料判断")}
              </button>
              <button
                className="button"
                type="button"
                disabled={disabled}
                onClick={closeDraft}
              >
                {ui("取消")}
              </button>
              {materials[material.id] && (
                <button
                  className="button"
                  type="button"
                  disabled={locked}
                  onClick={() =>
                    run(async () => {
                      if (
                        !(await ask(
                          msg("从分支移除资料？"),
                          msg(
                            "资料仍会保留在项目中。有关联取舍时，请先编辑取舍。",
                          ),
                          msg("移除"),
                        ))
                      )
                        return;
                      const next = { ...materials };
                      delete next[material.id];
                      onApply(await branches.edit(branch, { materials: next }));
                      closeDraft();
                    })
                  }
                >
                  {ui("从分支移除")}
                </button>
              )}
            </div>
          </form>
        )}
      </section>
      <section>
        <div className="scheme-row">
          <h4>{ui("取舍记录")}</h4>
          {!readOnly && (
            <button
              className="button"
              disabled={disabled || recordBusy}
              onClick={() => editDecision()}
            >
              {ui("新增取舍")}
            </button>
          )}
        </div>
        {!Object.keys(decisions).length && !draft && (
          <p className="project-muted">
            {ui("记录方案选择、理由和所依据的资料。")}
          </p>
        )}
        <ul className="scheme-list">
          {Object.entries(decisions).map(([id, record]) => (
            <li key={id}>
              <div className="scheme-row">
                <strong>{record.explanation}</strong>
                {!readOnly && (
                  <button
                    className="button"
                    disabled={disabled || recordBusy}
                    onClick={() => editDecision(id, record)}
                  >
                    {ui("编辑取舍")}
                  </button>
                )}
              </div>
              <p>{record.reason}</p>
              <ul className="scheme-links">
                {record.links.map((link) => (
                  <li key={linkKey(link)}>{labelLink(link)}</li>
                ))}
              </ul>
            </li>
          ))}
        </ul>
        {draft && (
          <form
            className="scheme-form"
            onSubmit={(event) => {
              event.preventDefault();
              run(async () => {
                const decision =
                  draft.id && draft.version
                    ? {
                        op: "update" as const,
                        id: draft.id,
                        expectedVersion: draft.version,
                        ...draft.value,
                      }
                    : { op: "create" as const, ...draft.value };
                const sources = new Set([
                  ...Object.keys(references),
                  ...draft.value.links
                    .filter((link) => link.kind === "reference")
                    .map((link) => link.id),
                ]);
                onApply(
                  await branches.edit(branch, {
                    decision,
                    references: [...sources],
                  }),
                );
                closeDraft();
              });
            }}
          >
            <label>
              {ui("取舍说明")}
              <textarea
                rows={2}
                required
                maxLength={4096}
                value={draft.value.explanation}
                disabled={locked}
                onChange={(event) =>
                  setDraft({
                    ...draft,
                    value: { ...draft.value, explanation: event.target.value },
                  })
                }
              />
            </label>
            <label>
              {ui("取舍理由")}
              <textarea
                rows={3}
                required
                maxLength={4096}
                value={draft.value.reason}
                disabled={locked}
                onChange={(event) =>
                  setDraft({
                    ...draft,
                    value: { ...draft.value, reason: event.target.value },
                  })
                }
              />
            </label>
            <div className="scheme-row">
              <GlideSelect
                ariaLabel={ui("选择关联证据")}
                value={linkValue}
                disabled={locked}
                options={[
                  { value: "", label: ui("选择关联证据") },
                  ...availableLinks.map((link) => ({
                    value: linkKey(link),
                    label: labelLink(link),
                  })),
                ]}
                onChange={setLinkValue}
              />
              <button
                className="button"
                type="button"
                disabled={
                  locked || !linkValue || draft.value.links.length >= 32
                }
                onClick={() => {
                  const link = availableLinks.find(
                    (item) => linkKey(item) === linkValue,
                  );
                  if (link) {
                    setDraft({
                      ...draft,
                      value: {
                        ...draft.value,
                        links: [...draft.value.links, link],
                      },
                    });
                    setLinkValue("");
                  }
                }}
              >
                {ui("关联证据")}
              </button>
            </div>
            <ul className="scheme-list">
              {draft.value.links.map((link) => (
                <li key={linkKey(link)} className="scheme-row">
                  <span>{labelLink(link)}</span>
                  <button
                    className="button"
                    type="button"
                    disabled={locked}
                    aria-label={tf("移除关联 {0}", labelLink(link))}
                    onClick={() =>
                      setDraft({
                        ...draft,
                        value: {
                          ...draft.value,
                          links: draft.value.links.filter(
                            (item) => linkKey(item) !== linkKey(link),
                          ),
                        },
                      })
                    }
                  >
                    {ui("移除")}
                  </button>
                </li>
              ))}
            </ul>
            <div className="scheme-row">
              <button
                className="button primary"
                disabled={
                  locked ||
                  !draft.value.explanation.trim() ||
                  !draft.value.reason.trim() ||
                  !draft.value.links.length
                }
              >
                {ui("保存取舍")}
              </button>
              <button
                className="button"
                type="button"
                disabled={disabled}
                onClick={closeDraft}
              >
                {ui("取消")}
              </button>
              {draft.id && (
                <button
                  className="button"
                  type="button"
                  disabled={locked}
                  onClick={() =>
                    run(async () => {
                      if (
                        !draft.id ||
                        !draft.version ||
                        !(await ask(
                          msg("移除这条取舍？"),
                          msg("取舍会从当前分支移除。"),
                          msg("移除"),
                        ))
                      )
                        return;
                      onApply(
                        await branches.edit(branch, {
                          decision: {
                            op: "remove",
                            id: draft.id,
                            expectedVersion: draft.version,
                          },
                        }),
                      );
                      closeDraft();
                    })
                  }
                >
                  {ui("移除取舍")}
                </button>
              )}
            </div>
          </form>
        )}
      </section>
    </div>
  );
}
