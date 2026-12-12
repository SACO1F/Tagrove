export type Content =
  | { kind: "text"; text: string }
  | { kind: "reference"; referenceId: string }
  | { kind: "group"; title: string };
export type Card = {
  id: string;
  version: number;
  x: number;
  y: number;
  width: number;
  height: number;
  parentId: string | null;
  content: Content;
};
export type Link = {
  id: string;
  version: number;
  source: string;
  target: string;
  relation: "related" | "supports" | "contrasts";
  label: string;
};
export type Board = {
  id: string;
  projectId: string;
  title: string;
  version: number;
  nodes: Record<string, Card>;
  edges: Record<string, Link>;
};
export type Operation = {
  id: string;
  version: number;
  kind: "create" | "apply" | "undo";
  canUndo: boolean;
  createdAt: number;
};
function stable(value: unknown): string {
  return JSON.stringify(value, (_key, v: unknown) =>
    v && typeof v === "object" && !Array.isArray(v)
      ? Object.fromEntries(
          Object.entries(v).sort(([a], [b]) => a.localeCompare(b)),
        )
      : v,
  );
}
function same(a: unknown, b: unknown) {
  return stable(a) === stable(b);
}
function content(value: Card | Link) {
  const { version: _version, ...rest } = value;
  return rest;
}
export function changes(base: Board, draft: Board): object[] {
  if (base.id !== draft.id || base.projectId !== draft.projectId)
    throw Error("BOARD_SCOPE");
  const result: object[] = [];
  if (base.title !== draft.title)
    result.push({ op: "rename", title: draft.title });
  for (const id of Object.keys(base.edges))
    if (!draft.edges[id])
      result.push({
        op: "removeEdge",
        id,
        expectedVersion: base.edges[id].version,
      });
  for (const id of Object.keys(base.nodes))
    if (!draft.nodes[id])
      result.push({
        op: "removeNode",
        id,
        expectedVersion: base.nodes[id].version,
      });
  for (const [id, node] of Object.entries(draft.nodes))
    if (
      !base.nodes[id] ||
      (node !== base.nodes[id] && !same(content(node), content(base.nodes[id])))
    ) {
      const expectedVersion = base.nodes[id]?.version ?? 0;
      result.push({
        op: "putNode",
        expectedVersion,
        node: { ...node, version: expectedVersion + 1 },
      });
    }
  for (const [id, edge] of Object.entries(draft.edges))
    if (
      !base.edges[id] ||
      (edge !== base.edges[id] && !same(content(edge), content(base.edges[id])))
    ) {
      const expectedVersion = base.edges[id]?.version ?? 0;
      result.push({
        op: "putEdge",
        expectedVersion,
        edge: { ...edge, version: expectedVersion + 1 },
      });
    }
  return result;
}
// Rebase edits made while a save was in flight; acknowledged changes use server versions.
export function reconcile(saved: Board, sent: Board, live: Board): Board {
  if (
    saved.id !== sent.id ||
    sent.id !== live.id ||
    saved.projectId !== live.projectId
  )
    throw Error("BOARD_SCOPE");
  function merge<T extends { version: number }>(
    server: Record<string, T>,
    submitted: Record<string, T>,
    current: Record<string, T>,
  ): Record<string, T> {
    const result: Record<string, T> = {};
    for (const id of new Set([
      ...Object.keys(server),
      ...Object.keys(current),
    ])) {
      if (same(current[id], submitted[id])) {
        if (server[id]) result[id] = server[id];
      } else if (current[id])
        result[id] = {
          ...current[id],
          version: server[id]?.version ?? current[id].version,
        };
    }
    return result;
  }
  return {
    ...saved,
    title: live.title === sent.title ? saved.title : live.title,
    nodes: merge(saved.nodes, sent.nodes, live.nodes),
    edges: merge(saved.edges, sent.edges, live.edges),
  };
}
