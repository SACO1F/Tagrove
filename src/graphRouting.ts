import type { Node, Edge } from "@xyflow/react";
export type GraphEdgeStyle = "curve" | "straight";
export type Point = { x: number; y: number };
export type RouteBox = {
  id: string;
  x: number;
  y: number;
  width: number;
  height: number;
  radius: number;
};
const epsilon = 0.01;
export function graphRouteBoxes(nodes: Node[]): RouteBox[] {
  return nodes.map((node) => {
    const visual = node.data.edgeBox as
      | { x: number; y: number; width: number; height: number; radius: number }
      | undefined;
    const width = node.measured?.width ?? (node.type === "project" ? 140 : 190);
    const height =
      node.measured?.height ??
      (node.type === "project" ? 140 : Number(node.data.boxHeight ?? 200));
    if (visual)
      return {
        id: node.id,
        x: node.position.x + visual.x,
        y: node.position.y + visual.y,
        width: visual.width,
        height: visual.height,
        radius: visual.radius,
      };
    if (node.type === "category")
      return {
        id: node.id,
        x: node.position.x + 25,
        y: node.position.y + 60,
        width: 140,
        height: 80,
        radius: 40,
      };
    const scale =
      node.type === "material"
        ? 0.36 + 0.64 * Number(node.data.fanProgress ?? 1)
        : 1;
    return {
      id: node.id,
      x: node.position.x + (width * (1 - scale)) / 2,
      y: node.position.y + (height * (1 - scale)) / 2,
      width: width * scale,
      height: height * scale,
      radius: node.type === "project" ? width / 2 : 12 * scale,
    };
  });
}
// 判断开线段是否穿过矩形内部；沿安全边界的线段允许通过。
export function segmentCrossesRect(
  a: Point,
  b: Point,
  r: { left: number; top: number; right: number; bottom: number },
): boolean {
  if (
    Math.max(a.x, b.x) <= r.left + epsilon ||
    Math.min(a.x, b.x) >= r.right - epsilon ||
    Math.max(a.y, b.y) <= r.top + epsilon ||
    Math.min(a.y, b.y) >= r.bottom - epsilon
  )
    return false;
  let lo = 0,
    hi = 1;
  for (const [start, delta, min, max] of [
    [a.x, b.x - a.x, r.left + epsilon, r.right - epsilon],
    [a.y, b.y - a.y, r.top + epsilon, r.bottom - epsilon],
  ]) {
    if (Math.abs(delta) < 1e-9) {
      if (start <= min || start >= max) return false;
      continue;
    }
    const t1 = (min - start) / delta,
      t2 = (max - start) / delta;
    lo = Math.max(lo, Math.min(t1, t2));
    hi = Math.min(hi, Math.max(t1, t2));
    if (lo >= hi) return false;
  }
  return lo < 1 - epsilon / 100 && hi > epsilon / 100;
}
function anchor(box: RouteBox, angle: number): Point {
  const ux = Math.cos(angle),
    uy = Math.sin(angle),
    hw = box.width / 2,
    hh = box.height / 2,
    r = Math.min(box.radius, hw, hh),
    cx = box.x + hw,
    cy = box.y + hh;
  let t = Math.min(
    Math.abs(ux) < 1e-9 ? Infinity : hw / Math.abs(ux),
    Math.abs(uy) < 1e-9 ? Infinity : hh / Math.abs(uy),
  );
  if (r > 0 && Math.abs(ux * t) > hw - r && Math.abs(uy * t) > hh - r) {
    const qx = Math.sign(ux) * (hw - r),
      qy = Math.sign(uy) * (hh - r),
      dot = ux * qx + uy * qy;
    t = dot + Math.sqrt(Math.max(0, dot * dot - qx * qx - qy * qy + r * r));
  }
  return { x: cx + ux * t, y: cy + uy * t };
}
export type RoutedPath = { path: string; points: Point[] };
export function routeGraphEdges(
  nodes: Node[],
  edges: Edge[],
  style: GraphEdgeStyle = "curve",
): Map<string, RoutedPath> {
  const boxes = graphRouteBoxes(nodes),
    result = routeBoxes(boxes, edges);
  const byId = new Map(boxes.map((b) => [b.id, b]));
  const core = byId.get("project");
  if (!core || style === "straight") return result;
  for (const edge of edges) {
    const child = nodes.find((n) => n.id === edge.target);
    if (child?.type !== "material") continue;
    const a = byId.get(edge.source),
      b = byId.get(edge.target);
    if (!a || !b) continue;
    const start = { x: a.x + a.width / 2, y: a.y + a.height / 2 };
    const end = { x: b.x + b.width / 2, y: b.y + b.height / 2 };
    const axis = Math.atan2(
      start.y - core.y - core.height / 2,
      start.x - core.x - core.width / 2,
    );
    const r = Math.hypot(end.x - start.x, end.y - start.y);
    const control = {
      x: start.x + Math.cos(axis) * 0.45 * r,
      y: start.y + Math.sin(axis) * 0.45 * r,
    };
    result.set(edge.id, {
      points: [start, control, end],
      path:
        r < 1
          ? ""
          : `M ${start.x} ${start.y} Q ${control.x} ${control.y} ${end.x} ${end.y}`,
    });
  }
  return result;
}
export function routeBoxes(
  boxes: RouteBox[],
  edges: Pick<Edge, "id" | "source" | "target">[],
): Map<string, RoutedPath> {
  const byId = new Map(boxes.map((box) => [box.id, box])),
    result = new Map<string, RoutedPath>();
  for (const edge of edges) {
    const a = byId.get(edge.source),
      b = byId.get(edge.target);
    if (!a || !b) continue;
    const ac = { x: a.x + a.width / 2, y: a.y + a.height / 2 },
      bc = { x: b.x + b.width / 2, y: b.y + b.height / 2 };
    const angle = Math.atan2(bc.y - ac.y, bc.x - ac.x);
    // 两端的几何中心决定唯一方向，线段在可见边缘截断，不再插入任何拐点。
    const start = anchor(a, angle),
      end = anchor(b, angle + Math.PI);
    // 收拢到父节点内部后，两端边缘交叉；不绘制反向的短线残影。
    const remaining =
      (end.x - start.x) * Math.cos(angle) + (end.y - start.y) * Math.sin(angle);
    if (remaining <= 1) {
      result.set(edge.id, { points: [], path: "" });
      continue;
    }
    const points = [start, end];
    result.set(edge.id, {
      points,
      path: `M ${start.x} ${start.y} L ${end.x} ${end.y}`,
    });
  }
  return result;
}
