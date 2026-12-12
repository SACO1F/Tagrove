import type { Node } from "@xyflow/react";

function bounds(node: Node) {
  const width = node.measured?.width ?? (node.type === "project" ? 140 : 190);
  const height = node.measured?.height ??
    (node.type === "project" ? 140 : Number(node.data.boxHeight ?? 200));
  return {
    x: node.position.x + width / 2,
    y: node.position.y + height / 2,
    halfWidth: width / 2,
    halfHeight: height / 2,
  };
}

// 外向方向是偏好；在左右各65度内寻找能容纳整个扇面的通道。
export function chooseExpansionDirections(nodes: Node[], moving: Set<string>): Node[] {
  const core = nodes.find(node => node.id === "project");
  if (!core) return nodes;
  const center = bounds(core);
  const resolved = new Map<string, Node>();
  const parents = new Set(nodes.filter(node => moving.has(node.id))
    .map(node => String(node.data.layoutParentId)));
  for (const parentId of parents) {
    const parent = nodes.find(node => node.id === parentId);
    if (!parent) continue;
    const origin = bounds(parent);
    const axis = Math.atan2(origin.y - center.y, origin.x - center.x);
    const files = nodes.filter(node => moving.has(node.id) && node.data.layoutParentId === parentId);
    const ids = new Set(files.map(node => node.id));
    const obstacles = nodes.filter(node => node.id !== parentId && !ids.has(node.id))
      .map(node => bounds(resolved.get(node.id) ?? node));
    const neighbors = nodes.filter(node => node.type === "category" && node.id !== parentId)
      .map(node => {
        const point = bounds(node);
        return Math.atan2(Math.sin(Math.atan2(point.y - origin.y, point.x - origin.x) - axis),
          Math.cos(Math.atan2(point.y - origin.y, point.x - origin.x) - axis));
      }).filter(angle => Math.abs(angle) <= Math.PI / 2).sort((a, b) => a - b);
    const gaps = neighbors.slice(1).map((angle, index) => ({
      left: neighbors[index], right: angle,
    })).filter(gap => gap.right - gap.left >= Math.PI / 9);
    let bestScore = Infinity, bestOffset = 0;
    // 固定候选顺序保证同一布局的展开方向可复现。
    for (let step = -13; step <= 13; step++) {
      const offset = step * Math.PI / 36;
      let score = offset * offset * 8;
      if (gaps.length) {
        const gap = gaps.find(gap => offset > gap.left && offset < gap.right);
        score += gap ? Math.abs(offset - (gap.left + gap.right) / 2) * 60 : 600;
      }
      for (const file of files) {
        const card = bounds(file);
        const radius = Math.hypot(card.x - origin.x, card.y - origin.y);
        const angle = axis + Number(file.data.layoutAngle ?? 0) + offset;
        for (let sample = 1; sample <= 12; sample++) {
          const progress = sample / 12;
          const x = origin.x + Math.cos(angle) * radius * progress;
          const y = origin.y + Math.sin(angle) * radius * progress;
          for (const obstacle of obstacles) {
            const dx = Math.abs(x - obstacle.x) - obstacle.halfWidth - card.halfWidth * progress * progress - 24;
            const dy = Math.abs(y - obstacle.y) - obstacle.halfHeight - card.halfHeight * progress * progress - 24;
            if (dx < 0 && dy < 0) score += Math.min(-dx, -dy) * (sample === 12 ? 4 : 1);
          }
        }
      }
      if (score < bestScore) {
        bestScore = score;
        bestOffset = offset;
      }
    }
    for (const file of files) {
      const card = bounds(file);
      const radius = Math.hypot(card.x - origin.x, card.y - origin.y);
      const angle = Number(file.data.layoutAngle ?? 0) + bestOffset;
      resolved.set(file.id, {
        ...file,
        position: {
          x: origin.x + Math.cos(axis + angle) * radius - card.halfWidth,
          y: origin.y + Math.sin(axis + angle) * radius - card.halfHeight,
        },
        data: { ...file.data, layoutAngle: angle },
      });
    }
  }
  return nodes.map(node => resolved.get(node.id) ?? node);
}
