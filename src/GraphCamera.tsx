import { useEffect, useRef } from "react";
import {
  getNodesBounds,
  getViewportForBounds,
  useReactFlow,
  useStore,
  type Node,
} from "@xyflow/react";
import { integrateSpring, springQuiet, type Spring } from "./polarSpring";

const cameraSpring = { stiffness: 120, damping: 22 };
// 只更新视口变换；三个独立弹簧分别驱动屏幕偏移与缩放，不重新安排节点。
export function GraphCamera({
  planned,
  current,
  fitRequest,
}: {
  planned: Node[];
  current: Node[];
  fitRequest: number;
}) {
  const { getViewport, setViewport } = useReactFlow();
  const width = useStore((s) => s.width),
    height = useStore((s) => s.height);
  const element = useStore((s) => s.domNode);
  const snapshot = useRef({ planned, current });
  snapshot.current = { planned, current };
  const lastFitRequest = useRef(fitRequest);
  const frame = useRef<number | undefined>(undefined);
  const motion = useRef<{ x: Spring; y: Spring; zoom: Spring } | undefined>(
    undefined,
  );
  const identity = planned.map((n) => n.id).join("|");
  function stop() {
    if (frame.current !== undefined) cancelAnimationFrame(frame.current);
    frame.current = undefined;
  }
  useEffect(() => {
    const interrupt = (event: Event) => {
      if ((event.target as Element)?.closest?.(".react-flow")) {
        stop();
        motion.current = undefined;
      }
    };
    window.addEventListener("pointerdown", interrupt, true);
    window.addEventListener("wheel", interrupt, {
      capture: true,
      passive: true,
    });
    return () => {
      stop();
      window.removeEventListener("pointerdown", interrupt, true);
      window.removeEventListener("wheel", interrupt, true);
    };
  }, []);
  useEffect(() => {
    if (!element) return;
    let wasHidden =
      document.hidden || !element.offsetWidth || !element.offsetHeight;
    let recovery: number | undefined;
    const recover = () => {
      const hidden =
        document.hidden || !element.offsetWidth || !element.offsetHeight;
      if (hidden) {
        wasHidden = true;
        stop();
        motion.current = undefined;
        if (recovery !== undefined) cancelAnimationFrame(recovery);
        return;
      }
      if (recovery !== undefined) cancelAnimationFrame(recovery);
      recovery = requestAnimationFrame(() => {
        recovery = undefined;
        const nodes = snapshot.current.current;
        if (!nodes.length) return;
        const viewport = getViewport();
        const w = element.clientWidth,
          h = element.clientHeight;
        if (!w || !h) return;
        const inside = nodes.filter((node) => {
          const x =
            (node.position.x + (node.measured?.width ?? 190) / 2) *
              viewport.zoom +
            viewport.x;
          const y =
            (node.position.y + (node.measured?.height ?? 200) / 2) *
              viewport.zoom +
            viewport.y;
          return x >= 0 && x <= w && y >= 0 && y <= h;
        }).length;
        if (
          wasHidden ||
          inside < Math.ceil(nodes.length / 2) ||
          !Number.isFinite(viewport.x + viewport.y + viewport.zoom)
        ) {
          stop();
          motion.current = undefined;
          const bounds = getNodesBounds(
            nodes.map((node) => ({
              ...node,
              width:
                node.measured?.width ?? (node.type === "project" ? 140 : 190),
              height:
                node.measured?.height ??
                (node.type === "project"
                  ? 140
                  : Number(node.data.boxHeight ?? 200)),
            })),
          );
          void setViewport(getViewportForBounds(bounds, w, h, 0.04, 1, 0.2));
        }
        wasHidden = false;
      });
    };
    const observer = new ResizeObserver(() => {
      if (wasHidden || !element.offsetWidth || !element.offsetHeight) recover();
    });
    observer.observe(element);
    document.addEventListener("visibilitychange", recover);
    window.addEventListener("focus", recover);
    return () => {
      observer.disconnect();
      if (recovery !== undefined) cancelAnimationFrame(recovery);
      document.removeEventListener("visibilitychange", recover);
      window.removeEventListener("focus", recover);
    };
  }, [element, getViewport, setViewport]);
  useEffect(() => {
    if (
      document.hidden ||
      !element?.offsetWidth ||
      !element.offsetHeight ||
      !width ||
      !height ||
      !snapshot.current.planned.length
    )
      return;
    stop();
    const manual = fitRequest !== lastFitRequest.current;
    lastFitRequest.current = fitRequest;
    const nodes = manual ? snapshot.current.current : snapshot.current.planned;
    const viewport = getViewport();
    const files = nodes.filter((n) => n.type === "material"),
      opening = files.length > 0;
    const bounds = getNodesBounds(
      nodes.map((n) => ({
        ...n,
        width: n.type === "project" ? 140 : 190,
        height: n.type === "project" ? 140 : Number(n.data.boxHeight ?? 200),
        measured: {
          width:
            (manual ? n.measured?.width : undefined) ??
            (n.type === "project" ? 140 : 190),
          height:
            (manual ? n.measured?.height : undefined) ??
            (n.type === "project" ? 140 : Number(n.data.boxHeight ?? 200)),
        },
      })),
    );
    let target = getViewportForBounds(bounds, width, height, 0.04, 1, 0.2);
    // 全部合扇时使用只包含核心/分类的 bounds，自然居中复位。
    if (opening && !manual) {
      const parent = nodes.find(
          (n) => n.id === files.at(-1)?.data.layoutParentId,
        ),
        core = nodes.find((n) => n.id === "project");
      if (parent && core) {
        const px = parent.position.x + 95,
          py = parent.position.y + 100;
        const sx = px * viewport.zoom + viewport.x,
          sy = py * viewport.zoom + viewport.y;
        if (
          sx < width * 0.25 ||
          sx > width * 0.75 ||
          sy < height * 0.25 ||
          sy > height * 0.75
        ) {
          const axis = Math.atan2(
              py - core.position.y - 70,
              px - core.position.x - 70,
            ),
            pad = 24;
          // 期望反向让出36%空间，再钳制到目标扇面完整可见的范围。
          const clamp = (v: number, min: number, max: number) =>
            Math.max(min, Math.min(max, v));
          target = {
            ...target,
            x: clamp(
              viewport.x - Math.cos(axis) * width * 0.36,
              pad - bounds.x * target.zoom,
              width - pad - (bounds.x + bounds.width) * target.zoom,
            ),
            y: clamp(
              viewport.y - Math.sin(axis) * height * 0.36,
              pad - bounds.y * target.zoom,
              height - pad - (bounds.y + bounds.height) * target.zoom,
            ),
          };
        }
      }
    }
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) {
      void setViewport(target);
      return;
    }
    const m = motion.current ?? {
      x: { value: viewport.x, velocity: 0 },
      y: { value: viewport.y, velocity: 0 },
      zoom: { value: viewport.zoom, velocity: 0 },
    };
    motion.current = m;
    let previous = performance.now();
    const tick = (now: number) => {
      const dt = (now - previous) / 1000;
      previous = now;
      integrateSpring(m.x, target.x, dt, cameraSpring);
      integrateSpring(m.y, target.y, dt, cameraSpring);
      integrateSpring(m.zoom, target.zoom, dt, cameraSpring);
      void setViewport({ x: m.x.value, y: m.y.value, zoom: m.zoom.value });
      if (
        springQuiet(m.x, target.x) &&
        springQuiet(m.y, target.y) &&
        springQuiet(m.zoom, target.zoom, true)
      ) {
        void setViewport(target);
        frame.current = undefined;
        motion.current = undefined;
      } else frame.current = requestAnimationFrame(tick);
    };
    frame.current = requestAnimationFrame(tick);
    return stop;
  }, [identity, fitRequest, width, height, element, getViewport, setViewport]);
  return null;
}
