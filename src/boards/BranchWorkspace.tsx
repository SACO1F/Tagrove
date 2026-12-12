import { useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { GitBranch, Package } from "lucide-react";
import { GlideSelect } from "../GlideSelect";
import { TransferDialog } from "../TransferDialog";
import { message } from "../api";
import { t as ui, tf, msg, type UiCopy } from "../i18n";
import type { Project, ProjectMemberDetail } from "../projects";
import { branches, type Branch, type BranchSummary } from "./branchApi";
import { BranchMerge } from "./BranchMerge";
import { BranchRecords } from "./BranchRecords";
import type { Board } from "./model";
import type { BoardReference, ReferenceLoad } from "./references";
import "./branches.css";

type Props = {
  project: Project;
  board: Board;
  branch?: Branch;
  members: ProjectMemberDetail[];
  refs: BoardReference[];
  refLoad: ReferenceLoad;
  blocked: boolean;
  compareRequest?: object;
  onOpen: (branch?: Branch) => Promise<void>;
  onApply: (branch: Branch) => void;
  onDirty: (value: boolean) => void;
  ask: (title: UiCopy, text: UiCopy, label?: UiCopy) => Promise<boolean>;
};

export function BranchWorkspace({
  project,
  board,
  branch,
  members,
  refs,
  refLoad,
  blocked,
  compareRequest,
  onOpen,
  onApply,
  onDirty,
  ask,
}: Props) {
  const [open, setOpen] = useState(false);
  const trigger = useRef<HTMLButtonElement>(null);
  const [items, setItems] = useState<BranchSummary[]>([]);
  const [more, setMore] = useState(false);
  const [offset, setOffset] = useState(0);
  const [mode, setMode] = useState<"records" | "merge">("records");
  const [form, setForm] = useState<"create" | "rename">();
  const [name, setName] = useState("");
  const [initial, setInitial] = useState<string[]>([]);
  const [recordDraft, setRecordDraft] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState<UiCopy>("");
  const [listing, setListing] = useState(false);
  const [handoff, setHandoff] = useState(false);
  const lock = useRef(false);
  const draft = !!form || recordDraft;
  const readOnly =
    project.state === "archived" || branch?.status === "archived";
  const disabled = blocked || busy || listing;
  const files = useMemo(() => {
    const eligible = new Map(
      members
        .filter(
          (member) => !member.removed && member.fileStatus === "available",
        )
        .map((member) => [member.fileId, member.name]),
    );
    if (branch)
      for (const [id, file] of Object.entries(branch.files))
        if (file.available) eligible.set(id, file.name);
    return Array.from(eligible, ([id, name]) => ({ id, name }));
  }, [members, branch]);
  const choices =
    branch && !items.some((item) => item.id === branch.id)
      ? [branch, ...items]
      : items;

  useEffect(() => {
    onDirty(draft || busy || handoff);
  }, [draft, busy, handoff, onDirty]);
  useEffect(() => () => onDirty(false), [onDirty]);
  useEffect(() => {
    if (!compareRequest) return;
    setOpen(true);
    setMode("merge");
    trigger.current?.focus({ preventScroll: true });
    trigger.current?.scrollIntoView({ block: "start" });
  }, [compareRequest]);
  useEffect(() => {
    if (!open) return;
    let active = true;
    setListing(true);
    branches
      .list(project.id, board.id)
      .then(
        (value) => {
          if (active) {
            setItems(value.branches);
            setMore(value.more);
            setOffset(value.branches.length);
          }
        },
        (problem) => {
          if (active) setError(message(problem));
        },
      )
      .finally(() => {
        if (active) setListing(false);
      });
    return () => {
      active = false;
    };
  }, [open, project.id, board.id]);

  function run(work: () => Promise<void>) {
    if (lock.current || blocked) return;
    lock.current = true;
    setBusy(true);
    setError("");
    setNotice("");
    void work()
      .catch((problem) => setError(message(problem)))
      .finally(() => {
        lock.current = false;
        setBusy(false);
      });
  }
  function apply(next: Branch) {
    setItems((old) =>
      old.some((item) => item.id === next.id)
        ? old.map((item) => (item.id === next.id ? next : item))
        : [next, ...old],
    );
    onApply(next);
    setNotice(msg("方案已保存"));
  }
  function cancelForm() {
    setForm(undefined);
    setName("");
    setInitial([]);
  }
  function submit() {
    run(async () => {
      if (form === "rename" && branch)
        apply(await branches.update(branch, name.trim(), branch.status));
      if (form === "create") {
        const next = await branches.create(
          name.trim(),
          branch
            ? {
                kind: "fork",
                parentId: branch.id,
                expectedVersion: branch.version,
              }
            : {
                kind: "board",
                projectId: project.id,
                expectedProjectVersion: project.version,
                boardId: board.id,
                expectedBoardVersion: board.version,
                materials: initial,
              },
        );
        await onOpen(next);
        setItems((old) => [next, ...old]);
        setMode("records");
        setNotice(msg("方案已保存"));
      }
      cancelForm();
    });
  }
  return (
    <section className="scheme" aria-label={ui("方案分支")}>
      <button
        ref={trigger}
        className="button"
        type="button"
        aria-expanded={open}
        disabled={draft || busy || listing}
        onClick={() => setOpen(!open)}
      >
        <GitBranch size={15} />
        {branch && !open ? tf("方案分支 · {0}", branch.name) : ui("方案分支")}
      </button>
      {open && (
        <div className="scheme-body">
          <div className="scheme-row">
            <GlideSelect
              ariaLabel={ui("选择方案分支")}
              value={branch?.id || ""}
              disabled={disabled || draft}
              onChange={(id) =>
                run(async () => {
                  await onOpen(id ? await branches.get(id) : undefined);
                  if (branch) setMode("records");
                })
              }
              options={[
                { value: "", label: ui("主研究板") },
                ...choices.map((item) => ({
                  value: item.id,
                  label:
                    item.status === "archived"
                      ? tf("{0}（已归档）", item.name)
                      : item.name,
                })),
              ]}
            />
            {more && (
              <button
                className="button"
                disabled={disabled || draft}
                onClick={() =>
                  run(async () => {
                    const value = await branches.list(
                      project.id,
                      board.id,
                      offset,
                    );
                    setItems((old) => [
                      ...old,
                      ...value.branches.filter(
                        (entry) => !old.some((item) => item.id === entry.id),
                      ),
                    ]);
                    setMore(value.more);
                    setOffset(offset + value.branches.length);
                  })
                }
              >
                {ui("加载更多方案")}
              </button>
            )}
            <button
              className="button"
              disabled={disabled}
              onClick={() =>
                run(async () => {
                  const value = await branches.list(project.id, board.id);
                  setItems(value.branches);
                  setMore(value.more);
                  setOffset(value.branches.length);
                  if (branch) onApply(await branches.get(branch.id));
                })
              }
            >
              {ui("刷新方案")}
            </button>
            {!readOnly && (
              <button
                className="button"
                disabled={disabled || draft}
                onClick={() => {
                  setForm("create");
                  setName("");
                }}
              >
                {ui(branch ? "派生分支" : "新建分支")}
              </button>
            )}
            {branch && (
              <button
                className="button"
                disabled={disabled || draft}
                onClick={() => setHandoff(true)}
              >
                <Package size={15} />
                {ui("交接方案")}
              </button>
            )}
          </div>
          {mode === "merge" && !branch && (
            <p className="project-muted">{ui("先选择一个目标方案，再选择源方案进行比较。")}</p>
          )}
          {branch && (
            <div className="scheme-row scheme-summary">
              <strong>{branch.name}</strong>
              <span className="project-muted">
                {tf("分支版本 {0}", branch.version)}
                {branch.status === "archived" && ` · ${ui("已归档")}`}
              </span>
              {branch.parent && (
                <span className="project-muted">
                  {tf(
                    "派生自 {0} 的版本 {1}",
                    choices.find((item) => item.id === branch.parent?.id)
                      ?.name ?? ui("父分支"),
                    branch.parent.version,
                  )}
                </span>
              )}
              {!readOnly && (
                <button
                  className="button"
                  disabled={disabled || draft}
                  onClick={() => {
                    setForm("rename");
                    setName(branch.name);
                  }}
                >
                  {ui("重命名分支")}
                </button>
              )}
              {project.state !== "archived" && (
                <button
                  className="button"
                  disabled={disabled || draft}
                  onClick={() =>
                    run(async () =>
                      apply(
                        await branches.update(
                          branch,
                          branch.name,
                          branch.status === "active" ? "archived" : "active",
                        ),
                      ),
                    )
                  }
                >
                  {ui(branch.status === "active" ? "归档分支" : "恢复分支")}
                </button>
              )}
              {branch.undoOperationId && !readOnly && (
                <button
                  className="button"
                  disabled={disabled || draft}
                  onClick={() =>
                    run(async () => {
                      if (
                        await ask(
                          msg("撤回这次合并？"),
                          msg("目标分支将恢复到合并前的状态。"),
                          msg("撤回合并"),
                        )
                      ) {
                        apply(await branches.undo(branch));
                        setNotice(msg("已撤回合并"));
                      }
                    })
                  }
                >
                  {ui("撤回合并")}
                </button>
              )}
            </div>
          )}
          {error && (
            <p role="alert" className="board-error">
              {error}
            </p>
          )}
          {(busy || listing) && (
            <p role="status" className="project-muted">
              {ui("正在处理方案…")}
            </p>
          )}
          {notice && !busy && (
            <p role="status" className="project-notice">
              {ui(notice)}
            </p>
          )}
          {form && (
            <form
              className="scheme-form"
              onSubmit={(event) => {
                event.preventDefault();
                submit();
              }}
            >
              <label>
                {ui("分支名称")}
                <input
                  autoFocus
                  maxLength={120}
                  value={name}
                  onChange={(event) => setName(event.target.value)}
                  disabled={disabled}
                  required
                />
              </label>
              {form === "create" && !branch && !!members.length && (
                <details>
                  <summary>
                    {tf("初始资料（已选 {0} 项）", initial.length)}
                  </summary>
                  <div className="scheme-picks">
                    {members
                      .filter((member) => !member.removed)
                      .map((member) => (
                        <label className="scheme-check" key={member.fileId}>
                          <input
                            type="checkbox"
                            disabled={disabled}
                            checked={initial.includes(member.fileId)}
                            onChange={(event) =>
                              setInitial(
                                event.target.checked
                                  ? [...initial, member.fileId]
                                  : initial.filter(
                                      (id) => id !== member.fileId,
                                    ),
                              )
                            }
                          />
                          {member.name}
                        </label>
                      ))}
                  </div>
                </details>
              )}
              <div className="scheme-row">
                <button
                  className="button primary"
                  disabled={disabled || readOnly || !name.trim()}
                >
                  {ui(form === "create" ? "创建分支" : "保存名称")}
                </button>
                <button
                  type="button"
                  className="button"
                  disabled={busy}
                  onClick={cancelForm}
                >
                  {ui("取消")}
                </button>
              </div>
            </form>
          )}
          {branch && (
            <>
              <div
                className="scheme-row scheme-tabs"
                role="group"
                aria-label={ui("方案工作区")}
              >
                <button
                  className="button"
                  aria-pressed={mode === "records"}
                  disabled={disabled || draft}
                  onClick={() => setMode("records")}
                >
                  {ui("资料与取舍")}
                </button>
                <button
                  className="button"
                  aria-pressed={mode === "merge"}
                  disabled={disabled || draft}
                  onClick={() => setMode("merge")}
                >
                  {ui("比较与合并")}
                </button>
              </div>
              {mode === "records" ? (
                <BranchRecords
                  key={branch.id}
                  {...{ branch, members, refs, refLoad, readOnly, run, ask }}
                  disabled={disabled || !!form}
                  onDraft={setRecordDraft}
                  onApply={apply}
                />
              ) : (
                <BranchMerge
                  key={branch.id}
                  branch={branch}
                  items={choices}
                  readOnly={readOnly}
                  disabled={disabled || draft}
                  run={run}
                  onApply={(next) => {
                    apply(next);
                    setNotice(msg("已合并所选变化"));
                  }}
                />
              )}
            </>
          )}
        </div>
      )}
      {handoff &&
        branch &&
        createPortal(
          <TransferDialog
            mode="export"
            ids={[]}
            branchScope={{ id: branch.id, files }}
            tags={[]}
            onClose={() => setHandoff(false)}
            onImported={() => {}}
          />,
          document.body,
        )}
    </section>
  );
}
