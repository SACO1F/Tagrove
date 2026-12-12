import { separateGraphMaterials } from "./graphSeparation";
import { useEffect, useRef, useState } from "react";
import type { Node, Edge } from "@xyflow/react";
import {
  GraphPhysics,
  defaultForces,
  type ForceSettings,
} from "./graphPhysics";
function nodeSize(node: Node) {
  return {
    width: node.measured?.width ?? (node.id === "project" ? 140 : 190),
    height:
      node.measured?.height ??
      (node.id === "project" ? 140 : Number(node.data.boxHeight ?? 200)),
  };
}
export function useGraphPhysics(
  nodes: Node[],
  edges: Edge[],
  update: (nodes: Node[] | ((previous: Node[]) => Node[])) => void,
  suspended = false,
) {
  const engine = useRef<GraphPhysics | undefined>(undefined);
  const manuallyPlaced = useRef(new Set<string>());
  const frame = useRef<number | undefined>(undefined);
  const latest = useRef(nodes);
  latest.current = nodes;
  const [settings, setSettings] = useState(defaultForces);
  const settingsRef = useRef(settings);
  settingsRef.current = settings;
  const [hover, setHover] = useState("");
  const [dragging, setDragging] = useState(false);
  const [paused, setPaused] = useState(
    () => matchMedia("(prefers-reduced-motion: reduce)").matches,
  );
  const pausedRef = useRef(paused || suspended);
  pausedRef.current = paused || suspended;
  const wasSuspended = useRef(suspended);
  const owner = useRef<HTMLElement | null>(null);
  function stop() {
    if (frame.current !== undefined) cancelAnimationFrame(frame.current);
    frame.current = undefined;
  }
  function run() {
    if (
      frame.current !== undefined ||
      pausedRef.current ||
      document.hidden ||
      !owner.current?.offsetHeight
    )
      return;
    let previous = 0;
    const step = (time: number) => {
      frame.current = undefined;
      if (pausedRef.current || document.hidden || !owner.current?.offsetHeight)
        return;
      // 限制为最多60次/秒，不按高刷新率重复加速物理模拟。
      if (time - previous < 15) {
        frame.current = requestAnimationFrame(step);
        return;
      }
      previous = time;
      const simulation = engine.current;
      if (!simulation?.tick()) return;
      const positions = new Map(simulation.points.map(point => [
        point.id,
        { x: point.x - point.halfWidth!, y: point.y - point.halfHeight! },
      ]));
      update(current => current.map(node => {
        const position = positions.get(node.id);
        return !position || node.dragging ||
          (position.x === node.position.x && position.y === node.position.y)
          ? node : { ...node, position };
      }));
      frame.current = requestAnimationFrame(step);
    };
    frame.current = requestAnimationFrame(step);
  }
  const layoutEdges = edges.filter((edge) => edge.data?.physics !== false);
  const identity =
    nodes
      .map(
        (n) => `${n.id}:${n.measured?.width ?? ""}:${n.measured?.height ?? ""}`,
      )
      .join("|") +
    ";" +
    layoutEdges.map((e) => e.source + ":" + e.target).join("|");
  useEffect(() => {
    stop();
    const resuming = wasSuspended.current && !suspended;
    wasSuspended.current = suspended;
    const previous = new Map(engine.current?.points.map(point => [point.id, point]));
    const alpha = engine.current?.alpha ?? 0;
    engine.current = new GraphPhysics(
      latest.current.map((n) => {
        const { width, height } = nodeSize(n);
        const prior = previous.get(n.id);
        return {
          id: n.id,
          x: n.position.x + width / 2,
          y: n.position.y + height / 2,
          vx: suspended ? 0 : prior?.vx ?? 0,
          vy: suspended ? 0 : prior?.vy ?? 0,
          fx: prior?.fx,
          fy: prior?.fy,
          radius: Math.hypot(width, height) / 2,
          halfWidth: width / 2,
          halfHeight: height / 2,
          edgeHalfWidth: n.data.edgeBox
            ? Number((n.data.edgeBox as { width: number }).width) / 2
            : width / 2,
          edgeHalfHeight: n.data.edgeBox
            ? Number((n.data.edgeBox as { height: number }).height) / 2
            : height / 2,
        };
      }),
      layoutEdges,
    );
    const ids = new Set(latest.current.map((node) => node.id));
    for (const id of manuallyPlaced.current)
      if (!ids.has(id)) manuallyPlaced.current.delete(id);
    engine.current.layoutParents = new Map(
      latest.current
        .filter(
          (node) =>
            typeof node.data.layoutParentId === "string" &&
            !manuallyPlaced.current.has(node.id),
        )
        .map((node) => [node.id, node.data.layoutParentId as string]),
    );
    engine.current.layoutDistances = new Map(
      latest.current
        .filter((node) => typeof node.data.layoutDistance === "number")
        .map((node) => [node.id, node.data.layoutDistance as number]),
    );
    engine.current.layoutAngles = new Map(
      latest.current
        .filter((node) => typeof node.data.layoutAngle === "number")
        .map((node) => [node.id, node.data.layoutAngle as number]),
    );
    engine.current.alpha = suspended ? 0 : alpha;
    engine.current.alphaTarget = engine.current.points.some(point => point.fx !== undefined) ? 0.18 : 0;
    if (!suspended && !resuming && engine.current.hasCollisions()) engine.current.wake();
    engine.current.visibilityLinks = edges;
    engine.current.settings = { ...settingsRef.current };
    run();
    return stop;
  }, [identity, suspended, paused]);
  const visibilityIdentity = edges
    .map((edge) => edge.source + ":" + edge.target)
    .join("|");
  useEffect(() => {
    if (engine.current) {
      engine.current.visibilityLinks = edges;
    }
  }, [visibilityIdentity]);
  const settingsReady = useRef(false);
  useEffect(() => {
    if (!settingsReady.current) {
      settingsReady.current = true;
      return;
    }
    if (engine.current) {
      engine.current.settings = { ...settings };
      engine.current.wake();
      run();
    }
  }, [settings]);
  const wasPaused = useRef(paused);
  useEffect(() => {
    if (paused) stop();
    else if (wasPaused.current) {
      engine.current?.wake();
      run();
    }
    wasPaused.current = paused;
  }, [paused]);
  useEffect(() => {
    const visibility = () => {
      if (document.hidden) {
        setHover("");
        release();
        stop();
      } else run();
    };
    const blur = () => { setHover(""); release(); };
    document.addEventListener("visibilitychange", visibility);
    window.addEventListener("blur", blur);
    window.addEventListener("pointercancel", blur);
    window.addEventListener("pointerup", blur);
    return () => {
      document.removeEventListener("visibilitychange", visibility);
      window.removeEventListener("blur", blur);
      window.removeEventListener("pointercancel", blur);
      window.removeEventListener("pointerup", blur);
      stop();
    };
  }, []);
  function drag(node: Node) {
    const simulation = engine.current,
      point = simulation?.points.find((p) => p.id === node.id);
    if (!simulation || !point) return;
    setDragging(true);
    setHover("");
    if (node.type === "material") {
      manuallyPlaced.current.add(node.id);
      simulation.layoutParents.delete(node.id);
    }
    // React Flow已完成屏幕到图谱坐标的逆变换，这里固定物理坐标。
    point.fx = node.position.x + nodeSize(node).width / 2;
    point.fy = node.position.y + nodeSize(node).height / 2;
    point.x = point.fx;
    point.y = point.fy;
    simulation.alphaTarget = 0.18;
    simulation.wake();
    run();
  }
  function release() {
    setDragging(false);
    setHover("");
    const simulation = engine.current;
    if (!simulation) return;
    for (const point of simulation.points) {
      point.fx = undefined;
      point.fy = undefined;
    }
    simulation.alphaTarget = 0;
    run();
  }
  function finishDrag() {
    release();
    // 暂停物理时只在放手后静态避让，拖动过程仍由指针控制。
    if (paused) update(separateGraphMaterials);
  }
  function tune(key: keyof ForceSettings, value: number) {
    setSettings((old) => ({ ...old, [key]: value }));
  }
  return {
    owner,
    hover,
    dragging,
    setHover,
    drag,
    finishDrag,
    settings,
    tune,
    reset: () => setSettings({ ...defaultForces }),
    paused,
    setPaused,
  };
}
