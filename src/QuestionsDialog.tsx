import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { listen } from "@tauri-apps/api/event";
import { api, date, message } from "./api";
import { Modal } from "./components";
import { t as ui, tf } from "./i18n";
import type { Project } from "./projects";
import "./questions.css";

type Scope = { kind: "library" } | { kind: "project"; projectId: string };
type Definition = {
  text: string;
  scope: Scope;
  state: "active" | "paused";
  intervalMinutes: number;
};
type Question = { id: string; version: number; definition: Definition };
type Summary = {
  id: number;
  checkedAt: number;
  newCount: number;
  invalidatedCount: number;
};
type Finding = {
  digest: string;
  status: "current" | "invalidated";
  feedback: Feedback;
  currentSourceCount: number;
  source: { fileId: string; revision: string; name: string | null };
};
type Feedback = "unreviewed" | "accepted" | "rejected";
type Editor = {
  base?: Question;
  text: string;
  projectId: string;
  minutes: string;
};
const PAGE_SIZE = 50;

export function QuestionsDialog({
  project,
  projects,
  onClose,
  onRead,
}: {
  project?: Project;
  projects: Project[];
  onClose: () => void;
  onRead: (id: string) => void;
}) {
  const [questions, setQuestions] = useState<Question[]>([]);
  const [total, setTotal] = useState(0);
  const [offset, setOffset] = useState(0);
  const [selected, setSelected] = useState("");
  const [refresh, setRefresh] = useState(0);
  const [detailsRefresh, setDetailsRefresh] = useState(0);
  const [loading, setLoading] = useState(true);
  const [detail, setDetail] = useState<{
    question: Question;
    summaries: Summary[];
    findings: Finding[];
  }>();
  const [findingOffset, setFindingOffset] = useState(0);
  const [beforeSummary, setBeforeSummary] = useState<number>();
  const [editor, setEditor] = useState<Editor>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const lock = useRef(false);
  const focusedEditor = useRef<HTMLTextAreaElement>(null);

  useEffect(() => {
    let current = true;
    setLoading(true);
    void api<{ questions: Question[]; total: number }>("questions.list", {
      offset,
      limit: PAGE_SIZE,
    }).then(
      (result) => {
        if (!current) return;
        setQuestions(result.questions);
        setTotal(result.total);
        setSelected((id) =>
          result.questions.some((item) => item.id === id)
            ? id
            : (result.questions[0]?.id ?? ""),
        );
        setLoading(false);
      },
      (error) => {
        if (!current) return;
        setError(message(error));
        setLoading(false);
      },
    );
    return () => {
      current = false;
    };
  }, [offset, refresh]);

  useEffect(() => {
    if (!selected) return;
    let current = true;
    void Promise.all([
      api<{ question: Question }>("questions.get", { id: selected }),
      api<{ summaries: Summary[] }>("questions.summaries", {
        id: selected,
        beforeId: beforeSummary,
      }),
      api<{ version: number; findings: Finding[] }>("questions.findings", {
        id: selected,
        offset: findingOffset,
      }),
    ]).then(
      ([{ question }, { summaries }, { findings, version }]) => {
        if (current && question.version === version)
          setDetail({ question, summaries, findings });
        else if (current) setError(ui("问题已变化，请刷新。"));
      },
      (error) => {
        if (current) setError(message(error));
      },
    );
    return () => {
      current = false;
    };
  }, [selected, refresh, detailsRefresh, findingOffset, beforeSummary]);

  useEffect(() => {
    let current = true;
    const stop = listen("question-summaries-changed", () => {
      if (current) setDetailsRefresh((value) => value + 1);
    });
    return () => {
      current = false;
      void stop.then(
        (unlisten) => unlisten(),
        () => {},
      );
    };
  }, []);

  function projectName(id: string) {
    return (
      projects.find((item) => item.id === id)?.name ??
      (project?.id === id ? project.name : ui("其他项目"))
    );
  }

  function select(id: string) {
    setSelected(id);
    setFindingOffset(0);
    setBeforeSummary(undefined);
    setError("");
  }

  function begin(question?: Question) {
    const definition = question?.definition;
    setError("");
    setEditor({
      base: question,
      text: definition?.text ?? "",
      projectId:
        definition?.scope.kind === "project" ? definition.scope.projectId : "",
      minutes: String(definition?.intervalMinutes ?? 1440),
    });
  }

  const editing = !!editor;
  useEffect(() => {
    if (editing) focusedEditor.current?.focus();
  }, [editing]);

  async function perform(operation: () => Promise<void>) {
    if (lock.current) return;
    lock.current = true;
    setBusy(true);
    setError("");
    try {
      await operation();
    } catch (error) {
      setError(message(error));
    } finally {
      lock.current = false;
      setBusy(false);
    }
  }

  async function storeQuestion(definition: Definition, base?: Question) {
    const result = await (base
      ? api<{ question: Question }>("questions.update", {
          id: base.id,
          expectedVersion: base.version,
          definition,
        })
      : api<{ question: Question }>("questions.create", definition));
    if (!base) setOffset(0);
    select(result.question.id);
    setDetail(undefined);
    setEditor(undefined);
    setRefresh((value) => value + 1);
  }

  async function reviewFinding(question: Question, finding: Finding, feedback: Feedback) {
    const result = await api<{ feedback: Feedback }>("questions.review", {
      id: question.id,
      digest: finding.digest,
      expectedVersion: question.version,
      expectedFeedback: finding.feedback,
      feedback,
    });
    setDetail((value) =>
      value?.question.id === question.id && value.question.version === question.version
        ? {
            ...value,
            findings: value.findings.map((item) =>
              item.digest === finding.digest ? { ...item, feedback: result.feedback } : item,
            ),
          }
        : value,
    );
    setDetailsRefresh((value) => value + 1);
  }

  const activeDetail = detail?.question.id === selected ? detail : undefined;
  const question = activeDetail?.question;
  const minutes = Number(editor?.minutes);
  const textLength = Array.from(editor?.text.trim() ?? "").length;
  const valid =
    textLength > 0 &&
    textLength <= 256 &&
    Number.isInteger(minutes) &&
    minutes >= 15 &&
    minutes <= 10080;
  const scopeOptions = Array.from(
    new Set(
      [
        project?.id,
        editor?.base?.definition.scope.kind === "project"
          ? editor.base.definition.scope.projectId
          : undefined,
      ].filter((id): id is string => !!id),
    ),
  );

  return createPortal(
    <Modal
      title={ui("长期问题")}
      wide
      onClose={onClose}
      dismissDisabled={busy || editing}
    >
      <div
        className="modal-content questions-content"
        aria-busy={busy || loading}
      >
        <></>
        <div className="questions-layout">
          <nav className="questions-list" aria-label={ui("长期问题列表")}>
            <div className="questions-actions">
              <button
                className="button primary"
                disabled={busy || editing}
                onClick={() => begin()}
              >
                {ui("新建问题")}
              </button>
              <button
                className="button"
                disabled={busy || editing || loading}
                onClick={() => {
                  setError("");
                  setRefresh((value) => value + 1);
                }}
              >
                {ui("刷新")}
              </button>
            </div>
            {loading && <p role="status">{ui("正在读取长期问题…")}</p>}
            {!loading && questions.length === 0 && (
              <></>
            )}
            {questions.map((item) => (
              <button
                key={item.id}
                className="button question-option"
                aria-current={item.id === selected ? "true" : undefined}
                disabled={busy || editing || loading}
                onClick={() => select(item.id)}
              >
                <strong>{item.definition.text}</strong>
                <span>
                  {item.definition.state === "active"
                    ? ui("检查已启用")
                    : ui("检查已暂停")}
                </span>
              </button>
            ))}
            {total > PAGE_SIZE && (
              <div className="questions-actions">
                <button
                  className="button"
                  disabled={!offset || loading || editing || busy}
                  onClick={() => {
                    select("");
                    setOffset(offset - PAGE_SIZE);
                  }}
                >
                  {ui("上一页")}
                </button>
                <button
                  className="button"
                  disabled={
                    offset + PAGE_SIZE >= total || loading || editing || busy
                  }
                  onClick={() => {
                    select("");
                    setOffset(offset + PAGE_SIZE);
                  }}
                >
                  {ui("下一页")}
                </button>
              </div>
            )}
          </nav>

          <div className="question-detail">
            {editor ? (
              <form
                className="question-editor"
                onSubmit={(event) => {
                  event.preventDefault();
                  if (!valid) return;
                  void perform(() =>
                    storeQuestion(
                      {
                        text: editor.text,
                        scope: editor.projectId
                          ? { kind: "project", projectId: editor.projectId }
                          : { kind: "library" },
                        state: editor.base?.definition.state ?? "paused",
                        intervalMinutes: minutes,
                      },
                      editor.base,
                    ),
                  );
                }}
              >
                <h3>{editor.base ? ui("编辑问题") : ui("新建问题")}</h3>
                <label>
                  {ui("问题内容")}
                  <textarea
                    ref={focusedEditor}
                    rows={3}
                    maxLength={512}
                    value={editor.text}
                    disabled={busy}
                    onChange={(event) =>
                      setEditor({ ...editor, text: event.target.value })
                    }
                  />
                </label>
                <></>
                <label>
                  {ui("检查范围")}
                  <select
                    value={editor.projectId}
                    disabled={busy}
                    onChange={(event) =>
                      setEditor({ ...editor, projectId: event.target.value })
                    }
                  >
                    <option value="">{ui("全库")}</option>
                    {scopeOptions.map((id) => (
                      <option key={id} value={id}>
                        {tf("项目 · {0}", projectName(id))}
                      </option>
                    ))}
                  </select>
                </label>
                <label>
                  {ui("检查间隔（分钟）")}
                  <input
                    type="number"
                    min={15}
                    max={10080}
                    step={1}
                    required
                    value={editor.minutes}
                    disabled={busy}
                    onChange={(event) =>
                      setEditor({ ...editor, minutes: event.target.value })
                    }
                  />
                </label>
                <p className="questions-description">
                  {editor.base
                    ? ui("改写问题或更换范围后，将重新积累线索。")
                    : ui("新问题默认暂停，保存后可启用检查。")}
                </p>
                <div className="questions-actions">
                  <button className="button primary" disabled={!valid || busy}>
                    {ui("保存问题")}
                  </button>
                  <button
                    className="button"
                    type="button"
                    disabled={busy}
                    onClick={() => {
                      setEditor(undefined);
                      setError("");
                    }}
                  >
                    {ui("取消")}
                  </button>
                </div>
              </form>
            ) : question && activeDetail ? (
              <>
                <h3>{question.definition.text}</h3>
                <p className="questions-description">
                  {question.definition.scope.kind === "library"
                    ? ui("全库")
                    : tf(
                        "项目 · {0}",
                        projectName(question.definition.scope.projectId),
                      )}
                  {" · "}
                  {tf("每 {0} 分钟检查", question.definition.intervalMinutes)}
                  {" · "}
                  {question.definition.state === "active"
                    ? ui("检查已启用")
                    : ui("检查已暂停")}
                </p>
                <div className="questions-actions">
                  <button
                    className="button primary"
                    disabled={busy}
                    onClick={() =>
                      void perform(() =>
                        storeQuestion(
                          {
                            ...question.definition,
                            state:
                              question.definition.state === "active"
                                ? "paused"
                                : "active",
                          },
                          question,
                        ),
                      )
                    }
                  >
                    {question.definition.state === "active"
                      ? ui("暂停检查")
                      : ui("启用检查")}
                  </button>
                  <button
                    className="button"
                    disabled={busy}
                    onClick={() => begin(question)}
                  >
                    {ui("编辑问题")}
                  </button>
                </div>
                <section className="question-results">
                  <h4>{ui("变化摘要")}</h4>
                  {activeDetail.summaries.length === 0 ? (
                    <></>
                  ) : (
                    <ul>
                      {activeDetail.summaries.map((summary) => (
                        <li key={summary.id}>
                          <time
                            dateTime={new Date(summary.checkedAt).toISOString()}
                          >
                            {date(summary.checkedAt)}
                          </time>
                          <span>
                            {tf(
                              "新增 {0} 条，失效 {1} 条",
                              summary.newCount,
                              summary.invalidatedCount,
                            )}
                          </span>
                        </li>
                      ))}
                    </ul>
                  )}
                  <div className="questions-actions">
                    {beforeSummary && (
                      <button
                        className="button"
                        onClick={() => setBeforeSummary(undefined)}
                      >
                        {ui("最新摘要")}
                      </button>
                    )}
                    {activeDetail.summaries.length === PAGE_SIZE && (
                      <button
                        className="button"
                        onClick={() =>
                          setBeforeSummary(activeDetail.summaries.at(-1)?.id)
                        }
                      >
                        {ui("更早摘要")}
                      </button>
                    )}
                  </div>
                </section>
                <section className="question-results">
                  <h4>{ui("线索")}</h4>
                  {activeDetail.findings.length === 0 ? (
                    <></>
                  ) : (
                    <ul>
                      {activeDetail.findings.map((finding) => (
                        <li key={finding.digest}>
                          <div>
                            <strong>
                              {finding.source.name ?? ui("历史来源")}
                            </strong>
                            <span>
                              {finding.status === "current"
                                ? tf(
                                    "{0} 个当前来源",
                                    finding.currentSourceCount,
                                  )
                                : ui("旧线索已失效")}
                            </span>
                            <span>
                              {finding.feedback === "accepted"
                                ? ui("已认可")
                                : finding.feedback === "rejected"
                                  ? ui("已拒绝")
                                  : ui("未判断")}
                            </span>
                          </div>
                          {finding.status === "current" && (
                            <button
                              className="button"
                              disabled={busy}
                              onClick={() =>
                                void perform(async () => {
                                  const result = await api<{ fileId: string }>(
                                    "questions.source",
                                    {
                                      id: question.id,
                                      digest: finding.digest,
                                      fileId: finding.source.fileId,
                                      revision: finding.source.revision,
                                    },
                                  );
                                  onClose();
                                  onRead(result.fileId);
                                })
                              }
                            >
                              {ui("打开原资料")}
                            </button>
                          )}
                          <div
                            className="questions-actions question-review-actions"
                            role="group"
                            aria-label={tf("判断线索：{0}", finding.source.name ?? ui("历史来源"))}
                          >
                            <button
                              className="button"
                              aria-pressed={finding.feedback === "accepted"}
                              disabled={busy}
                              onClick={() => void perform(() => reviewFinding(question, finding, "accepted"))}
                            >
                              {ui("认可线索")}
                            </button>
                            <button
                              className="button"
                              aria-pressed={finding.feedback === "rejected"}
                              disabled={busy}
                              onClick={() => void perform(() => reviewFinding(question, finding, "rejected"))}
                            >
                              {ui("拒绝线索")}
                            </button>
                            <button
                              className="button"
                              disabled={busy || finding.feedback === "unreviewed"}
                              onClick={() => void perform(() => reviewFinding(question, finding, "unreviewed"))}
                            >
                              {ui("清除判断")}
                            </button>
                          </div>
                        </li>
                      ))}
                    </ul>
                  )}
                  <div className="questions-actions">
                    {findingOffset > 0 && (
                      <button
                        className="button"
                        onClick={() =>
                          setFindingOffset((offset) => offset - PAGE_SIZE)
                        }
                      >
                        {ui("上一页")}
                      </button>
                    )}
                    {activeDetail.findings.length === PAGE_SIZE && (
                      <button
                        className="button"
                        onClick={() =>
                          setFindingOffset((offset) => offset + PAGE_SIZE)
                        }
                      >
                        {ui("下一页")}
                      </button>
                    )}
                  </div>
                </section>
              </>
            ) : selected && !error ? (
              <p role="status">{ui("正在读取长期问题…")}</p>
            ) : null}
            {error && (
              <p role="alert" className="questions-error">
                {error}
              </p>
            )}
          </div>
        </div>
      </div>
    </Modal>,
    document.body,
  );
}
