import { api } from "../api";

export type MethodAction =
  "reviewProjectMaterials" | "openResearchBoard" | "compareBranches";

export interface MethodStep {
  id: string;
  title: string;
  instructions: string;
  requiredInputs: string[];
  checkpoint: string | null;
  example: string | null;
  expectedOutput: string | null;
  action: MethodAction | null;
}
export type Definition = { title: string; steps: MethodStep[] };
export type Template = {
  templateId: string;
  version: number;
  definition: Definition;
};
export type TemplateSummary = Pick<Template, "templateId" | "version"> & {
  title: string;
};
export type StepResult = {
  checkpointConfirmed: boolean;
  output: string | null;
  note: string | null;
};
export type MethodRun = {
  id: string;
  projectId: string;
  revision: number;
  template: Template;
  selectedSteps: string[];
  results: Record<string, StepResult>;
};
export type RunSummary = {
  id: string;
  templateId: string;
  templateVersion: number;
  title: string;
  revision: number;
  stepCount: number;
  completedStepCount: number;
  createdAt: number;
};
type RunResponse = { run: MethodRun; complete: boolean };

export const methods = {
  templates: (offset = 0) =>
    api<{ templates: TemplateSummary[]; more: boolean }>(
      "methods.templates.list",
      { offset },
    ),
  template: (templateId: string, version?: number) =>
    api<{ template: Template }>("methods.templates.get", {
      templateId,
      version,
    }),
  saveTemplate: (definition: Definition, existing?: Template) =>
    existing
      ? api<{ template: Template }>("methods.templates.revise", {
          definition,
          templateId: existing.templateId,
          expectedVersion: existing.version,
        })
      : api<{ template: Template }>("methods.templates.create", { definition }),
  runs: (projectId: string, offset = 0) =>
    api<{ runs: RunSummary[]; more: boolean }>("methods.runs.list", {
      projectId,
      offset,
    }),
  run: (projectId: string, runId: string) =>
    api<RunResponse>("methods.runs.get", { projectId, runId }),
  start: (projectId: string, template: Template, selectedSteps: string[]) =>
    api<RunResponse>("methods.runs.start", {
      projectId,
      templateId: template.templateId,
      version: template.version,
      selectedSteps,
    }),
  record: (run: MethodRun, stepId: string, result: StepResult | null) =>
    api<RunResponse>("methods.runs.setStepResult", {
      projectId: run.projectId,
      runId: run.id,
      expectedRevision: run.revision,
      stepId,
      change: result ? { kind: "complete", result } : { kind: "reopen" },
    }),
};
