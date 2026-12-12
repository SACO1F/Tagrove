import { useEffect, useId, useRef, useState } from "react";
import { ListChecks } from "lucide-react";
import { message } from "../api";
import { t as ui, tf, msg, type UiCopy } from "../i18n";
import type { Project } from "../projects";
import { MethodChecklist, StepDetails } from "./MethodChecklist";
import { MethodTemplateEditor } from "./MethodTemplateEditor";
import {
  methods,
  type MethodAction,
  type MethodRun,
  type RunSummary,
  type Template,
  type TemplateSummary,
} from "./methodApi";
import "./methods.css";

export function MethodsWorkspace({
  project,
  blocked,
  canNavigate,
  onNavigate,
  onDirty,
  ask,
}: {
  project: Project;
  blocked: boolean;
  canNavigate: boolean;
  onNavigate: (action: MethodAction) => void;
  onDirty: (dirty: boolean) => void;
  ask: (title: UiCopy, text: UiCopy, label?: UiCopy) => Promise<boolean>;
}) {
  const panelId = useId();
  const [open, setOpen] = useState(false);
  const [view, setView] = useState<"runs" | "templates">("runs");
  const [runs, setRuns] = useState<RunSummary[]>([]);
  const [templates, setTemplates] = useState<TemplateSummary[]>([]);
  const [moreRuns, setMoreRuns] = useState(false);
  const [moreTemplates, setMoreTemplates] = useState(false);
  const [run, setRun] = useState<MethodRun>();
  const [template, setTemplate] = useState<Template>();
  const [editor, setEditor] = useState<"new" | "revise">();
  const [steps, setSteps] = useState<string[]>([]);
  const [stepDirty, setStepDirty] = useState(false);
  const [working, setWorking] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState<UiCopy>("");
  const lock = useRef(false);
  const alive = useRef(false);
  const alert = useRef<HTMLParagraphElement>(null);
  const readOnly = project.state === "archived";
  const dirty = !!editor || steps.length > 0 || stepDirty;
  const disabled = blocked || working;
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);
  useEffect(() => {
    onDirty(dirty || working);
  }, [dirty, working, onDirty]);
  useEffect(() => () => onDirty(false), [onDirty]);
  useEffect(() => {
    if (error) alert.current?.focus();
  }, [error]);

  async function work(task: () => Promise<void>) {
    if (lock.current || blocked) return false;
    lock.current = true;
    setWorking(true);
    setError("");
    setNotice("");
    try {
      await task();
      return alive.current;
    } catch (problem) {
      if (alive.current) setError(message(problem));
      return false;
    } finally {
      lock.current = false;
      if (alive.current) setWorking(false);
    }
  }
  async function loadRuns(offset = 0) {
    const page = await methods.runs(project.id, offset);
    if (!alive.current) return;
    setRuns((old) =>
      offset
        ? [
            ...old,
            ...page.runs.filter(
              (row) => !old.some((item) => item.id === row.id),
            ),
          ]
        : page.runs,
    );
    setMoreRuns(page.more);
  }
  async function loadTemplates(offset = 0) {
    const page = await methods.templates(offset);
    if (!alive.current) return;
    setTemplates((old) =>
      offset
        ? [
            ...old,
            ...page.templates.filter(
              (row) => !old.some((item) => item.templateId === row.templateId),
            ),
          ]
        : page.templates,
    );
    setMoreTemplates(page.more);
  }
  async function loadRun(id: string) {
    const response = await methods.run(project.id, id);
    if (alive.current) setRun(response.run);
  }
  function chooseView(next: "runs" | "templates") {
    if (dirty || disabled) return;
    setView(next);
    setRun(undefined);
    setTemplate(undefined);
    void work(() => (next === "runs" ? loadRuns() : loadTemplates()));
  }

  return (
    <section className="method-workspace" aria-label={ui("项目方法")}>
      <button
        type="button"
        className="button"
        aria-expanded={open}
        aria-controls={open ? panelId : undefined}
        disabled={disabled || dirty}
        onClick={() => {
          setOpen(!open);
          if (!open) chooseView("runs");
        }}
      >
        <ListChecks size={15} />
        {ui("项目方法")}
      </button>
      {open && (
        <div
          id={panelId}
          className="method-panel method-stack"
          aria-busy={working}
        >
          <div className="method-row" role="group" aria-label={ui("方法视图")}>
            <button
              className="button"
              aria-pressed={view === "runs"}
              disabled={disabled || dirty}
              onClick={() => chooseView("runs")}
            >
              {ui("运行实例")}
            </button>
            <button
              className="button"
              aria-pressed={view === "templates"}
              disabled={disabled || dirty}
              onClick={() => chooseView("templates")}
            >
              {ui("方法模板")}
            </button>
          </div>
          {working && (
            <p role="status" className="project-muted">
              {ui("正在处理方法…")}
            </p>
          )}
          {error && (
            <p ref={alert} tabIndex={-1} role="alert" className="board-error">
              {error}
            </p>
          )}
          {notice && !working && (
            <p role="status" className="project-notice">
              {ui(notice)}
            </p>
          )}
          {view === "runs" && (
            <>
              {run ? (
                <>
                  <div className="method-row">
                    <button
                      className="button"
                      disabled={disabled || stepDirty}
                      onClick={() => {
                        setRun(undefined);
                        void work(() => loadRuns());
                      }}
                    >
                      {ui("返回实例列表")}
                    </button>
                    <button
                      className="button"
                      disabled={disabled || stepDirty}
                      onClick={() => void work(() => loadRun(run.id))}
                    >
                      {ui("重新读取实例")}
                    </button>
                  </div>
                  <MethodChecklist
                    key={run.id}
                    {...{
                      run,
                      readOnly,
                      disabled,
                      canNavigate,
                      onNavigate,
                      ask,
                    }}
                    onDirty={setStepDirty}
                    onRecord={(stepId, result) =>
                      work(async () => {
                        const response = await methods.record(
                          run,
                          stepId,
                          result,
                        );
                        if (!alive.current) return;
                        setRun(response.run);
                        setNotice(
                          result
                            ? msg("步骤结果已保存")
                            : msg("步骤已重新打开"),
                        );
                      })
                    }
                  />
                </>
              ) : (
                <>
                  <div className="method-row">
                    {!readOnly && (
                      <button
                        className="button primary"
                        disabled={disabled}
                        onClick={() => chooseView("templates")}
                      >
                        {ui("从模板启动")}
                      </button>
                    )}
                    <button
                      className="button"
                      disabled={disabled}
                      onClick={() => void work(() => loadRuns())}
                    >
                      {ui("刷新实例")}
                    </button>
                  </div>
                  {!working && !error && !runs.length && (
                    <p className="project-muted">
                      {ui("此项目还没有方法运行实例。")}
                    </p>
                  )}
                  <ul className="method-choices">
                    {runs.map((row) => (
                      <li key={row.id}>
                        <button
                          className="button method-choice"
                          disabled={disabled}
                          onClick={() => void work(() => loadRun(row.id))}
                        >
                          <strong>{row.title}</strong>
                          <span>
                            {tf("模板版本 {0}", row.templateVersion)} ·{" "}
                            {tf(
                              "已完成 {0} / {1} 步",
                              row.completedStepCount,
                              row.stepCount,
                            )}
                          </span>
                        </button>
                      </li>
                    ))}
                  </ul>
                  {moreRuns && (
                    <button
                      className="button method-start"
                      disabled={disabled}
                      onClick={() => void work(() => loadRuns(runs.length))}
                    >
                      {ui("加载更多实例")}
                    </button>
                  )}
                </>
              )}
            </>
          )}
          {view === "templates" &&
            (editor ? (
              <MethodTemplateEditor
                template={editor === "revise" ? template : undefined}
                disabled={disabled}
                onCancel={() => {
                  setEditor(undefined);
                  setError("");
                }}
                onSave={(definition) =>
                  void work(async () => {
                    const response = await methods.saveTemplate(
                      definition,
                      editor === "revise" ? template : undefined,
                    );
                    if (!alive.current) return;
                    setTemplate(response.template);
                    setEditor(undefined);
                    setNotice(msg("模板版本已保存"));
                  })
                }
              />
            ) : template ? (
              <>
                <div className="method-row">
                  <button
                    className="button"
                    disabled={disabled}
                    onClick={() => {
                      setTemplate(undefined);
                      setSteps([]);
                      void work(() => loadTemplates());
                    }}
                  >
                    {ui("返回模板列表")}
                  </button>
                  <button
                    className="button"
                    disabled={disabled || dirty}
                    onClick={() =>
                      void work(async () => {
                        const response = await methods.template(
                          template.templateId,
                        );
                        if (alive.current) setTemplate(response.template);
                      })
                    }
                  >
                    {ui("读取最新版本")}
                  </button>
                  <button
                    className="button"
                    disabled={disabled || dirty}
                    onClick={() => setEditor("revise")}
                  >
                    {ui("编辑模板")}
                  </button>
                </div>
                <header className="method-row">
                  <h4>{template.definition.title}</h4>
                  <span className="project-muted">
                    {tf("模板版本 {0}", template.version)}
                  </span>
                </header>
                {readOnly ? (
                  <p className="project-muted">
                    {ui("归档项目无法启动运行实例。")}
                  </p>
                ) : (
                  <p>{ui("选择此项目要执行的步骤。")}</p>
                )}
                <ol className="method-steps">
                  {template.definition.steps.map((step) => (
                    <li key={step.id} className="method-card method-stack">
                      {readOnly ? (
                        <strong>{step.title}</strong>
                      ) : (
                        <label className="method-check">
                          <input
                            type="checkbox"
                            disabled={disabled}
                            checked={steps.includes(step.id)}
                            onChange={(event) => {
                              setSteps((old) =>
                                event.target.checked
                                  ? [...old, step.id]
                                  : old.filter((id) => id !== step.id),
                              );
                            }}
                          />
                          <strong>{step.title}</strong>
                        </label>
                      )}
                      <StepDetails step={step} />
                    </li>
                  ))}
                </ol>
                {!readOnly && (
                  <div className="method-row">
                    <button
                      className="button primary"
                      disabled={disabled || !steps.length}
                      onClick={() =>
                        void work(async () => {
                          const response = await methods.start(
                            project.id,
                            template,
                            steps,
                          );
                          if (!alive.current) return;
                          setSteps([]);
                          setRun(response.run);
                          setView("runs");
                          setNotice(msg("运行实例已启动"));
                        })
                      }
                    >
                      {tf("启动所选 {0} 步", steps.length)}
                    </button>
                    {!!steps.length && (
                      <button
                        className="button"
                        disabled={disabled}
                        onClick={() => setSteps([])}
                      >
                        {ui("清除步骤选择")}
                      </button>
                    )}
                  </div>
                )}
              </>
            ) : (
              <>
                <div className="method-row">
                  <button
                    className="button primary"
                    disabled={disabled}
                    onClick={() => setEditor("new")}
                  >
                    {ui("新建方法模板")}
                  </button>
                  <button
                    className="button"
                    disabled={disabled}
                    onClick={() => void work(() => loadTemplates())}
                  >
                    {ui("刷新模板")}
                  </button>
                </div>
                {!working && !error && !templates.length && (
                  <p className="project-muted">
                    {ui("资料库还没有方法模板。")}
                  </p>
                )}
                <ul className="method-choices">
                  {templates.map((row) => (
                    <li key={row.templateId}>
                      <button
                        className="button method-choice"
                        disabled={disabled}
                        onClick={() =>
                          void work(async () => {
                            const response = await methods.template(
                              row.templateId,
                            );
                            if (alive.current) setTemplate(response.template);
                          })
                        }
                      >
                        <strong>{row.title}</strong>
                        <span>{tf("模板版本 {0}", row.version)}</span>
                      </button>
                    </li>
                  ))}
                </ul>
                {moreTemplates && (
                  <button
                    className="button method-start"
                    disabled={disabled}
                    onClick={() =>
                      void work(() => loadTemplates(templates.length))
                    }
                  >
                    {ui("加载更多模板")}
                  </button>
                )}
              </>
            ))}
        </div>
      )}
    </section>
  );
}
