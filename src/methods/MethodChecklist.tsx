import { useEffect, useState } from "react";
import { t as ui, tf, msg, type UiCopy } from "../i18n";
import { actions } from "./MethodTemplateEditor";
import type {
  MethodAction,
  MethodRun,
  MethodStep,
  StepResult,
} from "./methodApi";

export function StepDetails({ step }: { step: MethodStep }) {
  return (
    <div className="method-stack">
      <p>{step.instructions}</p>
      <dl className="method-details">
        {!!step.requiredInputs.length && (
          <>
            <dt>{ui("所需输入")}</dt>
            <dd>
              <ul>
                {step.requiredInputs.map((input) => (
                  <li key={input}>{input}</li>
                ))}
              </ul>
            </dd>
          </>
        )}
        {step.checkpoint && (
          <>
            <dt>{ui("人工检查点")}</dt>
            <dd>{step.checkpoint}</dd>
          </>
        )}
        {step.example && (
          <>
            <dt>{ui("示例")}</dt>
            <dd>{step.example}</dd>
          </>
        )}
        {step.expectedOutput && (
          <>
            <dt>{ui("输出要求")}</dt>
            <dd>{step.expectedOutput}</dd>
          </>
        )}
      </dl>
    </div>
  );
}

export function MethodChecklist({
  run,
  readOnly,
  disabled,
  canNavigate,
  onNavigate,
  onRecord,
  onDirty,
  ask,
}: {
  run: MethodRun;
  readOnly: boolean;
  disabled: boolean;
  canNavigate: boolean;
  onNavigate: (action: MethodAction) => void;
  onRecord: (stepId: string, result: StepResult | null) => Promise<boolean>;
  onDirty: (dirty: boolean) => void;
  ask: (title: UiCopy, text: UiCopy, label?: UiCopy) => Promise<boolean>;
}) {
  const [editing, setEditing] = useState<{
    stepId: string;
    result: StepResult;
  }>();
  useEffect(() => {
    onDirty(!!editing);
  }, [editing, onDirty]);
  useEffect(() => () => onDirty(false), [onDirty]);
  const resultFor = (id: string) =>
    Object.prototype.hasOwnProperty.call(run.results, id)
      ? run.results[id]
      : undefined;

  return (
    <div className="method-stack">
      <header className="method-row">
        <h4>{run.template.definition.title}</h4>
        <span className="project-muted">
          {tf("模板版本 {0}", run.template.version)}
        </span>
        <span className="project-muted">
          {tf(
            "已完成 {0} / {1} 步",
            Object.keys(run.results).length,
            run.selectedSteps.length,
          )}
        </span>
      </header>
      {readOnly && (
        <p className="project-muted">{ui("归档项目的运行实例为只读。")}</p>
      )}
      <ol className="method-steps">
        {run.template.definition.steps
          .filter((step) => run.selectedSteps.includes(step.id))
          .map((step) => {
            const result = resultFor(step.id);
            const action = actions.find((item) => item.value === step.action);
            const draft =
              editing?.stepId === step.id ? editing.result : undefined;
            return (
              <li key={step.id} className="method-card method-stack">
                <div className="method-row">
                  <h5>{step.title}</h5>
                  <span className="project-muted">
                    {result ? ui("已完成") : ui("待完成")}
                  </span>
                </div>
                <StepDetails step={step} />
                {action && (
                  <button
                    className="button method-start"
                    type="button"
                    disabled={disabled || !canNavigate}
                    onClick={() => onNavigate(action.value)}
                  >
                    {ui(action.label)}
                  </button>
                )}
                {result && (
                  <dl className="method-details">
                    {step.checkpoint && result.checkpointConfirmed && (
                      <dt>{ui("人工检查点已确认")}</dt>
                    )}
                    {result.output && (
                      <>
                        <dt>{ui("步骤输出")}</dt>
                        <dd>{result.output}</dd>
                      </>
                    )}
                    {result.note && (
                      <>
                        <dt>{ui("备注")}</dt>
                        <dd>{result.note}</dd>
                      </>
                    )}
                  </dl>
                )}
                {!readOnly &&
                  (draft ? (
                    <form
                      className="method-stack"
                      onSubmit={async (event) => {
                        event.preventDefault();
                        if (
                          await onRecord(step.id, {
                            ...draft,
                            output: draft.output?.trim() || null,
                            note: draft.note?.trim() || null,
                          })
                        )
                          setEditing(undefined);
                      }}
                    >
                      {step.checkpoint && (
                        <label className="method-check">
                          <input
                            type="checkbox"
                            required
                            disabled={disabled}
                            checked={draft.checkpointConfirmed}
                            onChange={(event) =>
                              setEditing({
                                stepId: step.id,
                                result: {
                                  ...draft,
                                  checkpointConfirmed: event.target.checked,
                                },
                              })
                            }
                          />
                          {ui("我已确认人工检查点")}
                        </label>
                      )}
                      <label>
                        {ui("步骤输出")}
                        <textarea
                          value={draft.output ?? ""}
                          required={!!step.expectedOutput}
                          rows={3}
                          maxLength={4096}
                          disabled={disabled}
                          onChange={(event) =>
                            setEditing({
                              stepId: step.id,
                              result: { ...draft, output: event.target.value },
                            })
                          }
                        />
                      </label>
                      <label>
                        {ui("备注")}
                        <textarea
                          value={draft.note ?? ""}
                          rows={2}
                          maxLength={4096}
                          disabled={disabled}
                          onChange={(event) =>
                            setEditing({
                              stepId: step.id,
                              result: { ...draft, note: event.target.value },
                            })
                          }
                        />
                      </label>
                      <div className="method-row">
                        <button
                          className="button primary"
                          disabled={
                            disabled ||
                            (!!step.checkpoint && !draft.checkpointConfirmed) ||
                            (!!step.expectedOutput && !draft.output?.trim())
                          }
                        >
                          {ui("保存步骤结果")}
                        </button>
                        <button
                          className="button"
                          type="button"
                          disabled={disabled}
                          onClick={() => setEditing(undefined)}
                        >
                          {ui("取消")}
                        </button>
                      </div>
                    </form>
                  ) : (
                    <div className="method-row">
                      <button
                        className="button"
                        disabled={disabled || !!editing}
                        onClick={() =>
                          setEditing({
                            stepId: step.id,
                            result: result ?? {
                              checkpointConfirmed: false,
                              output: null,
                              note: null,
                            },
                          })
                        }
                      >
                        {result ? ui("编辑步骤结果") : ui("记录步骤结果")}
                      </button>
                      {result && (
                        <button
                          className="button"
                          disabled={disabled || !!editing}
                          onClick={async () => {
                            if (
                              await ask(
                                msg("重新打开这个步骤？"),
                                msg(
                                  "重新打开会清除这个步骤当前保存的输出、备注和确认。",
                                ),
                                msg("重新打开步骤"),
                              )
                            ) {
                              await onRecord(step.id, null);
                            }
                          }}
                        >
                          {ui("重新打开步骤")}
                        </button>
                      )}
                    </div>
                  ))}
              </li>
            );
          })}
      </ol>
    </div>
  );
}
