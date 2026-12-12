import { useState, type FormEvent } from "react";
import { t as ui, tf } from "../i18n";
import type {
  Definition,
  MethodAction,
  MethodStep,
  Template,
} from "./methodApi";

export const actions: { value: MethodAction; label: string }[] = [
  { value: "reviewProjectMaterials", label: "查看项目资料" },
  { value: "openResearchBoard", label: "打开研究板" },
  { value: "compareBranches", label: "比较方案" },
];

type StepDraft = Omit<MethodStep, "requiredInputs"> & { inputs: string };

function newStep(): StepDraft {
  return {
    id: crypto.randomUUID(),
    title: "",
    instructions: "",
    inputs: "",
    checkpoint: null,
    example: null,
    expectedOutput: null,
    action: null,
  };
}

export function MethodTemplateEditor({
  template,
  disabled,
  onSave,
  onCancel,
}: {
  template?: Template;
  disabled: boolean;
  onSave: (definition: Definition) => void;
  onCancel: () => void;
}) {
  const [title, setTitle] = useState(template?.definition.title ?? "");
  const [steps, setSteps] = useState<StepDraft[]>(
    () =>
      template?.definition.steps.map(({ requiredInputs, ...step }) => ({
        ...step,
        inputs: requiredInputs.join("\n"),
      })) ?? [newStep()],
  );
  const inputs = (value: string) =>
    value
      .split(/\r?\n/)
      .map((line) => line.trim())
      .filter(Boolean);
  const name = (value: string) => value.replace(/[\r\n]+/g, " ").trim();
  const inputLimit = steps.some((step) => inputs(step.inputs).length > 8);
  const valid =
    !!title.trim() &&
    !inputLimit &&
    steps.every((step) => step.title.trim() && step.instructions.trim());

  function change(id: string, patch: Partial<StepDraft>) {
    setSteps((old) =>
      old.map((step) => (step.id === id ? { ...step, ...patch } : step)),
    );
  }
  function move(index: number, direction: number) {
    const next = [...steps];
    [next[index], next[index + direction]] = [
      next[index + direction],
      next[index],
    ];
    setSteps(next);
  }
  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (disabled || !valid) return;
    onSave({
      title: name(title),
      steps: steps.map(({ inputs: raw, ...step }) => ({
        ...step,
        title: name(step.title),
        instructions: step.instructions.trim(),
        requiredInputs: inputs(raw),
        checkpoint: step.checkpoint?.trim() || null,
        example: step.example?.trim() || null,
        expectedOutput: step.expectedOutput?.trim() || null,
      })),
    });
  }

  return (
    <form className="method-stack" onSubmit={submit}>
      <h4>
        {template
          ? tf("编辑模板版本 {0}", template.version)
          : ui("新建方法模板")}
      </h4>
      <label>
        {ui("模板名称")}
        <textarea
          className="method-name"
          rows={2}
          autoFocus
          required
          maxLength={120}
          value={title}
          disabled={disabled}
          onChange={(event) => setTitle(event.target.value)}
        />
      </label>
      {steps.map((step, index) => (
        <fieldset
          key={step.id}
          disabled={disabled}
          className="method-card method-stack"
        >
          <legend>{tf("步骤 {0}", index + 1)}</legend>
          <label>
            {ui("步骤名称")}
            <textarea
              className="method-name"
              rows={2}
              required
              maxLength={120}
              value={step.title}
              onChange={(event) =>
                change(step.id, { title: event.target.value })
              }
            />
          </label>
          <label>
            {ui("操作说明")}
            <textarea
              required
              rows={2}
              maxLength={4096}
              value={step.instructions}
              onChange={(event) =>
                change(step.id, { instructions: event.target.value })
              }
            />
          </label>
          <label>
            {ui("所需输入（每行一项）")}
            <textarea
              rows={2}
              maxLength={2048}
              value={step.inputs}
              onChange={(event) =>
                change(step.id, { inputs: event.target.value })
              }
            />
          </label>
          <label>
            {ui("人工检查点")}
            <textarea
              rows={2}
              maxLength={4096}
              value={step.checkpoint ?? ""}
              onChange={(event) =>
                change(step.id, { checkpoint: event.target.value })
              }
            />
          </label>
          <label>
            {ui("示例")}
            <textarea
              rows={2}
              maxLength={4096}
              value={step.example ?? ""}
              onChange={(event) =>
                change(step.id, { example: event.target.value })
              }
            />
          </label>
          <label>
            {ui("输出要求")}
            <textarea
              rows={2}
              maxLength={4096}
              value={step.expectedOutput ?? ""}
              onChange={(event) =>
                change(step.id, { expectedOutput: event.target.value })
              }
            />
          </label>
          <label>
            {ui("可选动作")}
            <select
              value={step.action ?? ""}
              onChange={(event) =>
                change(step.id, {
                  action: (event.target.value || null) as MethodAction | null,
                })
              }
            >
              <option value="">{ui("无动作")}</option>
              {actions.map(({ value, label }) => (
                <option key={value} value={value}>
                  {ui(label)}
                </option>
              ))}
            </select>
          </label>
          <div className="method-row">
            <button
              type="button"
              className="button"
              disabled={index === 0}
              onClick={() => move(index, -1)}
            >
              {ui("上移")}
            </button>
            <button
              type="button"
              className="button"
              disabled={index === steps.length - 1}
              onClick={() => move(index, 1)}
            >
              {ui("下移")}
            </button>
            <button
              type="button"
              className="button"
              disabled={steps.length === 1}
              onClick={() =>
                setSteps(steps.filter((item) => item.id !== step.id))
              }
            >
              {ui("移除步骤")}
            </button>
          </div>
        </fieldset>
      ))}
      {inputLimit && (
        <p role="alert" className="board-error">
          {ui("每个步骤最多填写 8 项所需输入。")}
        </p>
      )}
      <div className="method-row">
        <button
          type="button"
          className="button"
          disabled={disabled || steps.length >= 64}
          onClick={() => setSteps([...steps, newStep()])}
        >
          {ui("添加步骤")}
        </button>
        <button className="button primary" disabled={disabled || !valid}>
          {template ? ui("保存新版本") : ui("创建模板")}
        </button>
        <button
          type="button"
          className="button"
          disabled={disabled}
          onClick={onCancel}
        >
          {ui("取消")}
        </button>
      </div>
    </form>
  );
}
