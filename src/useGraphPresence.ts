import { separateGraphMaterials } from "./graphSeparation";
import { chooseExpansionDirections } from "./graphExpansionDirections";
import { prepareGraphTargetsAsync } from "./graphTransitionLayout";
import { useEffect, useRef, useState } from "react";
import { useNodesState, applyNodeChanges, type NodeChange, type Node, type Edge } from "@xyflow/react";
import { defaultForces, type ForceSettings } from "./graphPhysics";
import {
  fanSprings,
  fanDelay,
  integrateSpring,
  springQuiet,
  wrapAngle,
  type Spring,
} from "./polarSpring";
export const graphMoveDuration = 320,
  graphWireDuration = 160;
type Flight = {
  r: Spring;
  phi: Spring;
  axis: number;
  radius: number;
  angle: number;
  parent: string;
  closing: boolean;
  start: number;
  delay: number;
  ready?: number;
};
function size(n: Node) {
  return {
    w: n.measured?.width ?? (n.type === "project" ? 140 : 190),
    h:
      n.measured?.height ??
      (n.type === "project" ? 140 : Number(n.data.boxHeight ?? 200)),
  };
}
function center(n: Node) {
  const s = size(n);
  return { x: n.position.x + s.w / 2, y: n.position.y + s.h / 2 };
}
export function useGraphPresence(
  graph: { nodes: Node[]; edges: Edge[] },
  settings: ForceSettings = defaultForces,
) {
  const [flowNodes, setFlowNodes] = useNodesState<Node>([]),
    [flowEdges, setFlowEdges] = useState<Edge[]>([]);
  const [transitioning, setTransitioning] = useState(false),
    [layoutTargets, setLayoutTargets] = useState<Node[]>([]);
  const current = useRef(flowNodes);
  current.current = flowNodes;
  const latest = useRef(graph);
  latest.current = graph;
  const flights = useRef(new Map<string, Flight>()),
    edgeFrame = useRef<Edge[]>([]),
    topology = useRef("");
  const frame = useRef<number | undefined>(undefined);
  const putEdges = (edges: Edge[]) => {
    edgeFrame.current = edges;
    setFlowEdges(edges);
  };
  useEffect(
    () => () => {
      if (frame.current !== undefined) cancelAnimationFrame(frame.current);
      frame.current = undefined;
      topology.current = "";
      flights.current.clear();
    },
    [],
  );
  useEffect(() => {
    const identity =
      graph.nodes.map((n) => n.id + ":" + String(n.data.layoutParentId ?? "")).join("|") +
      ";" +
      graph.edges.map((e) => e.id + ":" + String(e.data?.physics !== false)).join("|");
    const presentation = new Map(graph.nodes.map((n) => [n.id, n]));
    if (identity === topology.current) {
      setFlowNodes((prev) =>
        prev.map((n) => {
          const next = presentation.get(n.id);
          return next
            ? {
                ...n,
                className: next.className,
                data: { ...n.data, ...next.data, layoutAngle: n.data.layoutAngle },
              }
            : n;
        }),
      );
      return;
    }
    let cancelled = false;
    const prepare = async () => {
    if (frame.current !== undefined) cancelAnimationFrame(frame.current);
    const old = new Map(current.current.map((n) => [n.id, n]));
    // 已有节点保持实时位置；只有新文件有极坐标目标，不再整体求解并抖动锚点。
    const reflow = new Set(
      graph.nodes
        .filter(
          (n) =>
            n.type === "material" &&
            old.has(n.id) &&
            (old.get(n.id)!.data.fanCount !== n.data.fanCount ||
              old.get(n.id)!.data.layoutParentId !== n.data.layoutParentId),
        )
        .map((n) => n.id),
    );
    const seed = graph.nodes.map((n) =>
      old.has(n.id) && !flights.current.has(n.id) && !reflow.has(n.id)
        ? {
            ...n,
            position: old.get(n.id)!.position,
            measured: old.get(n.id)!.measured,
          }
        : n,
    );
    const entering = new Set(seed.filter(node =>
      node.type === "material" && (!old.has(node.id) || reflow.has(node.id) || flights.current.has(node.id)),
    ).map(node => node.id));
    const directed = chooseExpansionDirections(seed, entering);
    const previousTargets = new Map(old);
    for (const id of entering) previousTargets.delete(id);
    const targets = await prepareGraphTargetsAsync(
      separateGraphMaterials(directed), graph.edges, previousTargets, settings,
      () => !cancelled, true,
    );
    if (!targets || cancelled) return;
    topology.current = identity;
    const now = performance.now();
    const anchors = new Map(targets.filter(node => node.type !== "material" && old.has(node.id))
      .map(node => [node.id, {
        x: { value: old.get(node.id)!.position.x, velocity: 0 },
        y: { value: old.get(node.id)!.position.y, velocity: 0 },
        target: node.position,
      }]));
    const wanted = new Set(targets.map((n) => n.id));
    const all = [
      ...targets,
      ...current.current.filter(
        (n) =>
          !wanted.has(n.id) &&
          n.type === "material" &&
          wanted.has(String(n.data.layoutParentId)),
      ),
    ];
    const retained = new Set(all.map((n) => n.id));
    for (const id of flights.current.keys())
      if (!retained.has(id)) flights.current.delete(id);
    const lookup = new Map(all.map((n) => [n.id, n]));
    for (const n of all) {
      if (n.type !== "material") continue;
      const closing = !wanted.has(n.id);
      let existing = flights.current.get(n.id);
      const parentChanged = old.get(n.id)?.data.layoutParentId !== n.data.layoutParentId;
      const restart = parentChanged && old.has(n.id);
      if (parentChanged && existing) {
        flights.current.delete(n.id);
        existing = undefined;
      }
      if (!closing && old.has(n.id) && !existing && !reflow.has(n.id) &&
        Math.hypot(n.position.x - old.get(n.id)!.position.x,
          n.position.y - old.get(n.id)!.position.y) < 0.1) continue;
      const parentId = String(n.data.layoutParentId ?? "project"),
        parent = lookup.get(parentId),
        core = lookup.get("project");
      if (!parent || !core) continue;
      const pc = center(parent),
        cc = center(core),
        target = center(n),
        axis = Math.atan2(pc.y - cc.y, pc.x - cc.x);
      const radius = Math.hypot(target.x - pc.x, target.y - pc.y),
        angle = wrapAngle(Math.atan2(target.y - pc.y, target.x - pc.x) - axis);
      const delay = fanDelay(
        Number(n.data.fanRing ?? 0),
        Number(n.data.layoutAngle ?? angle),
        Number(n.data.fanMaxPhi ?? Math.abs(angle)),
        closing,
      );
      // 反向时保留两个弹簧的当前位置和速度，不重置到端点。
      if (existing) {
        if (!closing) {
          existing.phi.value = wrapAngle(existing.axis + existing.phi.value - axis);
          existing.axis = axis;
          existing.parent = parentId;
          existing.radius = radius;
          existing.angle = angle;
          existing.ready = undefined;
        }
        if (existing.closing !== closing) {
          existing.closing = closing;
          existing.start = now;
          existing.delay = 0;
          existing.ready = undefined;
        }
      } else {
        const from = restart ? undefined : old.get(n.id),
          fc = from ? center(from) : pc;
        flights.current.set(n.id, {
          r: { value: Math.hypot(fc.x - pc.x, fc.y - pc.y), velocity: 0 },
          phi: {
            value: from
              ? wrapAngle(Math.atan2(fc.y - pc.y, fc.x - pc.x) - axis)
              : 0,
            velocity: 0,
          },
          axis,
          radius,
          angle,
          parent: parentId,
          closing,
          start: now,
          delay,
        });
      }
    }
    const edges = [
      ...graph.edges,
      ...edgeFrame.current.filter(
        (e) => !graph.edges.some((next) => next.id === e.id),
      ),
    ];
    const desiredEdges = new Set(graph.edges.map((e) => e.id));
    const edgeInitial = new Map(
      edgeFrame.current.map((e) => [
        e.id,
        Number(e.data?.presenceOpacity ?? 1),
      ]),
    );
    setLayoutTargets(targets);
    const reduced = matchMedia("(prefers-reduced-motion: reduce)").matches;
    let previous = now;
    const tick = (time: number) => {
      const dt = Math.min(0.032, Math.max(0, (time - previous) / 1000));
      previous = time;
      const visible = new Map(current.current.map((n) => [n.id, n]));
      const livePresentation = new Map(
        latest.current.nodes.map((n) => [n.id, n]),
      );
      let moving = false;
      const nextNodes: Node[] = [];
      for (const original of all) {
        const n = {
          ...original,
          className:
            livePresentation.get(original.id)?.className ?? original.className,
          measured: visible.get(original.id)?.measured ?? original.measured,
          data: {
            ...original.data,
            ...visible.get(original.id)?.data,
            ...livePresentation.get(original.id)?.data,
            layoutAngle: original.data.layoutAngle,
          },
        };
        const f = flights.current.get(n.id);
        if (!f) {
          const existing = visible.get(n.id) ?? old.get(n.id);
          const anchor = anchors.get(n.id);
          if (anchor && !reduced) {
            integrateSpring(anchor.x, anchor.target.x, dt, fanSprings.openR);
            integrateSpring(anchor.y, anchor.target.y, dt, fanSprings.openR);
            if (!springQuiet(anchor.x, anchor.target.x) || !springQuiet(anchor.y, anchor.target.y))
              moving = true;
          }
          nextNodes.push({
            ...n,
            position: anchor && !reduced
              ? { x: anchor.x.value, y: anchor.y.value }
              : existing && !entering.has(n.id) ? existing.position : n.position,
            dragging: existing?.dragging,
            zIndex: n.type === "material" ? 1 : 3,
          });
          continue;
        }
        const age = time - f.start - f.delay,
          targetR = f.closing ? 0 : f.radius,
          targetPhi = f.closing ? 0 : f.angle;
        if (reduced) {
          f.r.value = targetR;
          f.r.velocity = 0;
          f.phi.value = targetPhi;
          f.phi.velocity = 0;
        } else if (age >= 0) {
          // 先出鞘再扫角；收起先合角度，再吸入。两轴各自积分。
          if (f.closing || age >= 45)
            integrateSpring(
              f.phi,
              targetPhi,
              f.closing ? dt : dt * 0.72,
              f.closing ? fanSprings.closePhi : fanSprings.openPhi,
            );
          if (!f.closing || age >= 80)
            integrateSpring(
              f.r,
              targetR,
              f.closing ? dt : dt * 0.72,
              f.closing ? fanSprings.closeR : fanSprings.openR,
              true,
            );
        }
        const quiet =
          (reduced || age >= 80) &&
          springQuiet(f.r, targetR) &&
          springQuiet(f.phi, targetPhi, true);
        if (quiet) {
          f.r.value = targetR;
          f.phi.value = targetPhi;
          f.ready ??= time;
        }
        if (!quiet) moving = true;
        if (quiet && f.closing) continue;
        const parent = (!reduced && visible.get(f.parent)) || lookup.get(f.parent)!,
          pc = center(parent),
          s = size(n);
        nextNodes.push({
          ...n,
          zIndex: 1,
          position: {
            x: pc.x + f.r.value * Math.cos(f.axis + f.phi.value) - s.w / 2,
            y: pc.y + f.r.value * Math.sin(f.axis + f.phi.value) - s.h / 2,
          },
          data: {
            ...n.data,
            presenceEntering: !f.closing && !quiet,
            presenceExiting: f.closing,
            fanRadius: f.r.value,
            fanProgress: Math.min(
              1,
              Math.max(0, f.r.value / Math.max(1, f.radius)),
            ),
          },
          style: {
            ...n.style,
            opacity: Math.min(
              1,
              Math.max(0, f.r.value / Math.max(1, f.radius)),
            ),
            pointerEvents: f.closing ? "none" : undefined,
          },
        });
      }
      const nextEdges = edges.map((e) => {
        const f = flights.current.get(e.target),
          retiring = !desiredEdges.has(e.id),
          secondary = e.data?.physics === false;
        let opacity =
          retiring && secondary
            ? Math.max(
                0,
                (edgeInitial.get(e.id) ?? 1) *
                  (1 - (time - now) / graphWireDuration),
              )
            : 1;
        if (!retiring && secondary && f) {
          opacity = f.closing
            ? 0
            : f.ready === undefined
              ? 0
              : Math.min(1, (time - f.ready) / graphWireDuration);
          if (!f.closing && opacity < 1) moving = true;
        }
        if (retiring && secondary && opacity > 0) moving = true;
        return {
          ...e,
          data: {
            ...e.data,
            presenceOpacity: reduced ? (retiring ? 0 : 1) : opacity,
          },
        };
      });
      current.current = nextNodes;
      setFlowNodes(nextNodes);
      putEdges(nextEdges);
      if (moving && !reduced) {
        frame.current = requestAnimationFrame(tick);
        setTransitioning(true);
      } else {
        frame.current = undefined;
        flights.current.clear();
        setTransitioning(false);
        putEdges(
          latest.current.edges.map((e) => ({
            ...e,
            data: { ...e.data, presenceOpacity: 1 },
          })),
        );
      }
    };
    // 先挂载父节点背后的文件，再开始第一帧运动。
    setTransitioning(flights.current.size > 0);
    frame.current = requestAnimationFrame(tick);
    };
    void prepare();
    return () => { cancelled = true; };
  }, [graph, setFlowNodes]);
  return {
    flowNodes,
    setFlowNodes,
    onNodesChange: (changes: NodeChange[]) =>
      setFlowNodes(previous => applyNodeChanges(changes, previous)),
    flowEdges,
    transitioning,
    layoutTargets,
  };
}
