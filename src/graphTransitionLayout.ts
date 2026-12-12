import type { Node, Edge } from "@xyflow/react";
import {
  GraphPhysics,
  defaultForces,
  type ForceSettings,
} from "./graphPhysics";

// 新节点在后台求解，已有节点固定。显示过渡结束后不再重排整张图谱。
function* graphTargetSteps(
  nodes: Node[],
  edges: Edge[],
  previous: Map<string, Node>,
  settings: ForceSettings = defaultForces,
  settleExisting = false,
): Generator<void, Node[]> {
  const targets: Node[] = nodes.map((node) => {
    const old = previous.get(node.id);
    const entering =
      !old ||
      old.data.presenceEntering === true ||
      old.data.presenceExiting === true;
    return {
      ...old,
      ...node,
      position: old && !entering ? old.position : node.position,
      data: {
        ...old?.data,
        ...node.data,
        presenceEntering: false,
        presenceExiting: false,
      },
      style: { ...node.style, opacity: 1 },
      draggable: node.draggable ?? true,
      selectable: node.selectable ?? true,
    };
  });
  const fresh = targets.filter(
    (node) =>
      !previous.has(node.id) ||
      previous.get(node.id)?.data.presenceEntering === true ||
      previous.get(node.id)?.data.presenceExiting === true,
  );
  if (!fresh.length) return targets;
  const freshIds = new Set(fresh.map((node) => node.id));
  const points = targets.map((node) => {
    const w = node.measured?.width ?? (node.id === "project" ? 140 : 190),
      h =
        node.measured?.height ??
        (node.id === "project" ? 140 : Number(node.data.boxHeight ?? 200));
    const x = node.position.x + w / 2,
      y = node.position.y + h / 2,
      box = node.data.edgeBox as { width: number; height: number } | undefined;
    const fixed = !settleExisting && (!freshIds.has(node.id) || node.id === "project");
    return {
      id: node.id,
      x,
      y,
      vx: 0,
      vy: 0,
      radius: Math.hypot(w, h) / 2,
      halfWidth: w / 2,
      halfHeight: h / 2,
      edgeHalfWidth: box?.width
        ? box.width / 2
        : node.type === "category"
          ? 70
          : w / 2,
      edgeHalfHeight: box?.height
        ? box.height / 2
        : node.type === "category"
          ? 70
          : h / 2,
      fx: fixed ? x : undefined,
      fy: fixed ? y : undefined,
    };
  });
  const simulation = new GraphPhysics(
    points,
    edges.filter((edge) => edge.data?.physics !== false),
  );
  simulation.settings = { ...settings };
  simulation.visibilityLinks = edges;
  simulation.layoutParents = new Map(
    targets
      .filter((node) => typeof node.data.layoutParentId === "string")
      .map((node) => [node.id, node.data.layoutParentId as string]),
  );
  simulation.layoutDistances = new Map(
    targets
      .filter((node) => typeof node.data.layoutDistance === "number")
      .map((node) => [node.id, node.data.layoutDistance as number]),
  );
  simulation.layoutAngles = new Map(
    targets
      .filter((node) => typeof node.data.layoutAngle === "number")
      .map((node) => [node.id, node.data.layoutAngle as number]),
  );
  for (let i = 0; i < (settleExisting ? 320 : 180) && simulation.tick(); i++) {
    if (i % 4 === 3) yield;
  }
  if (settleExisting) {
    return targets.map(node => {
      const point = points.find(point => point.id === node.id)!;
      return {
        ...node,
        position: { x: point.x - point.halfWidth, y: point.y - point.halfHeight },
      };
    });
  }
  // 收尾阶段去除弹簧拉回与惯性，只迭代几何约束，保持文件卡片之间的间距。
  simulation.settings = {
    ...simulation.settings,
    center: 0,
    repel: 0,
    link: 0,
  };
  simulation.alpha = 0.00001;
  simulation.alphaTarget = 0.00001;
  for (let i = 0; i < 96; i++) {
    for (const point of points) {
      point.vx = 0;
      point.vy = 0;
    }
    simulation.tick();
    if (i % 4 === 3) yield;
  }
  const solved = new Map(points.map((point) => [point.id, point]));
  return targets.map((node) => {
    if (!freshIds.has(node.id)) return node;
    const point = solved.get(node.id)!;
    return {
      ...node,
      position: { x: point.x - point.halfWidth, y: point.y - point.halfHeight },
    };
  });
}

export function prepareGraphTargets(
  nodes: Node[],
  edges: Edge[],
  previous: Map<string, Node>,
  settings: ForceSettings = defaultForces,
): Node[] {
  const iterator = graphTargetSteps(nodes, edges, previous, settings);
  let step = iterator.next();
  while (!step.done) step = iterator.next();
  return step.value;
}
// 大批资料按短时间片求解，让点击、绘制和取消操作可以及时响应。
export async function prepareGraphTargetsAsync(
  nodes: Node[],
  edges: Edge[],
  previous: Map<string, Node>,
  settings: ForceSettings,
  isCurrent: () => boolean,
  settleExisting = false,
): Promise<Node[] | undefined> {
  const iterator = graphTargetSteps(nodes, edges, previous, settings, settleExisting);
  while (isCurrent()) {
    const start = performance.now();
    do {
      const step = iterator.next();
      if (step.done) return step.value;
    } while (performance.now() - start < 6);
    await new Promise<void>((resolve) => setTimeout(resolve, 0));
  }
  return undefined;
}
