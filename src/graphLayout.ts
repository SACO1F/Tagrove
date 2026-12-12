import type { LocalFile } from "./api";

export const graphFanAngle = (65 * Math.PI) / 180;
export function hasConfirmedGraphTags(file: LocalFile | undefined) {
  return (
    !!file?.tags?.length &&
    file.tags.every((tag) => tag.source !== "ai" || tag.ai?.confirmed === true)
  );
}

// 卡片包围圆间距不受展开方向影响。
export function fanSlot(index: number, total: number, diameter = 320) {
  const inner = total >= 6,
    ring = inner && index >= 2 ? 1 : 0;
  const count = inner ? (ring ? total - 2 : 2) : total,
    slot = ring ? index - 2 : index;
  // 内环落在外环相邻角槽之间，而非与外环共用射线。
  const outerCount = Math.max(4, total - 2);
  const outerSpan = Math.min(graphFanAngle, (outerCount - 1) * 0.32);
  const gap = (2 * outerSpan) / (outerCount - 1),
    phase = outerCount % 2 ? 0.5 : 0;
  const innerSpan = Math.max(
    gap * (phase || 1),
    (Math.round(0.45 / gap - phase) + phase) * gap,
  );
  const span =
    inner && !ring
      ? innerSpan
      : count <= 1
        ? 0
        : Math.min(graphFanAngle, (count - 1) * 0.32);
  const phi = count <= 1 ? 0 : -span + (slot * 2 * span) / (count - 1);
  const clearance = diameter + 32;
  const innerRadius = Math.max(340, clearance / (2 * Math.sin(innerSpan)));
  const radius = Math.max(
    ring ? innerRadius + clearance : inner ? innerRadius : 340,
    count > 1 ? clearance / (2 * Math.sin(span / (count - 1))) : 0,
  );
  return { radius, phi, ring, order: Math.abs(phi) };
}
export function outwardPosition(
  parent: { x: number; y: number },
  core: { x: number; y: number },
  index: number,
  total = 8,
  diameter = 320,
  height = 200,
) {
  const axis = Math.atan2(parent.y - core.y, parent.x - core.x),
    slot = fanSlot(index, total, diameter);
  return {
    x: parent.x + Math.cos(axis + slot.phi) * slot.radius - 95,
    y: parent.y + Math.sin(axis + slot.phi) * slot.radius - height / 2,
  };
}

export function graphCardHeight(name: string, kind: string | undefined) {
  if (kind === "image") return 190;
  const units = [...name].reduce(
    (sum, char) => sum + (char.charCodeAt(0) > 255 ? 13 : 7),
    0,
  );
  return Math.max(200, 172 + Math.ceil(units / 164) * 20);
}
