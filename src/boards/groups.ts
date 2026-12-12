import type { Board, Card } from "./model";

export function absolutePosition(
  board: Board,
  id: string,
): { x: number; y: number } {
  let node = board.nodes[id],
    x = 0,
    y = 0;
  const seen = new Set<string>();
  while (node) {
    if (seen.has(node.id)) throw Error("BOARD_GROUP_CYCLE");
    seen.add(node.id);
    x += node.x;
    y += node.y;
    if (!node.parentId) return { x, y };
    node = board.nodes[node.parentId];
    if (!node || node.content.kind !== "group")
      throw Error("BOARD_GROUP_MISSING");
  }
  throw Error("BOARD_NODE_MISSING");
}

export function groupTargets(board: Board, id: string) {
  return Object.values(board.nodes).filter((n) => {
    if (n.content.kind !== "group" || n.id === id) return false;
    let current: Card | undefined = n;
    const seen = new Set<string>();
    while (current) {
      if (current.id === id || seen.has(current.id)) return false;
      seen.add(current.id);
      current = current.parentId ? board.nodes[current.parentId] : undefined;
    }
    return true;
  });
}

export function reparentCard(
  board: Board,
  id: string,
  parentId: string | null,
): Board {
  const card = board.nodes[id];
  if (!card) throw Error("BOARD_NODE_MISSING");
  if (parentId === card.parentId) return board;
  if (parentId && !groupTargets(board, id).some((n) => n.id === parentId))
    throw Error("BOARD_GROUP_CYCLE");
  const world = absolutePosition(board, id),
    parent = parentId ? absolutePosition(board, parentId) : { x: 0, y: 0 };
  const nodes = {
    ...board.nodes,
    [id]: { ...card, parentId, x: world.x - parent.x, y: world.y - parent.y },
  };
  if (parentId) {
    const group = nodes[parentId],
      children = Object.values(nodes).filter((n) => n.parentId === parentId);
    const left = Math.min(0, ...children.map((n) => n.x - 24)),
      top = Math.min(0, ...children.map((n) => n.y - 56));
    const right = Math.max(
      group.width,
      ...children.map((n) => n.x + n.width + 24),
    );
    const bottom = Math.max(
      group.height,
      ...children.map((n) => n.y + n.height + 24),
    );
    nodes[parentId] = {
      ...group,
      x: group.x + left,
      y: group.y + top,
      width: right - left,
      height: bottom - top,
    };
    for (const child of children)
      nodes[child.id] = { ...child, x: child.x - left, y: child.y - top };
  }
  return { ...board, nodes };
}

export function dissolveGroup(board: Board, id: string): Board {
  const group = board.nodes[id];
  if (!group || group.content.kind !== "group")
    throw Error("BOARD_GROUP_MISSING");
  const nodes = { ...board.nodes },
    edges = { ...board.edges };
  for (const child of Object.values(nodes))
    if (child.parentId === id)
      nodes[child.id] = {
        ...child,
        parentId: group.parentId,
        x: child.x + group.x,
        y: child.y + group.y,
      };
  delete nodes[id];
  for (const edge of Object.values(edges))
    if (edge.source === id || edge.target === id) delete edges[edge.id];
  return { ...board, nodes, edges };
}

// React Flow requires every parent to precede its children, including loaded boards.
export function orderedCards(board: Board) {
  const result: Card[] = [],
    done = new Set<string>(),
    visiting = new Set<string>();
  function visit(n: Card) {
    if (done.has(n.id)) return;
    if (visiting.has(n.id)) throw Error("BOARD_GROUP_CYCLE");
    visiting.add(n.id);
    if (n.parentId) {
      const p = board.nodes[n.parentId];
      if (!p || p.content.kind !== "group") throw Error("BOARD_GROUP_MISSING");
      visit(p);
    }
    visiting.delete(n.id);
    done.add(n.id);
    result.push(n);
  }
  Object.values(board.nodes).forEach(visit);
  return result;
}
