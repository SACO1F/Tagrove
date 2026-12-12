import { api } from "../api";
import type { Board } from "./model";

export type BranchStatus = "active" | "archived";
export type BranchSummary = {
  id: string;
  name: string;
  status: BranchStatus;
  version: number;
};
export type Material = { intent: string; judgment: "reference" | "adopted" };
export type EvidenceLink = { kind: "material" | "reference"; id: string };
export type Decision = {
  version: number;
  explanation: string;
  reason: string;
  links: EvidenceLink[];
};
export type DecisionChange =
  | ({ op: "create" } & Omit<Decision, "version">)
  | ({ op: "update"; id: string; expectedVersion: number } & Omit<
      Decision,
      "version"
    >)
  | { op: "remove"; id: string; expectedVersion: number };
export type BranchState = {
  board: Board;
  records: {
    materials: Record<string, Material>;
    references: Record<string, { version: number; summary: string }>;
    decisions: Record<string, Decision>;
  };
};
export type Branch = BranchSummary & {
  state: BranchState;
  parent: { id: string; version: number } | null;
  undoOperationId: string | null;
  files: Record<string, { name: string; available: boolean }>;
};
type Origin =
  | {
      kind: "board";
      projectId: string;
      expectedProjectVersion: number;
      boardId: string;
      expectedBoardVersion: number;
      materials: string[];
    }
  | { kind: "fork"; parentId: string; expectedVersion: number };
type BranchEdit = {
  board?: { boardId: string; expectedVersion: number; changes: unknown[] };
  materials?: Record<string, Material>;
  references?: string[];
  decision?: DecisionChange;
};
export type BranchObject =
  | { kind: "boardTitle" }
  | {
      kind: "material" | "node" | "edge" | "reference" | "decision";
      id: string;
    };
type Delta = { kind: "added" | "removed" | "modified" };
export type Difference = {
  object: BranchObject;
  source: Delta | null;
  target: Delta | null;
  sameResult: boolean;
  conflicts: string[];
};
export type Comparison = {
  basis: BranchState;
  source: BranchState;
  target: BranchState;
  sourceVersion: number;
  targetVersion: number;
  differences: Difference[];
};
export type MergeSelection = { takeSource: BranchObject[]; ungroup: string[] };
type Confirmation = {
  sourceVersion: number;
  targetVersion: number;
  fingerprint: string;
};
export type MergePreview = {
  objects: BranchObject[];
  after: BranchState | null;
  missing: { object: BranchObject; required: BranchObject }[];
  confirmation: Confirmation | null;
};

async function mutation(action: string, input: unknown) {
  return (await api<{ branch: Branch }>(action, input)).branch;
}

export const branches = {
  list: (projectId: string, boardId: string, offset = 0) =>
    api<{ branches: BranchSummary[]; more: boolean }>("branches.list", {
      projectId,
      boardId,
      offset,
    }),
  get: (branchId: string) => mutation("branches.get", { branchId }),
  create: (name: string, from: Origin) =>
    mutation("branches.create", { name, from }),
  update: (branch: Branch, name: string, status: BranchStatus) =>
    mutation("branches.update", {
      branchId: branch.id,
      expectedVersion: branch.version,
      name,
      status,
    }),
  edit: (branch: Branch, edit: BranchEdit) =>
    mutation("branches.edit", {
      branchId: branch.id,
      expectedVersion: branch.version,
      ...edit,
    }),
  compare: (sourceId: string, targetId: string) =>
    api<Comparison>("branches.compare", { sourceId, targetId }),
  preview: (sourceId: string, targetId: string, selection: MergeSelection) =>
    api<MergePreview>("branches.merge.preview", {
      sourceId,
      targetId,
      selection,
    }),
  merge: (
    sourceId: string,
    targetId: string,
    selection: MergeSelection,
    confirmation: Confirmation,
  ) =>
    mutation("branches.merge.commit", {
      sourceId,
      targetId,
      selection,
      confirmation,
    }),
  undo: (branch: Branch) =>
    mutation("branches.merge.undo", {
      branchId: branch.id,
      expectedVersion: branch.version,
      operationId: branch.undoOperationId,
    }),
};
