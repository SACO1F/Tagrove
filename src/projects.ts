import { api } from "./api";

export type ProjectState = "active" | "archived";
export type MemberState =
  "reference" | "considering" | "adopted" | "rejected" | "sleeping";
export interface Project {
  id: string;
  name: string;
  goal: string;
  state: ProjectState;
  /** Aggregate version: every project or membership mutation advances it. */
  version: number;
  createdAt: number;
  updatedAt: number;
}
export interface ProjectMember {
  projectId: string;
  fileId: string;
  intent: string;
  state: MemberState;
  version: number;
  addedAt: number;
}
export interface ProjectMemberDetail extends ProjectMember {
  name: string;
  fileStatus: string;
  removed: boolean;
  fileVersion: number;
}
interface Page {
  offset?: number;
  limit?: number;
}
interface PageResult {
  total: number;
  offset: number;
  limit: number;
}
interface MemberGuard {
  projectId: string;
  fileId: string;
  expectedVersion: number;
  /** Use 0 for a new membership; use its current version for an update. */
  expectedMemberVersion: number;
}
export type ProjectImportSource =
  | { kind: "selection"; ids: string[] }
  | { kind: "collection" | "tag"; id: string };
export interface ProjectImportPreview {
  projectId: string;
  expectedVersion: number;
  source: ProjectImportSource;
  fingerprint: string;
  total: number;
  newCount: number;
  existingCount: number;
  files: { id: string; name: string; existing: ProjectMember | null }[];
}
export const projectApi = {
  previewImport: (input: { projectId: string; source: ProjectImportSource }) =>
    api<ProjectImportPreview>("projects.import.preview", input),
  commitImport: (input: {
    projectId: string;
    source: ProjectImportSource;
    expectedVersion: number;
    fingerprint: string;
  }) =>
    api<{ project: Project; added: number; skipped: number }>(
      "projects.import.commit",
      input,
    ),
  list: (query: Page & { state?: ProjectState } = {}) =>
    api<PageResult & { projects: Project[] }>("projects.list", query),
  get: (query: Page & { id: string }) =>
    api<PageResult & { project: Project; members: ProjectMemberDetail[] }>(
      "projects.get",
      query,
    ),
  create: (input: { name: string; goal?: string }) =>
    api<{ project: Project }>("projects.create", input),
  update: (input: {
    id: string;
    expectedVersion: number;
    name: string;
    goal: string;
    state: ProjectState;
  }) => api<{ project: Project }>("projects.update", input),
  putMember: (input: MemberGuard & { intent: string; state: MemberState }) =>
    api<{ project: Project; member: ProjectMember }>(
      "projects.members.put",
      input,
    ),
  removeMember: (input: MemberGuard) =>
    api<{ project: Project; member: null }>("projects.members.remove", input),
};
