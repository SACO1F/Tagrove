import type { Node } from "@xyflow/react";

export type VisualCard = Node<
  {
    title: string;
    body: string;
    kind: string;
    status?: string;
    group?: boolean;
  },
  "card"
>;

// Keep React Flow's unchanged nodes and card props stable during a single-card edit.
// This compares visible values rather than server versions or object identity.
export function reuseVisualCards(
  previous: VisualCard[],
  next: VisualCard[],
): VisualCard[] {
  const byId = new Map(previous.map((n) => [n.id, n]));
  const result = next.map((n) => {
    const old = byId.get(n.id);
    if (!old) return n;
    const data =
      old.data.title === n.data.title &&
      old.data.body === n.data.body &&
      old.data.kind === n.data.kind &&
      old.data.status === n.data.status &&
      old.data.group === n.data.group
        ? old.data
        : n.data;
    const position =
      old.position.x === n.position.x && old.position.y === n.position.y
        ? old.position
        : n.position;
    const style =
      old.style?.width === n.style?.width &&
      old.style?.height === n.style?.height
        ? old.style
        : n.style;
    if (
      data === old.data &&
      position === old.position &&
      style === old.style &&
      old.parentId === n.parentId &&
      old.selected === n.selected &&
      old.type === n.type &&
      old.zIndex === n.zIndex
    )
      return old;
    return { ...n, data, position, style };
  });
  return result.length === previous.length &&
    result.every((n, i) => n === previous[i])
    ? previous
    : result;
}
